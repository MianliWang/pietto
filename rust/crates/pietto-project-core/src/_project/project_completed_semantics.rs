//! Mirror of `pietto._project.project_completed_semantics` (`src/pietto/_project/project_completed_semantics.py`, 6533 lines; Pietto 191f0eed).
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

use crate::py::DefinitionOrValuesRelationDefEtcab6652;
use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_base::_project::project_compiled_schema::{Address, Record, SchemaError, Value};
use std::sync::Arc;

/// py: `_project/project_completed_semantics.py:146`
pub struct ProjectCompletedOrderFacts {
    pub entry: crate::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutput,
    pub ordering: crate::_project::project_final_outputs::ProjectRelationOrderingResult,
}
impl PartialEq for ProjectCompletedOrderFacts {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedOrderFacts {}
impl std::hash::Hash for ProjectCompletedOrderFacts {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_completed_semantics.py:153`
pub fn _completed_order_facts(
    ast: &Ast,
    effective: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
    >,
) -> Vec<std::sync::Arc<crate::_project::project_completed_semantics::ProjectCompletedOrderFacts>> {
    use crate::_project::project_final_outputs::{
        ProjectEffectiveOutputCompletionEntry as E, ProjectRelationOrderingResult as Ordering,
    };
    use crate::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutput as Entry;
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_completed_semantics._completed_order_facts");
    let mut result = Vec::new();
    for entry in &effective.entries {
        let owner = entry.owner();
        let (definition, order_by) = match &owner.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => (
                crate::py::TableDefOrQueryDef::TableDef(*id),
                ast.get(*id).order_by_clause,
            ),
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => (
                crate::py::TableDefOrQueryDef::QueryDef(*id),
                ast.get(*id).order_by_clause,
            ),
            _ => continue,
        };
        if order_by.is_none() {
            continue;
        }
        let (entry, ordering) = match entry {
            E::ProjectCompletedEffectiveOutput(entry) => (
                Entry::ProjectCompletedEffectiveOutput(Arc::clone(entry)),
                match &entry.ordering {
                    Some(ordering) => Ordering::ProjectRelationOrdering(Arc::clone(ordering)),
                    None => Ordering::None,
                },
            ),
            E::ProjectExistingEffectiveOutput(entry) => {
                let facts = entry.fragment.semantic_facts();
                let (Some(schema), Some(let_scope)) = (
                    facts
                        .input_state
                        .as_ref()
                        .and_then(|state| state.schema.as_ref()),
                    facts.let_scope_facts.as_ref(),
                ) else {
                    continue;
                };
                // Existing-entry ORDER has no earlier typed analysis carrier: construct it once
                // with the same semantic ORDER resolver and original input.
                let ordering = crate::_project::project_final_outputs::_no_join_relation_ordering(
                    ast,
                    &entry.owner,
                    schema,
                    let_scope,
                    crate::_project::project_joined_aggregation::_mode(ast, &definition),
                    &facts.clause_dependencies,
                    &facts.window_outputs,
                    &facts.select_facts,
                    &[],
                );
                (
                    Entry::ProjectExistingEffectiveOutput(Arc::clone(entry)),
                    ordering,
                )
            }
            _ => continue,
        };
        result.push(Arc::new(ProjectCompletedOrderFacts { entry, ordering }));
    }
    result
}

/// py: `_project/project_completed_semantics.py:192`
pub struct ProjectCompletedRowReferenceFacts {
    pub entry: std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
    pub let_bindings: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>>,
    pub selections: Vec<Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>>,
    pub r#where: Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
    pub groups: Vec<Vec<std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>>,
}
impl PartialEq for ProjectCompletedRowReferenceFacts {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCompletedRowReferenceFacts {}
impl std::hash::Hash for ProjectCompletedRowReferenceFacts {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_completed_semantics.py:216`. References retained once in the
/// effective replay's actual environment.
pub fn _completed_row_references(
    ast: &Ast,
    effective: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
    >,
) -> Vec<
    std::sync::Arc<crate::_project::project_completed_semantics::ProjectCompletedRowReferenceFacts>,
> {
    use crate::_project::module_semantic_fact_preservation as facts;
    use crate::_project::project_final_outputs::{
        ProjectCompletedOutputSource as Source, ProjectEffectiveOutputCompletionEntry as E,
        ProjectFinalOutputRoot,
    };
    use pietto_ast::ast_nodes::{Expr, NameOrDotted};
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_completed_semantics._completed_row_references");
    let mut result = Vec::new();
    for entry in &effective.entries {
        let E::ProjectCompletedEffectiveOutput(entry) = entry else {
            continue;
        };
        let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) = &entry.root else {
            continue;
        };
        let (definition, select_items, from_clause, group_by) = match &root.owner.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
                let node = ast.get(*id);
                (
                    facts::_DerivedRelation::TableDef(*id),
                    &node.select_items,
                    node.from_clause,
                    node.group_by_clause,
                )
            }
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
                let node = ast.get(*id);
                (
                    facts::_DerivedRelation::QueryDef(*id),
                    &node.select_items,
                    node.from_clause,
                    node.group_by_clause,
                )
            }
            _ => panic!("AssertionError: a completed replay owns a table or query"),
        };
        let from = ast.get(from_clause);
        let qualifier = from
            .binding_name
            .clone()
            .unwrap_or_else(|| from.source_name.clone());
        let references = |expression: Expr, role: crate::py::Role, ordinal: usize| {
            facts::_expression_reference_facts(
                ast,
                &root.owner,
                &role,
                ordinal as i64,
                expression,
                &qualifier,
                Some(&root.input_schema),
                facts::ProjectModuleCandidateBucketStatus::Concrete,
                &root.let_scope,
                &root.let_scope.bindings,
                &[],
            )
        };
        let selected_expression = |item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
                                   output: &crate::_project::project_final_outputs::ProjectCompletedOutputField| {
            assert!(
                output.item == item,
                "ValueError: Completed row references require exact selected occurrences."
            );
            match &output.source {
                Source::ProjectNoJoinScalarExpression(source) => {
                    return source.normalized_expression(ast);
                }
                Source::ProjectNoJoinGroupedOutput(source) => {
                    // A composition has an analysis for each aggregate, and none has a predicate.
                    let analyses = source.readiness.finalization.analyses.iter();
                    let mut analyses = analyses.filter(|analysis| analysis.item == item);
                    if let Some(predicate) = analyses.find_map(|analysis| analysis.predicate_expression.as_ref()) {
                        return predicate.expression;
                    }
                }
                _ => {}
            }
            ast.get(item).expression
        };
        let selections = select_items
            .iter()
            .zip(&entry.fields)
            .enumerate()
            .map(|(i, (item, output))| {
                references(
                    selected_expression(*item, output),
                    crate::py::Role::ProjectModuleFactOccurrenceRole(
                        facts::ProjectModuleFactOccurrenceRole::SelectValue,
                    ),
                    i,
                )
            })
            .collect();
        let groups = group_by
            .map(|clause| ast.get(clause).items.clone())
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let key = match ast.get(*item).key {
                    NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                    NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                };
                references(
                    key,
                    crate::py::Role::ProjectModuleFactOccurrenceRole(
                        facts::ProjectModuleFactOccurrenceRole::GroupKey,
                    ),
                    i,
                )
            })
            .collect();
        let r#where = match &root.r#where.expression_analysis {
            None => Vec::new(),
            Some(analysis) => references(
                analysis.normalized_expression(ast),
                crate::py::Role::ProjectModuleWhereReferenceRole(
                    facts::ProjectModuleWhereReferenceRole::WhereValue,
                ),
                0,
            ),
        };
        result.push(Arc::new(ProjectCompletedRowReferenceFacts {
            entry: Arc::clone(entry),
            let_bindings: facts::_let_binding_facts(
                ast,
                &root.owner,
                &definition,
                Some(&root.input_schema),
                facts::ProjectModuleCandidateBucketStatus::Concrete,
                &root.let_scope,
            ),
            selections,
            r#where,
            groups,
        }));
    }
    result
}

/// py: `_project/project_completed_semantics.py:312`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectCompletedSemanticNonConcreteReason {
    /// `LEGACY_FLAT_MODE`
    LegacyFlatMode,
    /// `PACKAGE_ROOT_MODE`
    PackageRootMode,
    /// `MODULE_IMPORT_CYCLE`
    ModuleImportCycle,
}
impl ProjectCompletedSemanticNonConcreteReason {
    pub const ALL: &'static [Self] = &[
        Self::LegacyFlatMode,
        Self::PackageRootMode,
        Self::ModuleImportCycle,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::LegacyFlatMode => "legacy_flat_mode",
            Self::PackageRootMode => "package_root_mode",
            Self::ModuleImportCycle => "module_import_cycle",
        }
    }
}
impl PartialOrd for ProjectCompletedSemanticNonConcreteReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectCompletedSemanticNonConcreteReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_completed_semantics.py:320`. The terminal for roots outside the
/// positive chain, or `None`.
pub fn _non_concrete_reason(
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
) -> Option<crate::_project::project_completed_semantics::ProjectCompletedSemanticNonConcreteReason>
{
    use crate::_project::module_carrier::ProjectCompilationMode as Mode;
    use ProjectCompletedSemanticNonConcreteReason as Reason;
    match semantic_result.compilation_mode {
        Mode::LegacyFlat => return Some(Reason::LegacyFlatMode),
        Mode::PackageRoot => return Some(Reason::PackageRootMode),
        Mode::ExplicitModules => {}
    }
    // Modules in an import cycle have no relation authority to complete.
    semantic_result
        .module_graph
        .as_ref()
        .is_some_and(|graph| !graph.cycles.is_empty())
        .then_some(Reason::ModuleImportCycle)
}

/// py: `_project/project_completed_semantics.py:335`. Drop what an asof JOIN's latest-row
/// test restates of its authored `on`, so long as an error remains.
pub fn _without_latest_rows(
    ast: &Ast,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let ranges: std::collections::BTreeSet<_> = semantic_result
        .modules
        .iter()
        .filter_map(|module| module.parsed_input.as_ref())
        .flat_map(|parsed| pietto_semantic::_asof_join::latest_row_ranges(ast, parsed.script))
        .collect();
    if ranges.is_empty() {
        return diagnostics.to_vec();
    }
    let in_ranges = |item: &Diagnostic| {
        let location = &item.location;
        let (Some(end_line), Some(end_column)) = (location.end_line, location.end_column) else {
            return false;
        };
        ranges
            .iter()
            .any(|(path, line, column, range_end_line, range_end_column)| {
                path.as_deref() == location.path.as_ref()
                    && i64::from(*line) == location.line
                    && i64::from(*column) == location.column
                    && i64::from(*range_end_line) == end_line
                    && i64::from(*range_end_column) == end_column
            })
    };
    let kept: Vec<_> = diagnostics
        .iter()
        .filter(|item| !in_ranges(item))
        .cloned()
        .collect();
    if kept.len() == diagnostics.len() || !kept.iter().any(|item| item.severity == Severity::Error)
    {
        return diagnostics.to_vec();
    }
    kept
}

/// py: `_project/project_completed_semantics.py:370`. Name a call of a module's own
/// constraint or derive as a single file does, and say where another module declares an
/// unknown name.
pub fn _named_calls(
    ast: &Ast,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let parsed: Vec<_> = semantic_result
        .modules
        .iter()
        .filter_map(|module| module.parsed_input.clone())
        .collect();
    let scripts: Vec<_> = parsed.iter().map(|item| item.script).collect();
    let exports = || {
        Arc::clone(
            semantic_result
                .module_exports
                .as_ref()
                .expect("AssertionError: module exports"),
        )
    };
    crate::_project::module_graph::import_hints(
        ast,
        &pietto_semantic::semantic::analyzer::name_uncallable_calls(
            ast,
            diagnostics,
            false,
            &scripts,
        ),
        &parsed,
        &exports,
        semantic_result
            .module_bindings
            .as_ref()
            .and_then(|bindings| bindings.package_compilation.as_deref()),
    )
}

/// py: `_project/project_completed_semantics.py:397`. Validate every retained defining
/// script once, before publishing its root (`shadows`: the open `builtin_shadows` scope).
pub fn _source_connector_diagnostics(
    ast: &mut Ast,
    shadows: &pietto_semantic::_builtin_shadows::ShadowScope,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let modules = &semantic_result.modules;
    assert!(
        semantic_result
            .module_catalogs
            .as_ref()
            .is_some_and(|catalogs| {
                catalogs.catalogs.len() == modules.len()
                    && catalogs
                        .catalogs
                        .iter()
                        .zip(modules)
                        .all(|(catalog, module)| Arc::ptr_eq(&catalog.module, module))
            }),
        "ValueError: Completed source validation requires exact module evidence."
    );
    let mut diagnostics = Vec::new();
    for module in modules {
        let script = module
            .parsed_input
            .as_ref()
            .expect("ValueError: Completed source validation requires every module script.")
            .script;
        let (value_types, expression_diagnostics) =
            pietto_semantic::semantic::expressions::type_source_connector_arguments(
                ast, shadows, script,
            );
        diagnostics.extend(expression_diagnostics);
        diagnostics.extend(
            pietto_semantic::semantic::source_connectors::check_source_connectors(
                ast,
                script,
                &value_types,
                pietto_semantic::semantic::source_connectors::EXPLICIT_MODULE_CONNECTORS,
            ),
        );
    }
    diagnostics
}

/// py: `_project/project_completed_semantics.py:430`
pub struct ProjectNonConcreteCompletedSemanticResult {
    pub semantic_result: std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    pub reason:
        crate::_project::project_completed_semantics::ProjectCompletedSemanticNonConcreteReason,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub verification: (),
    pub completion: (),
    pub effective_outputs: (),
    pub ok: bool,
}
impl PartialEq for ProjectNonConcreteCompletedSemanticResult {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectNonConcreteCompletedSemanticResult {}
impl std::hash::Hash for ProjectNonConcreteCompletedSemanticResult {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectNonConcreteCompletedSemanticResult {
    /// py: line 445 (`__post_init__`)
    pub fn new(
        ast: &mut Ast,
        semantic_result: Arc<crate::_project::model::ProjectSemanticResult>,
        reason: ProjectCompletedSemanticNonConcreteReason,
    ) -> Arc<Self> {
        assert!(
            _non_concrete_reason(&semantic_result) == Some(reason),
            "ValueError: Completed Project terminal must retain its exact reason."
        );
        let mut diagnostics = semantic_result.diagnostics.clone();
        if reason == ProjectCompletedSemanticNonConcreteReason::ModuleImportCycle {
            // Each module's source connectors are checked from its own script, after the
            // semantic diagnostics as on the positive chain (outside `builtin_shadows`).
            diagnostics.extend(_source_connector_diagnostics(
                ast,
                &pietto_semantic::_builtin_shadows::ShadowScope::current(),
                &semantic_result,
            ));
        }
        let diagnostics = _named_calls(ast, &semantic_result, &diagnostics);
        Arc::new(Self {
            semantic_result,
            reason,
            diagnostics,
            verification: (),
            completion: (),
            effective_outputs: (),
            ok: false,
        })
    }
}

/// py: `_project/project_completed_semantics.py:468`
pub struct _ProjectCompletedSemanticRoots {
    pub semantic_result: std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    pub row_references: Vec<
        std::sync::Arc<
            crate::_project::project_completed_semantics::ProjectCompletedRowReferenceFacts,
        >,
    >,
    pub order_facts: Vec<
        std::sync::Arc<crate::_project::project_completed_semantics::ProjectCompletedOrderFacts>,
    >,
    pub verification: std::sync::Arc<
        crate::_project::project_phase62_verification::ProjectPhase62VerificationResult,
    >,
    pub completion: std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    pub effective_outputs:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    pub join_conditions: crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
impl PartialEq for _ProjectCompletedSemanticRoots {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _ProjectCompletedSemanticRoots {}
impl std::hash::Hash for _ProjectCompletedSemanticRoots {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl _ProjectCompletedSemanticRoots {
    /// py: line 503 (`__post_init__`): build and retain the exact Phase-61/62 through
    /// Slice-12 chain.
    pub fn new(
        ast: &mut Ast,
        shadows: &pietto_semantic::_builtin_shadows::ShadowScope,
        semantic_result: Arc<crate::_project::model::ProjectSemanticResult>,
    ) -> Result<Arc<Self>, pyvalue::PyError> {
        let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(2); // py: `__init__`, `__post_init__`
        use crate::_project::project_final_outputs::{
            ProjectEffectiveOutputCompletionEntry as E, completed_set_admission_diagnostics,
        };
        if semantic_result.compilation_mode
            != crate::_project::module_carrier::ProjectCompilationMode::ExplicitModules
        {
            return Err(crate::_project::model::type_error(
                "Completed Project semantics require exact concrete roots.",
            ));
        }
        let source_diagnostics = _source_connector_diagnostics(ast, shadows, &semantic_result);
        let verification = _build_phase62_verification(ast, &semantic_result)?;
        let join_conditions =
            crate::_project::project_join_conditions::build_project_join_conditions(
                ast,
                &verification.root.join_regions.uses,
            );
        let completion =
            crate::_project::project_completion::build_project_completion(ast, &verification)?;
        let filters = crate::_project::project_joined_row_filter::build_project_joined_row_filters(
            ast,
            &completion,
        );
        let qualifies =
            crate::_project::project_joined_qualify::build_project_joined_tail(ast, &filters)?;
        let effective_outputs =
            crate::_project::project_final_outputs::build_project_effective_output_completion(
                ast,
                &completion,
                &qualifies,
                Some(&join_conditions),
            )?;
        let row_references = _completed_row_references(ast, &effective_outputs);
        let order_facts = _completed_order_facts(ast, &effective_outputs);
        let join_conditions = effective_outputs
            .operative_conditions
            .clone()
            .ok_or_else(|| {
                crate::_project::model::value_error(
                    "Completed roots lost their operative condition authority.",
                )
            })?;
        let retired: Vec<_> = effective_outputs
            .join_admissions
            .iter()
            .flat_map(|admission| admission.diagnostics.iter().cloned())
            .chain(completed_set_admission_diagnostics(ast, &effective_outputs))
            .collect();
        let mut reported = _final_diagnostics(
            ast,
            shadows,
            &semantic_result,
            &effective_outputs,
            &retired,
            &verification
                .root
                .base_relational
                .origins
                .value_fds
                .row_keys
                .shape_diagnostics,
            &order_facts,
        )?;
        reported.extend(source_diagnostics);
        let ordered = crate::_project::ordered_value_facts::ordered_value_project_diagnostics(
            ast,
            &semantic_result,
            &effective_outputs,
            &reported,
        );
        let errors: Vec<_> = ordered.iter().map(|(_, error)| Arc::clone(error)).collect();
        // A fallback without a cause adds nothing beside an order proof's error inside its
        // relation (a `let:` order key), as beside an earlier stage's (`_final_diagnostics`).
        let kept: Vec<_> = reported
            .iter()
            .filter(|diagnostic| !_bare_fallback_beside(diagnostic, &errors))
            .cloned()
            .collect();
        let mut diagnostics = _in_source_order(ast, &kept, &ordered);
        // Every concrete input, VALUES bodies included, names its fields.
        let input_fields: IndexMap<_, std::collections::BTreeSet<String>> = effective_outputs
            .entries
            .iter()
            .filter_map(|entry| {
                let concrete = match entry {
                    E::ProjectEffectiveOutputTerminal(_)
                    | E::ProjectEffectiveOutputCompletionTerminal(_) => return None,
                    _ => entry.concrete().expect("a concrete entry"),
                };
                Some((
                    entry.owner(),
                    crate::_project::project_final_outputs::_entry_schema(&concrete)
                        .fields
                        .keys()
                        .cloned()
                        .collect(),
                ))
            })
            .collect();
        diagnostics.extend(
            crate::_project::query_parameters::query_parameter_semantic_diagnostics(
                ast,
                semantic_result.module_relation_resolutions.as_ref(),
                semantic_result.module_catalogs.as_ref(),
                &input_fields,
            ),
        );
        Ok(Arc::new(Self {
            semantic_result,
            row_references,
            order_facts,
            verification,
            completion,
            effective_outputs,
            join_conditions,
            diagnostics,
        }))
    }
}

/// py: `_project/project_completed_semantics.py:598`
pub struct ProjectConcreteCompletedSemanticResult {
    pub roots: std::sync::Arc<
        crate::_project::project_completed_semantics::_ProjectCompletedSemanticRoots,
    >,
    pub single_match_requests:
        Vec<std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchRequest>>,
    pub single_matches:
        std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchSet>,
    pub semantic_result: std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    pub verification: std::sync::Arc<
        crate::_project::project_phase62_verification::ProjectPhase62VerificationResult,
    >,
    pub completion: std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    pub effective_outputs:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub ok: bool,
}
impl PartialEq for ProjectConcreteCompletedSemanticResult {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectConcreteCompletedSemanticResult {}
impl std::hash::Hash for ProjectConcreteCompletedSemanticResult {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectConcreteCompletedSemanticResult {
    /// py: line 620 (`__post_init__`)
    pub fn new(
        ast: &Ast,
        roots: Arc<_ProjectCompletedSemanticRoots>,
        single_match_requests: Vec<
            Arc<crate::_project::project_single_match::ProjectSingleMatchRequest>,
        >,
    ) -> Arc<Self> {
        use crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as E;
        let semantic_result = Arc::clone(&roots.semantic_result);
        let effective_outputs = Arc::clone(&roots.effective_outputs);
        // Producers may restate one diagnostic for the same source occurrence; the public
        // result reports each value once, in first-occurrence order.
        let mut unique: Vec<Arc<Diagnostic>> = Vec::new();
        for diagnostic in &roots.diagnostics {
            if !unique.contains(diagnostic) {
                unique.push(Arc::clone(diagnostic));
            }
        }
        let modules: Vec<pyvalue::PyStr> = semantic_result
            .modules
            .iter()
            .map(|module| module.path.clone())
            .collect();
        let mut diagnostics = _with_null_warnings(
            ast,
            &modules,
            &effective_outputs,
            &_without_latest_rows(ast, &semantic_result, &unique),
        );
        let single_matches = crate::_project::project_single_match::ProjectSingleMatchSet::new(
            ast,
            &effective_outputs,
            single_match_requests.clone(),
        );
        let fresh: Vec<_> = single_matches
            .diagnostics
            .iter()
            .filter(|diagnostic| !diagnostics.iter().any(|kept| Arc::ptr_eq(kept, diagnostic)))
            .cloned()
            .collect();
        diagnostics.extend(fresh);
        let entries_are_concrete = effective_outputs.entries.iter().all(|entry| {
            matches!(
                entry,
                E::ProjectExistingEffectiveOutput(_)
                    | E::ProjectCompletedEffectiveOutput(_)
                    | E::ProjectCompletedSetOutput(_)
                    | E::ProjectCompletedValuesOutput(_)
            )
        });
        let diagnostics = _named_calls(ast, &semantic_result, &diagnostics);
        let ok = entries_are_concrete
            && !diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity == Severity::Error);
        Arc::new(Self {
            verification: Arc::clone(&roots.verification),
            completion: Arc::clone(&roots.completion),
            roots,
            single_match_requests,
            single_matches,
            semantic_result,
            effective_outputs,
            diagnostics,
            ok,
        })
    }
}

/// py: `_project/project_completed_semantics.py:679`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCompletedSemanticResult {
    ProjectConcreteCompletedSemanticResult(
        std::sync::Arc<
            crate::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
        >,
    ),
    ProjectNonConcreteCompletedSemanticResult(
        std::sync::Arc<
            crate::_project::project_completed_semantics::ProjectNonConcreteCompletedSemanticResult,
        >,
    ),
}

/// Use the same strict WHERE tests as single-file analysis, but only for one
/// ordinary LEFT JOIN with completed project facts. Even in a self-join the
/// right input has its own introduction, independent of its source declaration.
fn left_join_where_warning(
    ast: &Ast,
    filter: &crate::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter,
) -> Option<Arc<Diagnostic>> {
    use crate::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as Resolution;
    use crate::_project::project_scalar_references::{_name_expr, ProjectScalarSourceField};
    use pietto_ast::ast_nodes::AuthoredJoinKind;
    use pietto_semantic::semantic::null_warnings;

    let analysis = filter.expression_analysis.as_ref()?;
    let env = &filter.namespace.binding_environment;
    let ([_, right], [join]) = (env.bindings.as_slice(), env.ledger.uses.as_slice()) else {
        return None;
    };
    let clause = ast.get(join.clause);
    let target = &right.binding.target.as_ref()?.target_occurrence;
    if clause.kind != AuthoredJoinKind::Left
        || clause.asof
        || clause.on_clause.is_none()
        || target.unnest.is_some()
    {
        return None;
    }
    let mut reads = std::collections::HashSet::new();
    for resolution in &analysis.resolutions {
        if let Resolution::ProjectScalarReferenceResolution(read) = resolution
            && let Some(field) = &read.target
            && let ProjectScalarSourceField::ProjectIRJoinedRowField(field) = &field.source_field
            && Arc::ptr_eq(&field.introduction_use, &right.introduction_use)
        {
            reads.insert(_name_expr(&read.reference.expression));
        }
    }
    // Resolutions refer to the expanded predicate, including relationship calls.
    let (test, leaf) = null_warnings::rejecting_where_reads(ast, analysis.normalized_expression())
        .find(|(_, leaf)| reads.contains(&null_warnings::leaf_expr(*leaf)))?;
    Some(null_warnings::left_join_where_warning(
        ast,
        test,
        leaf,
        &right.binding.name,
        false,
    ))
}

/// Place PIE-S2383 and PIE-S2385 for error-free relations before the first
/// later diagnostic of the same module or, in a module with none, before the
/// first diagnostic of a later module in `module_paths` order.
pub fn _with_null_warnings(
    ast: &Ast,
    module_paths: &[pyvalue::PyStr],
    effective_outputs: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
    >,
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use crate::_project::project_final_outputs::{
        ProjectEffectiveOutputCompletionEntry as E, ProjectFinalOutputRoot,
    };
    // Only build the index if a warning needs placement across modules.
    // Scanning all paths for each previous diagnostic would be cubic.
    let order = std::cell::LazyCell::new(|| module_paths.iter().collect::<indexmap::IndexSet<_>>());
    let rank = |path: Option<&pyvalue::PyStr>| path.and_then(|path| order.get_index_of(path));
    let mut result = diagnostics.to_vec();
    let mut insert = |warning: Arc<Diagnostic>| {
        let location = &warning.location;
        let mut position = None;
        for (index, other) in result.iter().enumerate() {
            let other = &other.location;
            if other.path == location.path {
                if (other.line, other.column) > (location.line, location.column) {
                    position = Some(index);
                    break;
                }
                position = Some(index + 1);
            }
        }
        let position = position.unwrap_or_else(|| {
            let module = rank(location.path.as_ref()).unwrap_or(module_paths.len());
            result
                .iter()
                .position(|diagnostic| {
                    rank(diagnostic.location.path.as_ref()).is_some_and(|other| other > module)
                })
                .unwrap_or(result.len())
        });
        result.insert(position, warning);
    };
    for entry in &effective_outputs.entries {
        let (schema, joined) = match entry {
            E::ProjectExistingEffectiveOutput(entry) => {
                (entry.fragment.semantic_facts().state.schema.clone(), None)
            }
            E::ProjectCompletedEffectiveOutput(entry) => {
                let joined = match &entry.root {
                    ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_) => None,
                    ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => Some(root),
                };
                (Some(Arc::clone(&entry.schema)), joined)
            }
            _ => continue,
        };
        let owner = entry.owner();
        let (span, select_items) = match &owner.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
                (ast.get(*id).span.clone(), &ast.get(*id).select_items)
            }
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
                (ast.get(*id).span.clone(), &ast.get(*id).select_items)
            }
            _ => continue,
        };
        let Some(schema) = schema.filter(|schema| !schema.is_unknown) else {
            continue;
        };
        if diagnostics.iter().any(|diagnostic| {
            diagnostic.severity == Severity::Error
                && pietto_semantic::semantic::analyzer::_within(
                    ast,
                    &diagnostic.location,
                    span.clone(),
                )
        }) {
            continue;
        }
        if let Some(root) = joined {
            let filter = &root.window_stage.input_aggregation.input_filter;
            if let Some(warning) = left_join_where_warning(ast, filter) {
                insert(warning);
            }
            continue;
        }
        for item in select_items {
            let Some(field) = ast
                .get(*item)
                .alias
                .as_ref()
                .and_then(|alias| schema.fields.get(alias))
            else {
                continue;
            };
            let Some(location) = field
                .provenance
                .as_ref()
                .filter(|provenance| provenance.untyped_null)
                .and_then(|provenance| provenance.location.clone())
            else {
                continue;
            };
            let untyped = field.resolved_type.kind
                == crate::_project::model::ProjectResolvedTypeKind::Unknown;
            let warning = Arc::new(Diagnostic::new(
                "PIE-S2385",
                Severity::Warning,
                format!(
                    "Project SQL emission is unavailable because `{}` {}; this warning does not change check's exit status, but emit-sql will refuse this relation.",
                    field.name,
                    if untyped {
                        "is an untyped all-None output"
                    } else {
                        "reads an untyped all-None value"
                    }
                ),
                Arc::clone(&location),
                None,
            ));
            insert(warning);
        }
    }
    result
}

/// py: `_project/project_completed_semantics.py:786`
pub fn _entry_error_diagnostics(
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let walked = _diagnostics_from_carrier(entry, &mut _VisitedCarriers::default());
    let mut retained_ids = std::collections::HashSet::new();
    walked
        .into_iter()
        .filter(|diagnostic| {
            diagnostic.severity == Severity::Error
                && retained_ids.insert(Arc::as_ptr(diagnostic) as usize)
        })
        .collect()
}

/// py: `_project/project_completed_semantics.py:808` (`_VISITED_CARRIERS`, a context variable
/// passed explicitly, blueprint 3.3). Carriers already walked by the current
/// identity-deduplicating projection, by address; each lives as long as the walked entry, so
/// no address is reused. The authority graph shares upstream entries, so a layered chain
/// reaches one carrier along exponentially many paths; a repeat visit only repeats
/// diagnostics that its first, already finished visit returned.
#[derive(Default)]
pub struct _VisitedCarriers(std::collections::HashSet<usize>);

/// A value `_diagnostics_from_carrier` walks: an optional or tuple carrier, a union of carrier
/// classes, or (through `Arc`) one carrier object. Python also records a walked tuple's
/// identity; a tuple's members are recorded with it, so that changes no result.
pub trait _Carrier {
    fn walk(&self, visited: &mut _VisitedCarriers) -> Vec<Arc<Diagnostic>>;
}

/// One class of the closed terminal authority graph; walked once per projection.
pub trait _CarrierObject: Sized {
    fn own(this: &Arc<Self>, visited: &mut _VisitedCarriers) -> Vec<Arc<Diagnostic>>;
}

impl<T: _CarrierObject> _Carrier for Arc<T> {
    fn walk(&self, visited: &mut _VisitedCarriers) -> Vec<Arc<Diagnostic>> {
        if visited.0.insert(Arc::as_ptr(self) as usize) {
            T::own(self, visited)
        } else {
            Vec::new()
        }
    }
}
impl<C: _Carrier> _Carrier for Option<C> {
    fn walk(&self, visited: &mut _VisitedCarriers) -> Vec<Arc<Diagnostic>> {
        self.as_ref()
            .map_or_else(Vec::new, |carrier| carrier.walk(visited))
    }
}
impl<C: _Carrier> _Carrier for Vec<C> {
    fn walk(&self, visited: &mut _VisitedCarriers) -> Vec<Arc<Diagnostic>> {
        self.iter().flat_map(|item| item.walk(visited)).collect()
    }
}

/// py: `_project/project_completed_semantics.py:813`. Project exact diagnostics from the
/// closed terminal authority graph.
pub fn _diagnostics_from_carrier<C: _Carrier + ?Sized>(
    carrier: &C,
    visited: &mut _VisitedCarriers,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    carrier.walk(visited)
}

/// `_CarrierObject` impls: `|this, visited| parts` lists, in Python's order, the class's own
/// diagnostics and the carriers it walks.
macro_rules! carrier_objects {
    ($($ty:ty => |$this:ident, $visited:ident| [$($part:expr),* $(,)?];)*) => {
        $(impl _CarrierObject for $ty {
            fn own($this: &Arc<Self>, $visited: &mut _VisitedCarriers) -> Vec<Arc<Diagnostic>> {
                let _ = &$visited;
                [$($part),*].concat()
            }
        })*
    };
}

/// `_Carrier` impls of unions: each listed variant walks its object; the others project
/// nothing.
macro_rules! carrier_unions {
    ($($ty:ty { $($variant:ident),* $(,)? })*) => {
        $(impl _Carrier for $ty {
            #[allow(unreachable_patterns)]
            fn walk(&self, visited: &mut _VisitedCarriers) -> Vec<Arc<Diagnostic>> {
                match self {
                    $(Self::$variant(item) => item.walk(visited),)*
                    _ => Vec::new(),
                }
            }
        })*
    };
}

mod carriers {
    use super::{_Carrier, _CarrierObject, _VisitedCarriers, _ordinary_row_diagnostics};
    use crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness;
    use crate::_project::let_scope_facts::ProjectRelationLetScopeFacts;
    use crate::_project::module_relation_resolution::ProjectResolvedSetOperand;
    use crate::_project::module_semantic_fact_preservation::{
        ProjectModuleRelationSemanticFacts, ProjectModuleWindowOutputFact,
    };
    use crate::_project::project_completion::{
        ProjectEffectiveOutputEntry, ProjectEffectiveOutputTerminal,
        ProjectJoinedCompletionReadiness,
    };
    use crate::_project::project_current_join_inputs::{
        ProjectCurrentInputBlocker, ProjectCurrentJoinInputFailure,
    };
    use crate::_project::project_final_outputs::{
        ProjectCompletionBlocker, ProjectConcreteNoJoinWhere,
        ProjectEffectiveOutputCompletionEntry, ProjectEffectiveOutputCompletionTerminal,
        ProjectNoJoinHiddenWindowComputation, ProjectNoJoinQualify, ProjectNoJoinReplayRoot,
        ProjectNoJoinScalarExpression, ProjectNonConcreteRelationLimit,
        ProjectNonConcreteRelationOrdering, ProjectRelationOrderingBlocker,
    };
    use crate::_project::project_join_conditions::ProjectJoinCondition;
    use crate::_project::project_joined_aggregation::{
        ProjectConcreteJoinedAggregation, ProjectJoinedAggregateIssue,
        ProjectJoinedAggregateResult, ProjectJoinedAggregationResult, ProjectJoinedGroupKeyIssue,
        ProjectJoinedGroupKeyResult, ProjectJoinedSatisfyingAnalysis,
        ProjectJoinedSelectedOutputIssue, ProjectNonConcreteJoinedAggregation,
    };
    use crate::_project::project_joined_qualify::{
        _ProjectQualifyPredicateAnalysis, ProjectConcreteJoinedQualify, ProjectJoinedQualifyResult,
        ProjectNonConcreteJoinedQualify,
    };
    use crate::_project::project_joined_row_filter::{
        ProjectConcreteJoinedRowFilter, ProjectJoinedRowFilterResult,
        ProjectNonConcreteJoinedRowFilter,
    };
    use crate::_project::project_joined_row_semantics::{
        ProjectConcreteJoinedRowSemantics, ProjectJoinedRowSemanticsResult,
        ProjectNonConcreteJoinedRowSemantics,
    };
    use crate::_project::project_joined_windows::{
        ProjectConcreteJoinedWindowStage, ProjectConcreteWindowComputation,
        ProjectHiddenWindowComputationResult, ProjectJoinedWindowStageResult,
        ProjectNonConcreteJoinedWindowStage, ProjectNonConcreteWindowComputation,
        ProjectWindowComputationResult,
    };
    use crate::_project::project_scalar_namespaces::{
        ProjectConcreteJoinedLetNamespaces, ProjectConcreteJoinedNamespaceExpression,
        ProjectJoinedLetNamespaceResult, ProjectJoinedLetValue,
        ProjectJoinedNamespaceExpressionResult, ProjectNonConcreteJoinedLetNamespaces,
        ProjectNonConcreteJoinedNamespaceExpression,
    };
    use crate::_project::project_set_operations::{ProjectSetBlocker, ProjectSetFailure};
    use pietto_diag::errors::Diagnostic;
    use std::sync::Arc;

    carrier_objects! {
        ProjectSetFailure => |this, visited| [
            this.diagnostics.clone(),
            this.scope.base_entry.walk(visited),
            this.blockers.walk(visited),
        ];
        ProjectResolvedSetOperand => |this, visited| [this.diagnostics.clone()];
        ProjectCurrentJoinInputFailure => |this, visited| [this.blockers.walk(visited)];
        ProjectJoinCondition => |this, visited| [this.diagnostics.clone()];
        ProjectEffectiveOutputTerminal => |this, visited| [
            this.cycle_blocker
                .iter()
                .flat_map(|blocker| &blocker.cycles)
                .flat_map(|cycle| cycle.diagnostics.iter().cloned())
                .collect(),
            this.fragment.semantic_facts().walk(visited),
            this.joined_completion.walk(visited),
            this.pending_entries.walk(visited),
        ];
        ProjectEffectiveOutputCompletionTerminal => |this, visited| [
            this.diagnostics.clone(),
            this.blocker.walk(visited),
            this.joined_qualify.walk(visited),
            this.replay_root.walk(visited),
            this.upstream_entry.walk(visited),
        ];
        ProjectNoJoinReplayRoot => |this, visited| [this.blocker.walk(visited)];
        ProjectModuleRelationSemanticFacts => |this, visited| [
            this.helper_diagnostics.clone(),
            {
                let windows = this.window_outputs.walk(visited);
                _ordinary_row_diagnostics(this, &windows)
            },
            this.aggregate_grouped_clause_readiness.walk(visited),
        ];
        ProjectModuleWindowOutputFact => |this, visited| [this.diagnostics.clone()];
        ProjectConcreteJoinedRowSemantics => |this, visited| [this.namespaces.walk(visited)];
        ProjectNonConcreteJoinedRowSemantics => |this, visited| [this.namespaces.walk(visited)];
        ProjectConcreteJoinedLetNamespaces => |this, visited| [
            this.diagnostics.clone(),
            this.values.walk(visited),
        ];
        ProjectNonConcreteJoinedLetNamespaces => |this, visited| [this.diagnostics.clone()];
        ProjectJoinedLetValue => |this, visited| [this.diagnostics.clone()];
        ProjectConcreteJoinedNamespaceExpression => |this, visited| [this.diagnostics.clone()];
        ProjectNonConcreteJoinedNamespaceExpression => |this, visited| [this.diagnostics.clone()];
        ProjectConcreteJoinedRowFilter => |this, visited| [
            this.diagnostics.clone(),
            this.expression_analysis.walk(visited),
        ];
        ProjectNonConcreteJoinedRowFilter => |this, visited| [
            this.diagnostics.clone(),
            this.expression_analysis.walk(visited),
        ];
        ProjectConcreteJoinedAggregation => |this, visited| [
            this.diagnostics.clone(),
            this.input_filter.walk(visited),
            this.satisfying.walk(visited),
        ];
        ProjectNonConcreteJoinedAggregation => |this, visited| [
            this.diagnostics.clone(),
            this.input_filter.walk(visited),
            this.group_key_results.walk(visited),
            this.aggregate_results.walk(visited),
            this.selected_output_issues.walk(visited),
            this.satisfying.walk(visited),
        ];
        ProjectJoinedGroupKeyIssue => |this, visited| [this.diagnostics.clone()];
        ProjectJoinedAggregateIssue => |this, visited| [
            this.diagnostics.clone(),
            this.argument_analysis.walk(visited),
        ];
        ProjectJoinedSelectedOutputIssue => |this, visited| [this.diagnostics.clone()];
        ProjectJoinedSatisfyingAnalysis => |this, visited| [this.diagnostics.clone()];
        ProjectConcreteJoinedWindowStage => |this, visited| [
            this.diagnostics.clone(),
            this.input_aggregation.walk(visited),
            this.computations.walk(visited),
        ];
        ProjectNonConcreteJoinedWindowStage => |this, visited| [
            this.diagnostics.clone(),
            this.input_aggregation.walk(visited),
            this.attempts.walk(visited),
        ];
        ProjectConcreteWindowComputation => |this, visited| [this.diagnostics.clone()];
        ProjectNonConcreteWindowComputation => |this, visited| [this.diagnostics.clone()];
        ProjectConcreteJoinedQualify => |this, visited| [
            this.diagnostics.clone(),
            this.window_stage.walk(visited),
            this.hidden_computations.walk(visited),
        ];
        ProjectNonConcreteJoinedQualify => |this, visited| [
            this.diagnostics.clone(),
            this.window_stage.walk(visited),
            this.hidden_attempts.walk(visited),
        ];
        _ProjectQualifyPredicateAnalysis => |this, visited| [this.diagnostics.clone()];
        ProjectNoJoinScalarExpression => |this, visited| [this.diagnostics.clone()];
        ProjectConcreteNoJoinWhere => |this, visited| [
            this.diagnostics.clone(),
            this.expression_analysis.walk(visited),
        ];
        ProjectNoJoinHiddenWindowComputation => |this, visited| [this.diagnostics.clone()];
        ProjectNoJoinQualify => |this, visited| [
            this.predicate.walk(visited),
            this.hidden_attempts.walk(visited),
        ];
        ProjectNonConcreteRelationOrdering => |this, visited| [
            this.diagnostics.clone(),
            this.blocker.walk(visited),
        ];
        ProjectNonConcreteRelationLimit => |this, visited| [this.diagnostics.clone()];
        ProjectRelationLetScopeFacts => |this, visited| [this.diagnostics.clone()];
        ProjectAggregateGroupedClauseReadiness => |this, visited| [this.diagnostics.clone()];
    }

    carrier_unions! {
        ProjectEffectiveOutputCompletionEntry {
            ProjectEffectiveOutputTerminal, ProjectEffectiveOutputCompletionTerminal
        }
        ProjectEffectiveOutputEntry { ProjectEffectiveOutputTerminal }
        ProjectJoinedCompletionReadiness { ProjectJoinedRowSemanticsResult }
        ProjectJoinedRowSemanticsResult {
            ProjectConcreteJoinedRowSemantics, ProjectNonConcreteJoinedRowSemantics
        }
        ProjectJoinedLetNamespaceResult {
            ProjectConcreteJoinedLetNamespaces, ProjectNonConcreteJoinedLetNamespaces
        }
        ProjectJoinedNamespaceExpressionResult {
            ProjectConcreteJoinedNamespaceExpression, ProjectNonConcreteJoinedNamespaceExpression
        }
        ProjectJoinedRowFilterResult {
            ProjectConcreteJoinedRowFilter, ProjectNonConcreteJoinedRowFilter
        }
        ProjectJoinedGroupKeyResult { ProjectJoinedGroupKeyIssue }
        ProjectJoinedAggregateResult { ProjectJoinedAggregateIssue }
        ProjectJoinedAggregationResult {
            ProjectConcreteJoinedAggregation, ProjectNonConcreteJoinedAggregation
        }
        ProjectJoinedWindowStageResult {
            ProjectConcreteJoinedWindowStage, ProjectNonConcreteJoinedWindowStage
        }
        ProjectWindowComputationResult {
            ProjectConcreteWindowComputation, ProjectNonConcreteWindowComputation
        }
        ProjectHiddenWindowComputationResult {
            ProjectConcreteWindowComputation, ProjectNonConcreteWindowComputation
        }
        ProjectJoinedQualifyResult {
            ProjectConcreteJoinedQualify, ProjectNonConcreteJoinedQualify
        }
        ProjectCurrentInputBlocker { Entry }
        ProjectSetBlocker { Operand, Entry }
        ProjectCompletionBlocker {
            ProjectConcreteJoinedWindowStage,
            ProjectConcreteJoinedAggregation,
            ProjectNonConcreteRelationOrdering,
            ProjectConcreteJoinedNamespaceExpression,
            ProjectNonConcreteJoinedNamespaceExpression,
            ProjectNonConcreteJoinedQualify,
            ProjectNonConcreteRelationLimit,
            ProjectRelationLetScopeFacts,
            ProjectNoJoinScalarExpression,
            ProjectModuleWindowOutputFact,
            ProjectNoJoinQualify,
            ProjectConcreteNoJoinWhere,
            WindowOutputs,
            ProjectAggregateGroupedClauseReadiness,
            ProjectEffectiveOutputTerminal,
            ProjectEffectiveOutputCompletionTerminal,
            ProjectSetFailure,
            ProjectCurrentJoinInputFailure,
            JoinConditions,
            ProjectNonConcreteJoinedRowSemantics,
        }
        ProjectRelationOrderingBlocker { NoJoinScalar, JoinedAggregation, JoinedNamespace }
    }
}

/// py: `_project/project_completed_semantics.py:1012`
pub const _BARE_FALLBACK: &str = "Project relation semantic completion is unavailable: ";

/// py: `_project/project_completed_semantics.py:1015`. `reported` with each of `ordered`
/// just before the first diagnostic inside its relation's span listed after every one there
/// that precedes it in source, else last.
pub fn _in_source_order(
    ast: &pietto_ast::ast_nodes::Ast,
    reported: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
    ordered: &[(
        pietto_ast::ast_nodes::Span,
        std::sync::Arc<pietto_diag::errors::Diagnostic>,
    )],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let _ = ast;
    let mut reported = reported.to_vec();
    for (span, diagnostic) in ordered {
        let here = (diagnostic.location.line, diagnostic.location.column);
        let start = (i64::from(span.line), i64::from(span.column));
        let end = (i64::from(span.end_line), i64::from(span.end_column));
        let inside: Vec<(usize, bool)> = reported
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                let at = (item.location.line, item.location.column);
                item.location.path.as_ref() == span.path.as_deref() && start <= at && at < end
            })
            .map(|(index, item)| (index, (item.location.line, item.location.column) < here))
            .collect();
        let last = inside
            .iter()
            .filter(|(_, earlier)| *earlier)
            .map(|(index, _)| *index as i64)
            .max()
            .unwrap_or(-1);
        let position = inside
            .iter()
            .map(|(index, _)| *index)
            .find(|index| *index as i64 > last)
            .unwrap_or(reported.len());
        reported.insert(position, Arc::clone(diagnostic));
    }
    reported
}

/// py: `_project/project_completed_semantics.py:1043`. Whether `diagnostic` is a relation's
/// fallback without a cause and one of `errors` lies inside that relation.
pub fn _bare_fallback_beside(
    diagnostic: &std::sync::Arc<pietto_diag::errors::Diagnostic>,
    errors: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> bool {
    let location = &diagnostic.location;
    diagnostic.code == "PIE-S2333"
        && diagnostic.message.starts_with(_BARE_FALLBACK)
        && !diagnostic.message.contains(&pyvalue::PyStr::from("("))
        && errors.iter().any(|error| {
            let at = (error.location.line, error.location.column);
            error.location.path == location.path
                && (location.line, location.column) <= at
                // Python compares `(line, column) < (end_line, end_column)` with `None` ends
                // only on located spans; a relation's fallback always has both.
                && location
                    .end_line
                    .zip(location.end_column)
                    .is_some_and(|end| at < end)
        })
}

/// py: `_project/project_completed_semantics.py:1064`. Also whether the fallback names no cause
/// of its own (it may still name a form a project leaves without a type, `_untyped_form`).
pub fn _fallback_diagnostic(
    ast: &Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    read_types: Option<
        &IndexMap<pietto_ast::ast_nodes::Expr, Arc<pietto_semantic::semantic::model::ValueType>>,
    >,
    input: Option<&crate::_project::model::ProjectRowSchema>,
) -> Result<(std::sync::Arc<pietto_diag::errors::Diagnostic>, bool), pyvalue::PyError> {
    use crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as E;
    use DefinitionOrValuesRelationDefEtcab6652 as Occ;
    if !matches!(
        entry,
        E::ProjectEffectiveOutputTerminal(_) | E::ProjectEffectiveOutputCompletionTerminal(_)
    ) {
        return Err(crate::_project::model::type_error(
            "Project completion fallback requires an exact terminal.",
        ));
    }
    let owner = entry.owner();
    let span = match &owner.definition {
        Occ::Definition(Definition::SourceDef(id)) => ast.get(*id).span.clone(),
        Occ::Definition(Definition::TableDef(id)) => ast.get(*id).span.clone(),
        Occ::Definition(Definition::QueryDef(id)) => ast.get(*id).span.clone(),
        Occ::ValuesRelationDef(id) => ast.get(*id).span.clone(),
        Occ::TableFunctionRelationDef(id) => ast.get(*id).span.clone(),
        _ => {
            return Err(crate::_project::model::type_error(
                "Project completion diagnostic requires a relation definition.",
            ));
        }
    };
    let name = &owner.identity.declared_name;
    // A source without a shape stops only itself; say what it needs.
    let cause = match &owner.definition {
        Occ::Definition(Definition::SourceDef(id)) if ast.get(*id).shape_name.is_none() => format!(
            " (source {name} has no shape, which a project needs to type its rows: write `source {name}: <shape> = ...`)"
        ),
        _ => _fanout_cause(ast, entry)?,
    };
    let bare = cause.is_empty();
    // No parenthesis: `_bare_fallback_beside` still reads such a fallback as bare.
    let untyped = match (&owner.definition, bare) {
        (Occ::Definition(Definition::TableDef(id)), true) => _untyped_form(
            ast,
            &ast.get(*id).select_items,
            ast.get(*id).let_clause,
            read_types,
            input,
        ),
        (Occ::Definition(Definition::QueryDef(id)), true) => _untyped_form(
            ast,
            &ast.get(*id).select_items,
            ast.get(*id).let_clause,
            read_types,
            input,
        ),
        _ => None,
    }
    .map_or_else(String::new, |form| format!("; {form}"));
    Ok((
        Arc::new(Diagnostic::new(
            "PIE-S2333",
            Severity::Error,
            format!("{_BARE_FALLBACK}{name}{cause}{untyped}"),
            Arc::new(SourceLocation::new(
                span.path.as_deref().cloned(),
                span.line.into(),
                span.column.into(),
                Some(span.end_line.into()),
                Some(span.end_column.into()),
            )),
            None,
        )),
        bare,
    ))
}

/// The way past a refusal that only a project makes, in every message that names it: a single
/// file refuses the forms that only a project has (docs/language.md, Single files and projects),
/// so the way is there only for a source without them.
pub const SINGLE_FILE: &str = "emit from a single file, unless the source uses a form that it \
     refuses, such as an imported name, a header parameter or a set operation";

/// The form of a relation's SELECT or `let` values that a project leaves without a result type,
/// so that its completion fails without an error of its own: a `/` that reads a Decimal, or a
/// `None` output. `read_types` types the relation's field reads.
fn _untyped_form(
    ast: &Ast,
    select_items: &[pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>],
    let_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetClause>>,
    read_types: Option<
        &IndexMap<pietto_ast::ast_nodes::Expr, Arc<pietto_semantic::semantic::model::ValueType>>,
    >,
    input: Option<&crate::_project::model::ProjectRowSchema>,
) -> Option<String> {
    use pietto_ast::ast_nodes::{Expr, LiteralValue};
    use pietto_semantic::semantic::aggregates::{child_expressions, contains_semantic_aggregate};
    let lets: Vec<(String, Expr)> = let_clause
        .map(|clause| {
            ast.get(clause)
                .bindings
                .iter()
                .map(|binding| (ast.get(*binding).name.clone(), ast.get(*binding).expression))
                .collect()
        })
        .unwrap_or_default();
    let is_none = |expression: Expr| matches!(expression, Expr::LiteralExpr(id) if matches!(ast.get(id).value, LiteralValue::None));
    let decimal = |value_type: &pietto_semantic::semantic::model::ValueType| match value_type
        .resolved_type
        .kind
    {
        pietto_semantic::semantic::model::TypeKind::Builtin => {
            value_type.resolved_type.name == "Decimal"
        }
        pietto_semantic::semantic::model::TypeKind::TypeAlias => value_type
            .resolved_type
            .definition
            .and_then(|definition| ast.cast::<pietto_ast::ast_nodes::TypeDef>(definition))
            .is_some_and(|definition| ast.get(ast.get(definition).base).name == "Decimal"),
        _ => false,
    };
    // A field of the input row: its type is canonical there, as `Decimal`.
    let input_decimal = |node: Expr| {
        let name = match node {
            Expr::NameExpr(id) => ast.get(id).name.clone(),
            Expr::DottedNameExpr(id) => ast.get(id).parts.join("."),
            _ => return false,
        };
        input.is_some_and(|schema| {
            schema
                .fields
                .get(&name)
                .or_else(|| {
                    name.rsplit_once('.')
                        .and_then(|(_, field)| schema.fields.get(field))
                })
                .is_some_and(|field| field.resolved_type.name == "Decimal")
        })
    };
    let reads_decimal = |root: Expr| {
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            if input_decimal(node)
                || read_types
                    .and_then(|types| types.get(&node))
                    .is_some_and(|value_type| decimal(value_type))
            {
                return true;
            }
            pending.extend(child_expressions(ast, node));
        }
        false
    };
    let mut pending: Vec<Expr> = select_items
        .iter()
        .map(|item| ast.get(*item).expression)
        .chain(lets.iter().map(|(_, value)| *value))
        .collect();
    let outputs: Vec<Expr> = select_items
        .iter()
        .map(|item| ast.get(*item).expression)
        .collect();
    if outputs.iter().any(|output| {
        is_none(*output)
            || matches!(output, Expr::NameExpr(id)
                if lets.iter().any(|(name, value)| name == &ast.get(*id).name && is_none(*value)))
    }) {
        return Some(
            "a None output has no type in a project: select a typed value that may be None \
             instead, such as `x if test else None` with a typed `x`, or a field of a typed VALUES let"
                .to_owned(),
        );
    }
    while let Some(node) = pending.pop() {
        if let Expr::BinaryExpr(id) = node
            && ast.get(id).operator == "/"
            && (reads_decimal(ast.get(id).left) || reads_decimal(ast.get(id).right))
        {
            // A single file emits no quotient of two aggregates in one SELECT item.
            let staged = if contains_semantic_aggregate(ast, node) {
                "select the aggregates in one query, divide them in another that reads it, and "
            } else {
                ""
            };
            return Some(format!(
                "a `/` that reads a Decimal has no result type in a project; for the target's own \
                 division, {staged}{SINGLE_FILE}"
            ));
        }
        pending.extend(child_expressions(ast, node));
    }
    None
}

/// py: `_project/project_completed_semantics.py:1103`. Name what each JOIN without `on`
/// needs once its target is concrete.
pub fn _join_causes(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    conditions: Option<&crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion>,
    nested: Option<
        &std::sync::Arc<crate::_project::nested_relation_facts::ProjectNestedRelationFactSet>,
    >,
) -> Vec<(
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>,
    String,
)> {
    use crate::_project::project_relationship_uses as uses_module;
    use crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
    let typed_unnests: Vec<_> = nested
        .map(|nested| {
            nested
                .unnest_inputs
                .iter()
                .filter(|fact| fact.nested_type.is_some())
                .map(|fact| Arc::clone(&fact.occurrence))
                .collect()
        })
        .unwrap_or_default();
    let (uses, entries) = match conditions {
        None => return Vec::new(),
        Some(Conditions::ProjectJoinConditionSet(set)) => (&set.uses, &set.entries),
        Some(Conditions::ProjectJoinConditionCompletion(set)) => {
            (&set.historical.uses, &set.entries)
        }
    };
    let owner = entry.owner();
    let mut found = Vec::new();
    for ledger in &uses.ledgers {
        if !Arc::ptr_eq(&ledger.owner, &owner) {
            continue;
        }
        for r#use in &ledger.uses {
            if matches!(
                uses_module::project_join_mode(ast, r#use.clause).as_str(),
                "M3" | "M5"
            ) {
                let matching: Vec<_> = entries
                    .iter()
                    .filter(|condition| Arc::ptr_eq(&condition.r#use, r#use))
                    .collect();
                let [condition] = matching[..] else {
                    panic!(
                        "ValueError: Named JOIN diagnostics require one exact operative condition."
                    );
                };
                let environment = &condition.environment;
                assert!(
                    Arc::ptr_eq(&condition.ledger, ledger)
                        && matches!(&environment.source_candidates[..],
                            [candidate] if Arc::ptr_eq(candidate, &ledger.bindings[0]))
                        && environment
                            .bindings
                            .last()
                            .is_some_and(|last| Arc::ptr_eq(last, &r#use.target_binding)),
                    "ValueError: Named JOIN diagnostics lost their explicit input scope."
                );
                // Terminal/resolution/condition errors remain in _final_diagnostics.
                continue;
            }
            let target = &r#use.target_binding.target;
            if r#use.target_binding.output.is_none()
                && !target.as_ref().is_some_and(|target| {
                    target.target_occurrence.unnest.is_some()
                        && typed_unnests.contains(
                            &crate::_project::model::project_declaration_occurrence_identity(
                                &target.target_occurrence,
                            ),
                        )
                })
            {
                continue;
            }
            let names: Vec<String> = uses_module::project_join_visible_bindings(ast, ledger, r#use)
                .iter()
                .map(|binding| binding.name.clone())
                .collect();
            let clause = ast.get(r#use.clause);
            let cause = if clause.asof && !names.is_empty() {
                pietto_semantic::_asof_join::missing_on_message(
                    &names[0],
                    &clause.target_binding_name,
                )
            } else {
                format!(
                    "JOIN {}: write `on` with the condition that matches {} to {}",
                    clause.target_binding_name,
                    _or_list(&names),
                    clause.target_relation_name
                )
            };
            found.push((r#use.clause, cause));
        }
    }
    found
}

/// py: `_project/project_completed_semantics.py:1188`. PIE-S2333 at a JOIN without `on`,
/// with its cause.
pub fn _join_cause_diagnostic(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>,
    cause: &str,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    let span = &ast.get(clause).span;
    Arc::new(Diagnostic::new(
        "PIE-S2333",
        Severity::Error,
        format!(
            "Project relation semantic completion is unavailable: {} ({cause})",
            entry.owner().identity.declared_name
        ),
        Arc::new(SourceLocation::new(
            span.path.as_deref().cloned(),
            span.line.into(),
            span.column.into(),
            Some(span.end_line.into()),
            Some(span.end_column.into()),
        )),
        None,
    ))
}

/// py: `_project/project_completed_semantics.py:1210`
pub fn _or_list(names: &[String]) -> String {
    match names {
        [name] => name.clone(),
        [init @ .., last] => format!("{} or {last}", init.join(", ")),
        [] => panic!("IndexError: tuple index out of range"),
    }
}

/// py: `_project/project_completed_semantics.py:1214`. This relation's own joined
/// aggregation when it is refused; a relation that merely reads a refused one has none.
pub fn _refused_aggregation(
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
) -> Option<
    std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectNonConcreteJoinedAggregation,
    >,
> {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationResult as Aggregation;
    use crate::_project::project_joined_qualify::ProjectJoinedQualifyResult as Qualify;
    use crate::_project::project_joined_windows::ProjectJoinedWindowStageResult as Stage;
    let crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry::ProjectEffectiveOutputCompletionTerminal(terminal) = entry else {
        return None;
    };
    let Some(Qualify::ProjectNonConcreteJoinedQualify(qualify)) = &terminal.joined_qualify else {
        return None;
    };
    let Stage::ProjectNonConcreteJoinedWindowStage(stage) = &qualify.window_stage else {
        return None;
    };
    match &stage.input_aggregation {
        Aggregation::ProjectNonConcreteJoinedAggregation(aggregation) => {
            Some(Arc::clone(aggregation))
        }
        Aggregation::ProjectConcreteJoinedAggregation(_) => None,
    }
}

/// py: `_project/project_completed_semantics.py:1239`. Name the JOINs that may repeat this
/// relation's own aggregate rows.
pub fn _fanout_cause(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
) -> Result<String, pyvalue::PyError> {
    // Fan-out is the refusal's root only when no other issue precedes it in the reason
    // ladder; a mixed projection (PIE-S2312) reports its fan-out at each aggregate instead.
    let Some(aggregation) = _refused_aggregation(entry).filter(|aggregation| {
        aggregation.reason
            == crate::_project::project_joined_aggregation::ProjectJoinedAggregationNonConcreteReason::AggregateAlgebraRequired
    }) else {
        return Ok(String::new());
    };
    let risky = _fanout_linkages(ast, &aggregation);
    let clause = if risky.is_empty() {
        _REPEATED_ROWS.to_owned()
    } else {
        _fanout_clause(ast, &risky)?
    };
    // PIE-S2333 names a cause only when it names a JOIN or a remedy, then the route that a
    // single file's PIE-S2381 gives.
    Ok(if clause == _REPEATED_ROWS {
        String::new()
    } else {
        format!(
            " ({clause}{})",
            pietto_semantic::semantic::join_fanout::TWO_LEVEL_ROUTE
        )
    })
}

/// py: `_project/project_completed_semantics.py:1260`. The aggregates that may read rows a
/// JOIN repeats, in SELECT order, but for a `first` or `last` that is a SELECT item: it is
/// PIE-S2334 over any JOIN rows (`ordered_value_facts`), so no remedy named here admits it.
pub fn _fanout_linkages(
    ast: &pietto_ast::ast_nodes::Ast,
    aggregation: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectNonConcreteJoinedAggregation,
    >,
) -> Vec<
    std::sync::Arc<crate::_project::project_joined_aggregation::ProjectJoinedAggregateGrainLinkage>,
> {
    use pietto_ast::ast_nodes::Expr;
    use pietto_semantic::semantic::aggregates::ORDERED_VALUE_AGGREGATE_NAMES;

    aggregation
        .grain_linkages
        .iter()
        .filter(|linkage| {
            let aggregate = &linkage.aggregate;
            !linkage.multiplicity_exposures.is_empty()
                && !(ORDERED_VALUE_AGGREGATE_NAMES.contains(&aggregate.function_name.as_str())
                    && ast.get(aggregate.item).expression == Expr::CallExpr(aggregate.call))
        })
        .cloned()
        .collect()
}

/// py: `_project/project_completed_semantics.py:1275`. The entry's own errors with
/// `_mixed_aggregate_diagnostics` merged in source order; when any of those is reported and all
/// lie in one file, sorted as a single file sorts (`analyzer._diagnostic_order`).
pub fn _entry_and_mixed_aggregate_diagnostics(
    ast: &mut pietto_ast::ast_nodes::Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    read_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
        >,
    >,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
) -> Result<Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>, pyvalue::PyError> {
    let own = _entry_error_diagnostics(entry);
    let mut mixed = _mixed_aggregate_diagnostics(ast, entry, read_types)?;
    mixed.extend(_twin_diagnostics(ast, entry, read_types, completion)?);
    let mut merged =
        crate::_project::module_semantic_fact_preservation::merge_in_source_order(&own, &mixed);
    // Every Rust diagnostic is located, so only the number of paths decides.
    let one_path = merged
        .iter()
        .all(|diagnostic| diagnostic.location.path == merged[0].location.path);
    if !mixed.is_empty() && one_path {
        merged.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
    }
    Ok(merged)
}

/// py: `_twin_diagnostics`: the errors of the clauses after a refused WHERE or `let:` clause, as
/// the relation's twin analysed past it reports them, which a single file reports beside that
/// refusal.
fn _twin_diagnostics(
    ast: &mut pietto_ast::ast_nodes::Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    read_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
        >,
    >,
    completion: &std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
) -> Result<Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>, pyvalue::PyError> {
    use crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as E;
    let twin = match entry {
        E::ProjectEffectiveOutputCompletionTerminal(terminal) => terminal.twin.clone(),
        _ => crate::_project::project_final_outputs::joined_let_twin(ast, completion, entry)?,
    };
    let Some(twin) = twin else {
        return Ok(Vec::new());
    };
    let namespace = twin
        .joined_qualify
        .as_ref()
        .map(crate::_project::project_final_outputs::qualify_namespace);
    // As in a single file, a read of a binding that PIE-S2329 refuses is no
    // unknown field anywhere, and one of any refused binding in an ANY
    // predicate reports nothing.
    let rejected = namespace
        .as_ref()
        .map(|namespace| namespace.rejected.clone())
        .unwrap_or_default();
    let refused = namespace
        .as_ref()
        .map(|namespace| namespace.refused_names(ast))
        .unwrap_or_default();
    Ok(_entry_and_mixed_aggregate_diagnostics(
        ast,
        &E::ProjectEffectiveOutputCompletionTerminal(twin),
        read_types,
        completion,
    )?
    .into_iter()
    .filter(|diagnostic| {
        diagnostic.code != "PIE-S2102"
            || !(rejected.iter().any(|name| {
                diagnostic.message == format!("Unknown field: {name}")
                    || diagnostic
                        .message
                        .starts_with(&format!("Unknown field: {name};"))
            }) || refused.iter().any(|name| {
                diagnostic.message
                    == format!("Unknown or unavailable field in ANY predicate: {name}")
            }))
    })
    .collect())
}

/// py: `_project/project_completed_semantics.py:1303`. What a single file also reports of a
/// JOIN relation whose aggregate is mixed with another projection without GROUP BY
/// (PIE-S2312): a PIE-S2381 at each aggregate that may read rows a JOIN repeats (unless a read
/// fails there) and the errors of its other SELECT items, windows, QUALIFY and ORDER BY keys,
/// by position, then by code.
pub fn _mixed_aggregate_diagnostics(
    ast: &mut pietto_ast::ast_nodes::Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    read_types: Option<
        &indexmap::IndexMap<
            pietto_ast::ast_nodes::Expr,
            std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
        >,
    >,
) -> Result<Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>, pyvalue::PyError> {
    use crate::_project::project_joined_aggregation::ProjectJoinedSelectedOutputIssueKind as Kind;
    let Some(aggregation) = _refused_aggregation(entry).filter(|aggregation| {
        aggregation
            .selected_output_issues
            .iter()
            .any(|issue| issue.kind == Kind::MixedGlobalRowProjection)
    }) else {
        return Ok(Vec::new());
    };
    let (found, read_fails) = crate::_project::project_final_outputs::mixed_aggregate_diagnostics(
        ast,
        &aggregation,
        read_types,
    );
    // The aggregates whose fan-out `_fanout_cause` names when it is the refusal's root; here
    // PIE-S2312 is.
    let linkages = if read_fails {
        Vec::new()
    } else {
        _fanout_linkages(ast, &aggregation)
    };
    let mut reported: Vec<Arc<Diagnostic>> = linkages
        .iter()
        .map(|linkage| {
            // A cause that names no JOIN and no remedy is the bare one, as a single file's
            // PIE-S2381 states it, with its two-level route.
            let cause = _fanout_clause(ast, std::slice::from_ref(linkage))?;
            let mut chars = cause.chars();
            let first: String = chars
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .collect();
            let span = &ast.get(linkage.aggregate.call).span;
            Ok(Arc::new(Diagnostic::new(
                "PIE-S2381",
                Severity::Error,
                format!(
                    "{first}{}{}",
                    chars.as_str(),
                    pietto_semantic::semantic::join_fanout::TWO_LEVEL_ROUTE
                ),
                Arc::new(SourceLocation::new(
                    span.path.as_deref().cloned(),
                    span.line.into(),
                    span.column.into(),
                    Some(span.end_line.into()),
                    Some(span.end_column.into()),
                )),
                None,
            )))
        })
        .collect::<Result<_, pyvalue::PyError>>()?;
    reported.extend(found);
    reported.sort_by(|left, right| {
        (left.location.line, left.location.column, &left.code).cmp(&(
            right.location.line,
            right.location.column,
            &right.code,
        ))
    });
    Ok(reported)
}

/// py: `_project/project_completed_semantics.py:1356`
pub type _Factors =
    std::collections::HashSet<crate::_project::project_grain::ProjectGrainFactorIdentity>;

/// py: `_project/project_completed_semantics.py:1357`
pub type _Dependency = (
    crate::_project::project_completed_semantics::_Factors,
    crate::_project::project_completed_semantics::_Factors,
);

/// One refused aggregate of `_fanout_clause`: the factors it reads, its own dependencies and the
/// positions of its `unmatched_only_joins`.
type _Seed = (
    _Factors,
    Vec<_Dependency>,
    std::collections::BTreeSet<usize>,
);

/// py: `_project/project_completed_semantics.py:1359`
pub const _REPEATED_ROWS: &str = "an aggregate may read rows that a JOIN repeats";

/// py: `_project/project_completed_semantics.py:1362`. Name the repeating JOINs and only
/// remedies the grain engine accepts, as the bare text of the fan-out cause: `_REPEATED_ROWS`
/// alone when it names no JOIN and no remedy.
///
/// Every remedy is checked with the engine's own dependency closure: applied alone, it must
/// bring each refused aggregate's closure to the full JOIN grain. A group key is offered only
/// for an input that has a strict key or is a source. A remedy that cannot be derived this way
/// is left out.
#[allow(clippy::mutable_key_type)] // factor identities hash by value; no lock is read
pub fn _fanout_clause(
    ast: &pietto_ast::ast_nodes::Ast,
    risky: &[std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectJoinedAggregateGrainLinkage,
    >],
) -> Result<String, pyvalue::PyError> {
    use crate::_project::project_current_joins::ProjectCurrentBinaryJoin as Join;
    use crate::_project::project_relationship_uses::ProjectRelationBindingOccurrence as Binding;
    use crate::py::ProjectAnyFieldOrProjectAnyLetValue as Candidate;
    use crate::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as AnyBinding;
    use pietto_ast::ast_nodes::AuthoredJoinKind;
    use std::collections::{BTreeSet, HashSet};

    let address = |binding: &Arc<Binding>| Arc::as_ptr(binding) as usize;
    let first = risky.first().ok_or_else(|| {
        crate::_project::model::value_error("Fan-out requires a repeated aggregate.")
    })?;
    let region = &first.multifact_region;
    let index = &region.evidence()?.grain_index;
    let joins = &region.region.joins;
    let final_grain = &first.final_grain;
    let r#final: _Factors = final_grain.active.iter().cloned().collect();
    // Each refused aggregate's seed with the dependencies only it may use (without
    // `unmatched_only`, as though no JOIN matched nothing) and the LEFT JOINs that keep every
    // row it reads without a match (`unmatched_only_joins`).
    let seeds_of = |unmatched_only: bool| -> Result<Vec<_Seed>, pyvalue::PyError> {
        use crate::_project::project_joined_aggregation as aggregation;
        risky
            .iter()
            .map(|linkage| {
                let aggregate = &linkage.aggregate;
                let own = aggregation::own_dependencies(ast, aggregate, unmatched_only)?
                    .iter()
                    .map(|fact| {
                        (
                            fact.determinants.iter().cloned().collect(),
                            fact.dependents.iter().cloned().collect(),
                        )
                    })
                    .collect();
                let unmatched = aggregation::unmatched_only_joins(ast, aggregate)?;
                let seed = linkage.combined_seed.factors.iter().cloned().collect();
                Ok((seed, own, unmatched))
            })
            .collect()
    };
    let seeds = seeds_of(true)?;
    let closure =
        |factors: &_Factors, extra: &[_Dependency]| -> Result<_Factors, pyvalue::PyError> {
            let mut current = factors.clone();
            loop {
                let seed: Vec<_> = current.iter().cloned().collect();
                let closed: _Factors = crate::_project::project_grain::grain_dependency_closure(
                    index,
                    &crate::_project::project_multifact::_factor_set(index, &seed)?,
                )?
                .factors
                .iter()
                .cloned()
                .collect();
                let mut grown = closed.clone();
                for (lhs, rhs) in extra {
                    if lhs.is_subset(&closed) {
                        grown.extend(rhs.iter().cloned());
                    }
                }
                if grown == closed {
                    return Ok(closed);
                }
                current = grown;
            }
        };
    // The factors a strict key of this input protects (the engine's law); an input the final
    // grain does not carry (a SEMI or ANTI target) protects nothing and fails closed to no
    // factors.
    let localized = |properties: &Arc<
        crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    >,
                     r#use: &Arc<crate::_project::project_ir::ProjectIRJoinInputUseOccurrence>|
     -> _Factors {
        crate::_project::project_multifact::try_localized_input_factors(
            &properties.grain,
            &crate::py::ProjectIRJoinInputUseOccurrenceOrCompiledGrainUse::ProjectIRJoinInputUseOccurrence(
                Arc::clone(r#use),
            ),
            final_grain,
        )
        .map(|factors| factors.into_iter().collect())
        .unwrap_or_default()
    };
    // A key can be declared only on a source, through its shape.
    let is_source = |binding: &Binding| {
        binding.target.as_ref().is_some_and(|target| {
            matches!(
                target.target_occurrence.definition,
                DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(_))
            )
        })
    };
    let is_prior = |join: &Join, binding: &Arc<Binding>| {
        join.left_fields.iter().any(|(prior, _)| {
            prior
                .as_ref()
                .is_some_and(|prior| Arc::ptr_eq(prior, binding))
        })
    };
    let earlier = |join: &Join| -> Vec<Arc<Binding>> {
        let bindings = &join.condition.environment.bindings;
        bindings
            .split_last()
            .map_or(&[][..], |(_, init)| init)
            .iter()
            .filter(|binding| is_prior(join, binding))
            .cloned()
            .collect()
    };
    let source_bindings = |join: &Join| -> Vec<Arc<Binding>> {
        let condition = &join.condition;
        let own = &condition.r#use.target_binding;
        let mut read: HashSet<usize> = condition
            .references
            .iter()
            .filter_map(|reference| reference.target.as_ref())
            .filter(|target| !Arc::ptr_eq(&target.binding, own))
            .map(|target| address(&target.binding))
            .collect();
        read.extend(
            condition
                .mandatory_equalities
                .iter()
                .flat_map(|equality| [&equality.left, &equality.right])
                .filter(|field| !Arc::ptr_eq(&field.binding, own))
                .map(|field| address(&field.binding)),
        );
        // ANY is opaque to scalar references; its checked captures own outer reads.
        let mut pending: Vec<_> = condition
            .environment
            .existence_values
            .iter()
            .rev()
            .cloned()
            .collect();
        while let Some(value) = pending.pop() {
            for capture in value.captures() {
                if let Some(Candidate::ProjectAnyField(target)) = capture.target() {
                    let reader = match &target.binding {
                        AnyBinding::ProjectAnyRowBinding(item) => Arc::as_ptr(item) as usize,
                        AnyBinding::ProjectRelationBindingOccurrence(item) => address(item),
                        AnyBinding::ProjectResolvedModuleRelationReference(item) => {
                            Arc::as_ptr(item) as usize
                        }
                    };
                    if reader != address(own) {
                        read.insert(reader);
                    }
                }
            }
            pending.extend(value.nested.iter().rev().cloned());
        }
        // Repeated reads share one binding edge; every distinct prior input remains.
        earlier(join)
            .into_iter()
            .filter(|binding| read.contains(&address(binding)))
            .collect()
    };

    // Each named row input (the FROM binding and every JOIN binding), its binding and its
    // factors.
    let missing_input = || {
        crate::_project::model::value_error("Fan-out requires both JOIN inputs and a FROM binding.")
    };
    let first_join = joins.first().ok_or_else(missing_input)?;
    let from_binding = first_join
        .condition
        .ledger
        .bindings
        .first()
        .ok_or_else(missing_input)?;
    let mut inputs: IndexMap<String, (Arc<Binding>, _Factors)> = IndexMap::new();
    inputs.insert(
        from_binding.name.clone(),
        (
            Arc::clone(from_binding),
            localized(
                &first_join.left_input,
                first_join.input_uses.first().ok_or_else(missing_input)?,
            ),
        ),
    );
    let mut edges: Vec<(&Arc<Join>, _Factors, _Factors)> = Vec::new();
    let mut disconnected: Vec<&Arc<Join>> = Vec::new();
    for join in joins {
        let [_, right] = join.input_uses.as_slice() else {
            return Err(missing_input());
        };
        let target = localized(&join.right_input, right);
        let mut source_inputs = source_bindings(join);
        if source_inputs.is_empty() {
            disconnected.push(join);
            source_inputs = earlier(join);
        }
        let sources: Vec<_Factors> = source_inputs
            .iter()
            .filter_map(|binding| {
                inputs
                    .get(&binding.name)
                    .filter(|(input, _)| Arc::ptr_eq(input, binding))
                    .map(|(_, factors)| factors.clone())
            })
            .collect();
        let target_binding = &join.r#use.target_binding;
        inputs.insert(
            target_binding.name.clone(),
            (Arc::clone(target_binding), target.clone()),
        );
        edges.extend(
            sources
                .into_iter()
                .map(|source| (join, source, target.clone())),
        );
    }

    let grouped = |picked: &[String]| -> Result<bool, pyvalue::PyError> {
        let protected: _Factors = picked
            .iter()
            .flat_map(|name| inputs[name.as_str()].1.iter().cloned())
            .collect();
        for (seed, own, _) in &seeds {
            if !r#final.is_subset(&closure(&seed.union(&protected).cloned().collect(), own)?) {
                return Ok(false);
            }
        }
        Ok(true)
    };

    let keyed: Vec<String> = inputs
        .iter()
        .filter(|(_, (binding, factors))| {
            !factors.is_empty()
                && (is_source(binding)
                    || binding.output.as_ref().is_some_and(|output| {
                        output.keys.iter().any(|key| {
                            key.strength
                                == crate::_project::project_row_keys::ProjectRowUniquenessStrength::Strict
                        })
                    }))
        })
        .map(|(name, _)| name.clone())
        .collect();
    // An `on` equality proves only the keys its condition can match, so only a
    // source or a query that keeps a key among its outputs is named.
    let matchable: HashSet<usize> = joins
        .iter()
        .flat_map(|join| &join.condition.match_inputs)
        .filter(|(binding, properties)| !properties.keys.is_empty() || is_source(binding))
        .map(|(binding, _)| address(binding))
        .collect();
    let mut picked: Vec<String> = keyed
        .iter()
        .filter(|name| matchable.contains(&address(&inputs[name.as_str()].0)))
        .cloned()
        .collect();
    if grouped(&picked)? {
        for name in picked.clone() {
            let rest: Vec<String> = picked
                .iter()
                .filter(|item| **item != name)
                .cloned()
                .collect();
            if grouped(&rest)? {
                picked = rest;
            }
        }
    } else {
        picked.clear();
    }

    // The JOINs that may repeat what these aggregates read, and whether one that matches
    // nothing is left out: without `own_row` each of them, else those whose earlier side the
    // aggregate reads, which such a JOIN never repeats.
    type Repeating<'a> = Result<(Vec<&'a Arc<Join>>, bool), pyvalue::PyError>;
    let repeating_joins = |seeds: &[_Seed], own_row: bool| -> Repeating<'_> {
        let (mut repeating, mut left_out) = (Vec::new(), false);
        for (position, join) in joins.iter().enumerate() {
            if disconnected.iter().any(|item| Arc::ptr_eq(item, join)) {
                if risky
                    .iter()
                    .flat_map(|linkage| &linkage.multiplicity_exposures)
                    .any(|exposure| Arc::ptr_eq(&exposure.join, join))
                {
                    repeating.push(join);
                }
                continue;
            }
            'edges: for (_, source, target) in
                edges.iter().filter(|(edge, _, _)| Arc::ptr_eq(edge, join))
            {
                if source.is_empty() || target.is_empty() {
                    continue;
                }
                // An INNER or LEFT JOIN whose `on` matches a unique key of its target joins each
                // row it reads at most once: it repeats none of the rows the aggregate reads on
                // its earlier side. A RIGHT or FULL JOIN also keeps target rows without a match.
                let at_most_one =
                    matches!(join.kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Left)
                        && crate::_project::project_current_joins::current_forward_at_most_one(
                            &join.condition,
                        );
                for (seed, own, unmatched_only) in seeds {
                    let reached = closure(seed, own)?;
                    let (read_source, read_target) =
                        (source.is_subset(&reached), target.is_subset(&reached));
                    if read_source != read_target && !(read_source && at_most_one) {
                        if unmatched_only.contains(&position) && !(own_row && read_target) {
                            left_out = true;
                            continue;
                        }
                        repeating.push(join);
                        break 'edges;
                    }
                }
            }
        }
        Ok((repeating, left_out))
    };
    let (mut repeating, left_out) = repeating_joins(&seeds, false)?;
    // A JOIN that matches nothing repeats at most its own row of NULLs. Where no other JOIN is
    // named, these aggregates are judged again without the rule that any input determines that
    // row, so it is named only for one that reads the row.
    if repeating.is_empty() && left_out {
        (repeating, _) = repeating_joins(&seeds_of(false)?, true)?;
    }
    let repeated: Vec<String> = repeating
        .iter()
        .map(|join| format!("JOIN {}", join.r#use.target_binding.name))
        .collect();
    if !repeating.is_empty() && repeating.iter().all(|join| ast.get(join.r#use.clause).asof) {
        // An asof JOIN already matches its keys in `on`.
        picked.clear();
    }
    let mut remedies: Vec<String> = Vec::new();
    let others = "use `any(...)` for an input that only filters rows, or aggregate in a separate query first";
    if !picked.is_empty() {
        // A picked input whose key an `on` already matches needs no new match. Where that JOIN
        // NULL-extends the other side of the match (LEFT for an earlier input, RIGHT or FULL for
        // its own input), the match holds only on rows the JOIN matched: the aggregate reads the
        // rows it keeps without a match. Nothing proves a FULL JOIN's match of an earlier
        // input's key, so an input only such JOINs match is not named. A LEFT JOIN that keeps
        // every row a refused aggregate reads without a match matches nothing there and proves
        // no key.
        let mut to_match: Vec<String> = Vec::new();
        let mut unmatched: BTreeSet<usize> = BTreeSet::new();
        for name in &picked {
            let binding = &inputs[name.as_str()].0;
            let own = |join: &Join| Arc::ptr_eq(binding, &join.r#use.target_binding);
            let matching: Vec<(usize, &Arc<Join>)> = joins
                .iter()
                .enumerate()
                .filter(|(position, join)| {
                    !seeds.iter().any(|(_, _, only)| only.contains(position))
                        && join
                            .condition
                            .key_matches
                            .iter()
                            .any(|proof| Arc::ptr_eq(&proof.binding, binding))
                })
                .collect();
            let outer: Vec<usize> = matching
                .iter()
                .filter(|(_, join)| {
                    (join.kind == AuthoredJoinKind::Left && !own(join))
                        || (matches!(join.kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full)
                            && own(join))
                })
                .map(|(position, _)| *position)
                .collect();
            if !outer.is_empty() {
                unmatched.extend(outer);
            } else if matching.is_empty()
                || !matching
                    .iter()
                    .all(|(_, join)| join.kind == AuthoredJoinKind::Full && !own(join))
            {
                to_match.push(name.clone());
            }
        }
        let mut parts: Vec<String> = Vec::new();
        if !to_match.is_empty() {
            // Grouping by such a key would pass too, but would change the result's grain, so
            // the remedies keep the authored GROUP BY.
            let noun = if to_match.len() == 1 {
                "a unique key"
            } else {
                "unique keys"
            };
            parts.push(format!("match {noun} of {} in `on`", _and_list(&to_match)));
        }
        if !unmatched.is_empty() {
            let names: Vec<String> = joins
                .iter()
                .enumerate()
                .filter(|(position, _)| unmatched.contains(position))
                .map(|(_, join)| format!("JOIN {}", join.r#use.target_binding.name))
                .collect();
            let verb = if names.len() == 1 { "keeps" } else { "keep" };
            parts.push(format!(
                "read no row that {} {verb} without a match",
                _and_list(&names)
            ));
        }
        parts.push(others.to_owned());
        remedies.push(parts.join(", "));
    } else if grouped(&keyed)? {
        remedies.push(others.to_owned());
    }
    let cause = if repeated.is_empty() {
        _REPEATED_ROWS.to_owned()
    } else {
        let mut unique: Vec<String> = Vec::new();
        for name in repeated {
            if !unique.contains(&name) {
                unique.push(name);
            }
        }
        format!(
            "an aggregate may read rows repeated by {}",
            _and_list(&unique)
        )
    };
    Ok(if remedies.is_empty() {
        cause
    } else {
        format!("{cause}; {}", remedies.join(", or "))
    })
}

/// py: `_project/project_completed_semantics.py:1634`
pub fn _and_list(names: &[String]) -> String {
    match names {
        [name] => name.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
        [] => panic!("IndexError: tuple index out of range"),
    }
}

/// py: `_project/project_completed_semantics.py:1638`. Each carrier's diagnostics, its
/// window computations' included, each with the PIE-S2805 of the nested field reads it
/// types; those of QUALIFY, else ORDER BY, follow only when no earlier error stops the
/// relation.
pub fn _ordinary_row_diagnostics(
    facts: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
    >,
    windows: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use crate::_project::module_semantic_fact_preservation::with_nested_references as merge;
    let nested = &facts.nested_references;
    let mut earlier = merge(
        facts
            .let_scope_facts
            .as_ref()
            .map_or(&[][..], |scope| &scope.diagnostics),
        &nested.lets,
    );
    earlier.extend(_read_diagnostics(facts));
    earlier.extend(merge(
        facts
            .where_fact
            .as_ref()
            .map_or(&[][..], |fact| &fact.diagnostics),
        &nested.r#where,
    ));
    let selected: Vec<_> = facts
        .select_expressions
        .iter()
        .flat_map(|selected| selected.diagnostics.iter().cloned())
        .collect();
    // Only a body with JOIN inputs has `distinct`, and no `projection`.
    let projection: Vec<_> = nested
        .projection
        .iter()
        .chain(&nested.distinct)
        .cloned()
        .collect();
    earlier.extend(merge(&selected, &projection));
    earlier.extend(merge(windows, &nested.windows));
    if facts
        .helper_diagnostics
        .iter()
        .chain(&earlier)
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return earlier;
    }
    earlier.extend(if nested.qualify.is_empty() {
        nested.order.iter().cloned()
    } else {
        nested.qualify.iter().cloned()
    });
    earlier
}

/// A failed projection has no row to order. In a simple query its output
/// names and its input may nevertheless be exact. A bare ORDER BY key that
/// names neither is wrong independently of the projection's field errors.
fn independent_order_keys(
    ast: &Ast,
    facts: &crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
    errors: &mut Vec<Arc<Diagnostic>>,
) {
    use crate::_project::project_final_outputs::{_DerivedRelation, _output_names};
    use pietto_ast::ast_nodes::Expr;
    use pietto_semantic::semantic::relation_schemas::_unknown_field_diagnostic;
    let DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) =
        facts.owner.definition
    else {
        return;
    };
    let query = ast.get(id);
    let Some(order) = query.order_by_clause else {
        return;
    };
    let Some(input) = facts.input_state.as_ref().and_then(|s| s.schema.as_ref()) else {
        return;
    };
    if input.is_unknown
        || facts.owner.authored_block.is_some()
        || !query.join_clauses.is_empty()
        || !query.join_filters.is_empty()
        || !query.parameters.is_empty()
        || !query.naming_declarations.is_empty()
        || !query.named_windows.is_empty()
        || query.let_clause.is_some()
        || query.where_clause.is_some()
        || query.group_by_clause.is_some()
        || query.qualify_clause.is_some()
        || query.satisfying_clause.is_some()
        || query.distinct_clause.is_some()
        || facts.aggregate_grouped_clause_readiness.is_some()
        || !facts.window_outputs.is_empty()
        || !facts.scalar_reads.is_empty()
        || !facts.collect_reads.is_empty()
        || errors.is_empty()
        || errors.iter().any(|d| {
            d.code != "PIE-S2102"
                || d.severity != Severity::Error
                || (d.location.line, d.location.column)
                    >= (
                        ast.get(order).span.line.into(),
                        ast.get(order).span.column.into(),
                    )
        })
    {
        return;
    }
    let (Some(outputs), _) = _output_names(ast, &_DerivedRelation::QueryDef(id)) else {
        return;
    };
    let outputs: std::collections::BTreeSet<_> = outputs.into_iter().collect();
    for item in &ast.get(order).items {
        if let Expr::NameExpr(id) = ast.get(*item).expression {
            let name = &ast.get(id).name;
            if !input.fields.contains_key(name) && !outputs.contains(name) {
                errors.push(_unknown_field_diagnostic(ast, id));
            }
        }
    }
}

/// py: `_project/project_completed_semantics.py:1678`. The owner's own scalar and Collect
/// read refusals.
pub fn _read_diagnostics(
    facts: &std::sync::Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
    >,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    facts
        .scalar_reads
        .iter()
        .filter_map(|item| item.diagnostic.clone())
        .chain(
            facts
                .collect_reads
                .iter()
                .filter_map(|item| item.diagnostic.clone()),
        )
        .collect()
}

/// py: `_project/project_completed_semantics.py:1689`. Report each module's repeated enum
/// members as single-file checks do.
pub fn _enum_member_diagnostics(
    ast: &Ast,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let mut diagnostics = Vec::new();
    for module in &semantic_result.modules {
        let parsed = module
            .parsed_input
            .as_ref()
            .expect("AssertionError: module script");
        for definition in &ast.get(parsed.script).definitions {
            if let Definition::EnumDef(id) = definition {
                diagnostics.extend(
                    pietto_semantic::semantic::analyzer::_duplicate_enum_member_diagnostics(
                        ast, *id,
                    ),
                );
            }
        }
    }
    diagnostics
}

/// py: `_project/project_completed_semantics.py:1703`. Check each module's declarations as
/// single-file checks do, each type name in its module's namespace, imported types included.
pub fn _declaration_diagnostics(
    ast: &mut Ast,
    shadows: &pietto_semantic::_builtin_shadows::ShadowScope,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let resolutions = semantic_result
        .module_type_source_resolutions
        .as_ref()
        .expect("ValueError: Declaration checks require resolved module types.");
    let modules: Vec<_> = semantic_result
        .modules
        .iter()
        .map(|module| {
            let parsed = module
                .parsed_input
                .as_ref()
                .expect("AssertionError: module script");
            let environments = resolutions.find_module_path(&module.path);
            let [environment] = &environments[..] else {
                panic!("ValueError: Declaration checks require one exact module scope.");
            };
            let types: IndexMap<String, Definition> = environment
                .symbols
                .iter()
                .filter(|symbol| {
                    symbol.namespace() == crate::_project::model::ProjectSymbolNamespace::Type
                })
                .filter_map(|symbol| match &symbol.target_occurrence.definition {
                    DefinitionOrValuesRelationDefEtcab6652::Definition(definition) => {
                        Some((symbol.local_name.clone(), *definition))
                    }
                    _ => None,
                })
                .collect();
            (parsed.script, types, environment.blocked_type_names.clone())
        })
        .collect();
    pietto_semantic::semantic::analyzer::check_module_declarations(ast, shadows, &modules)
}

/// py: `_project/project_completed_semantics.py:1733` (`shadows`: the project's
/// `builtin_shadows` scope, which `_declaration_diagnostics` checks under).
#[allow(clippy::mutable_key_type)] // diagnostics hash by value; no lock is read
pub fn _final_diagnostics(
    ast: &mut Ast,
    shadows: &pietto_semantic::_builtin_shadows::ShadowScope,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    effective_outputs: &std::sync::Arc<
        crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
    >,
    retired: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
    shapes: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
    orders: &[std::sync::Arc<
        crate::_project::project_completed_semantics::ProjectCompletedOrderFacts,
    >],
) -> Result<Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>, pyvalue::PyError> {
    use crate::_project::model::ProjectRelationRowSchemaReason as RowReason;
    use crate::_project::module_catalog::ProjectDeclarationOccurrence as Occurrence;
    use crate::_project::module_relation_resolution::ProjectModuleRelationResolutionIssueStatus as IssueStatus;
    use crate::_project::project_final_outputs::{
        CHECKED_ORDER_REASONS, ProjectEffectiveOutputCompletionEntry as E,
        ProjectRelationOrderingResult,
    };
    use crate::py::ProjectDeclarationOccurrenceOrBool as Cause;
    use crate::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutput as OrderEntry;
    use crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
    use std::collections::{HashMap, HashSet};

    let id = |diagnostic: &Arc<Diagnostic>| Arc::as_ptr(diagnostic) as usize;
    let at = |owner: &Arc<Occurrence>| Arc::as_ptr(owner) as usize;
    let retired_ids: HashSet<usize> = retired.iter().map(id).collect();
    // A check reports no other ORDER result of an existing entry.
    let ambiguous_orders: HashMap<usize, Vec<Arc<Diagnostic>>> = orders
        .iter()
        .filter_map(|facts| match &facts.ordering {
            ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering)
                if CHECKED_ORDER_REASONS.contains(&ordering.reason) =>
            {
                let entry = match &facts.entry {
                    OrderEntry::ProjectExistingEffectiveOutput(entry) => {
                        Arc::as_ptr(entry) as usize
                    }
                    OrderEntry::ProjectCompletedEffectiveOutput(entry) => {
                        Arc::as_ptr(entry) as usize
                    }
                };
                Some((entry, ordering.diagnostics.clone()))
            }
            _ => None,
        })
        .collect();
    // What stops the project route of a relation that a relation with JOIN inputs reads only
    // on that route: reported with the relation, whose readers with JOIN inputs follow it and
    // keep the errors of their JOIN conditions.
    let joined_stops: HashMap<usize, Vec<Arc<Diagnostic>>> = effective_outputs
        .joined_route_stops
        .iter()
        .map(|stop| {
            (
                at(&stop.owner),
                _entry_error_diagnostics(&E::ProjectEffectiveOutputCompletionTerminal(Arc::clone(
                    stop,
                ))),
            )
        })
        .collect();
    let mut terminals: IndexMap<usize, E> = IndexMap::new();
    for entry in &effective_outputs.entries {
        if matches!(
            entry,
            E::ProjectEffectiveOutputTerminal(_) | E::ProjectEffectiveOutputCompletionTerminal(_)
        ) {
            terminals.insert(at(&entry.owner()), entry.clone());
        }
    }
    // An EXPLICIT_MODULES project never publishes the LEGACY_FLAT admission text of a JOIN or
    // set operation that does not complete: what stops it is reported instead.
    let admissions: HashSet<Arc<Diagnostic>> = terminals
        .values()
        .flat_map(|entry| _legacy_admission_diagnostics(ast, &entry.owner().definition))
        .collect();
    let mut retained: Vec<Arc<Diagnostic>> = semantic_result
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            !retired_ids.contains(&id(diagnostic)) && !admissions.contains(*diagnostic)
        })
        .cloned()
        .collect();
    // Enum, shape and other declarations are checked before the relations using them, each
    // kind per module in selected-module order.
    retained.extend(_enum_member_diagnostics(ast, semantic_result));
    retained.extend(shapes.iter().cloned());
    retained.extend(_declaration_diagnostics(ast, shadows, semantic_result));
    let conditions = effective_outputs.operative_conditions.as_ref();
    let (owner_conditions, condition_diagnostics, condition_predicates) = match conditions {
        None => (&[][..], &[][..], None),
        Some(Conditions::ProjectJoinConditionSet(set)) => (
            &set.entries[..],
            &set.diagnostics[..],
            Some(Arc::clone(&set.predicates)),
        ),
        Some(Conditions::ProjectJoinConditionCompletion(set)) => (
            &set.entries[..],
            &set.diagnostics[..],
            Some(set.predicates()),
        ),
    };
    // A relationship declaration's own errors precede the calls that cannot use it, as in a
    // single file.
    if let Some(predicates) = &condition_predicates {
        retained.extend(predicates.diagnostics.iter().cloned());
    }
    let mut retained_ids: HashSet<usize> = retained.iter().map(id).collect();
    // Module resolution reports a relation whose own name or FROM does not resolve (a
    // duplicate, unknown or ambiguous name); it gets no fallback beside that error, as in a
    // single file.
    let resolution_reported = retained
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error);
    let nested = semantic_result.nested_relation_facts.as_ref();
    let semantic_facts = semantic_result.module_semantic_facts.as_ref();
    let facts_of = |owner: &Arc<Occurrence>| {
        semantic_facts.map_or_else(Vec::new, |facts| facts.find_owner(owner))
    };
    let reported_values: HashSet<Arc<Diagnostic>> = retained
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .cloned()
        .collect();
    // Each relation's expression reads (`any(...)`, `exists`, `scalar`, `in`) with the issues
    // of a read whose name does not resolve: the name's own, or a relation cycle of the
    // reader, which a read that closes it reports.
    let resolutions = semantic_result.module_relation_resolutions.as_ref();
    let type_sources = semantic_result.module_type_source_resolutions.as_ref();
    let mut expression_reads: HashMap<usize, Vec<Cause>> = HashMap::new();
    for environment in resolutions.iter().flat_map(|set| &set.environments) {
        for item in &environment.expression_reads {
            let owner = &item.read.owner;
            let cause = match &item.target_symbol {
                Some(target) => {
                    Cause::ProjectDeclarationOccurrence(Arc::clone(&target.target_occurrence))
                }
                None => {
                    let issues: Vec<_> = environment
                        .find_scoped_issues(owner, &item.read.relation_name(ast))
                        .into_iter()
                        .chain(
                            environment
                                .issues
                                .iter()
                                .filter(|issue| {
                                    issue
                                        .relation_cycle
                                        .iter()
                                        .any(|member| Arc::ptr_eq(member, owner))
                                })
                                .cloned(),
                        )
                        .collect();
                    Cause::Bool(issues.iter().any(|issue| {
                        issue
                            .diagnostic
                            .iter()
                            .chain(&issue.suppressing_diagnostics)
                            .any(|diagnostic| reported_values.contains(diagnostic))
                    }))
                }
            };
            expression_reads.entry(at(owner)).or_default().push(cause);
        }
    }

    // Whether an error reports why a source's shape does not resolve or has a field that does
    // not: one in the source's own module (at the source or at the import that fails), or a
    // root elsewhere, such as an export that the import's target module refuses or a field of
    // the shape in another module.
    let shape_failure_reported = |ast: &Ast, owner: &Arc<Occurrence>| -> bool {
        let DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(source)) =
            owner.definition
        else {
            panic!("TypeError: a shape failure is a source's");
        };
        let source_node = ast.get(source);
        if reported_values
            .iter()
            .any(|item| item.location.path.as_ref() == source_node.span.path.as_deref())
        {
            return true;
        }
        let path = &owner.identity.module_path;
        let mut roots: Vec<Arc<Diagnostic>> = resolutions
            .iter()
            .flat_map(|set| set.find_module_path(path))
            .flat_map(|environment| environment.issues.clone())
            .filter(|issue| {
                issue.status == IssueStatus::TypeSourceDiagnosticBlocked
                    && issue
                        .occurrences
                        .iter()
                        .any(|item| Arc::ptr_eq(item, owner))
            })
            .flat_map(|issue| issue.suppressing_diagnostics.clone())
            .collect();
        // A type name blocked by an import's own error, also one whose target refuses the
        // export: the shape name, or a field type of the shape the source names.
        let mut names: Vec<(pyvalue::PyStr, Option<String>)> =
            vec![(path.clone(), source_node.shape_name.clone())];
        for environment in type_sources
            .iter()
            .flat_map(|set| set.find_module_path(path))
        {
            for resolved in environment.find_source(ast, source) {
                let shape = &resolved.target_symbol.target_occurrence;
                let DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::ShapeDef(
                    shape_def,
                )) = shape.definition
                else {
                    panic!("TypeError: a source's shape is a ShapeDef");
                };
                names.extend(ast.get(shape_def).fields().into_iter().map(|field| {
                    (
                        shape.identity.module_path.clone(),
                        Some(ast.get(ast.get(field).type_expr).name.clone()),
                    )
                }));
            }
        }
        for (module_path, name) in &names {
            let Some(name) = name else { continue };
            for environment in type_sources
                .iter()
                .flat_map(|set| set.find_module_path(module_path))
            {
                if environment.blocked_type_names.contains(name) {
                    roots.extend(
                        environment
                            .issues
                            .iter()
                            .filter(|issue| issue.local_name.as_ref() == Some(name))
                            .flat_map(|issue| issue.suppressing_diagnostics.iter().cloned()),
                    );
                }
            }
        }
        roots.iter().any(|root| reported_values.contains(root))
    };

    // What stops this relation outside it: an input relation, or whether an error already
    // reports a name that does not resolve or what stops the project route of an input that
    // its JOIN reads.
    let stops = |ast: &Ast, entry: &E| -> Vec<Cause> {
        let owner = entry.owner();
        let mut found: Vec<Cause> = Vec::new();
        let joined = match &owner.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
                !ast.get(*id).join_clauses.is_empty()
            }
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
                !ast.get(*id).join_clauses.is_empty()
            }
            _ => false,
        };
        if joined {
            found.extend(
                effective_outputs
                    .dependencies
                    .iter()
                    .filter(|dependency| Arc::ptr_eq(&dependency.consumer, &owner))
                    .map(|dependency| {
                        Cause::Bool(
                            joined_stops
                                .get(&at(&dependency.target))
                                .is_some_and(|stop| !stop.is_empty()),
                        )
                    }),
            );
        }
        if let [facts] = &facts_of(&owner)[..] {
            let reason = facts.base_row_fact.state.reason;
            if reason == RowReason::UnknownSchema
                && matches!(
                    owner.definition,
                    DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(_))
                )
            {
                found.push(Cause::Bool(shape_failure_reported(ast, &owner)));
            } else if let Some(resolution) = &facts.resolution {
                // The FROM relation stops this one when it fails, also one whose row is known
                // before a later clause of it fails.
                found.push(Cause::ProjectDeclarationOccurrence(Arc::clone(
                    &resolution.target_symbol.target_occurrence,
                )));
            }
        }
        for condition in owner_conditions {
            if Arc::ptr_eq(&condition.ledger.owner, &owner) {
                found.extend(_blocked_inputs(condition, &reported_values));
            }
        }
        found.extend(
            expression_reads
                .get(&at(&owner))
                .into_iter()
                .flatten()
                .cloned(),
        );
        // A set operation's operands that fail.
        if let E::ProjectEffectiveOutputCompletionTerminal(terminal) = entry
            && let crate::_project::project_final_outputs::ProjectCompletionBlocker::ProjectSetFailure(
                failure,
            ) = &terminal.blocker
        {
            found.extend(failure.blockers.iter().filter_map(|item| match item {
                crate::_project::project_set_operations::ProjectSetBlocker::Entry(
                    entry @ (E::ProjectEffectiveOutputTerminal(_)
                    | E::ProjectEffectiveOutputCompletionTerminal(_)),
                ) => Some(Cause::ProjectDeclarationOccurrence(entry.owner())),
                _ => None,
            }));
        }
        found
    };

    let mut decided: HashMap<usize, bool> = HashMap::new();
    // Whether a reported failure outside this relation stops it: a name whose error is
    // reported, or a relation that fails, which reports its own error, its fallback or a
    // failure it follows. Of a cycle of failed relations, the one that closes the cycle reports
    // its fallback, which the others follow. The upstream relations are decided depth first
    // with an explicit stack, however long the chain of failed relations is.
    let mut follows = |ast: &Ast, entry: &E| -> bool {
        let key = at(&entry.owner());
        if let Some(stopped) = decided.get(&key) {
            return *stopped;
        }
        let mut deciding: HashSet<usize> = HashSet::from([key]);
        // Each relation being decided, its causes, the next one to read, and whether one
        // already stops it.
        let mut stack: Vec<(E, Vec<Cause>, usize, bool)> =
            vec![(entry.clone(), stops(ast, entry), 0, false)];
        while let Some((_, causes, next, stopped)) = stack.last_mut() {
            let mut upstream: Option<E> = None;
            if !*stopped {
                while let Some(cause) = causes.get(*next) {
                    *next += 1;
                    match cause {
                        Cause::Bool(value) => *stopped = *value,
                        Cause::ProjectDeclarationOccurrence(cause) => {
                            let cause = at(cause);
                            if terminals.contains_key(&cause) && !deciding.contains(&cause) {
                                *stopped = true;
                                if !decided.contains_key(&cause) {
                                    upstream = Some(terminals[&cause].clone());
                                }
                            }
                        }
                    }
                    if *stopped {
                        break;
                    }
                }
            }
            if let Some(upstream) = upstream {
                deciding.insert(at(&upstream.owner()));
                let causes = stops(ast, &upstream);
                stack.push((upstream, causes, 0, false));
                continue;
            }
            let (current, _, _, stopped) = stack.pop().expect("a relation being decided");
            let current = at(&current.owner());
            decided.insert(current, stopped);
            deciding.remove(&current);
        }
        decided[&key]
    };

    // The diagnostics of a JOIN condition that only say its input is unavailable, when what
    // stops that input is reported: a failed input or an earlier JOIN of the relation that
    // fails.
    let mut unavailable_ids: HashSet<usize> = HashSet::new();
    for condition in owner_conditions {
        if terminals.contains_key(&at(&condition.ledger.owner))
            && (_blocked_inputs(condition, &reported_values)
                .iter()
                .any(|cause| match cause {
                    Cause::Bool(value) => *value,
                    Cause::ProjectDeclarationOccurrence(cause) => {
                        terminals.contains_key(&at(cause))
                    }
                })
                || owner_conditions.iter().any(|prior| {
                    !prior.ready
                        && Arc::ptr_eq(&prior.ledger, &condition.ledger)
                        && prior.r#use.identity.join_position
                            < condition.r#use.identity.join_position
                }))
        {
            unavailable_ids.extend(condition.unavailable_diagnostics.iter().map(id));
        }
    }
    // A scalar or Collect read of a relation that fails says only that its columns are not
    // known; that relation reports its own failure.
    for entry in &effective_outputs.entries {
        for facts in facts_of(&entry.owner()) {
            let reads = facts
                .scalar_reads
                .iter()
                .map(|item| (&item.diagnostic, &item.read))
                .chain(
                    facts
                        .collect_reads
                        .iter()
                        .map(|item| (&item.diagnostic, &item.read)),
                );
            for (diagnostic, read) in reads {
                if let (Some(diagnostic), Some(target)) = (diagnostic, &read.target_symbol)
                    && matches!(diagnostic.code.as_str(), "PIE-S2348" | "PIE-S2803")
                    && diagnostic
                        .message
                        .ends_with(" are not known before completion.")
                    && terminals.contains_key(&at(&target.target_occurrence))
                {
                    unavailable_ids.insert(id(diagnostic));
                }
            }
        }
    }
    // A Collect read that is not typed has its own error: relation resolution reports its
    // target or place, or its read facts PIE-S2803 or PIE-S2804.
    let refused_collect_owners: HashSet<usize> = semantic_facts
        .iter()
        .flat_map(|set| &set.environments)
        .flat_map(|environment| &environment.relation_facts)
        .filter(|facts| {
            facts
                .collect_reads
                .iter()
                .any(|item| item.nested_type.is_none())
        })
        .map(|facts| at(&facts.owner))
        .collect();
    // An Unnest of one resolved binding whose field is not typed has its own error
    // (PIE-S2102, PIE-S2806) or its producer's: its JOIN reports nothing of its own, and
    // neither does the relation that writes it (D-S05-5). A binding that several inputs share
    // or that does not resolve explains no field, so that JOIN reports what any JOIN reports
    // (D-S05-2).
    let untyped_unnests: Vec<_> = nested
        .iter()
        .flat_map(|nested| &nested.unnest_inputs)
        .filter(|fact| fact.nested_type.is_none() && fact.source_target.is_some())
        .map(|fact| Arc::clone(&fact.occurrence))
        .collect();
    let unnest_conditions: Vec<_> = owner_conditions
        .iter()
        .filter(|condition| {
            condition
                .r#use
                .target_binding
                .target
                .as_ref()
                .is_some_and(|target| {
                    target.target_occurrence.unnest.is_some()
                        && untyped_unnests.contains(
                            &crate::_project::model::project_declaration_occurrence_identity(
                                &target.target_occurrence,
                            ),
                        )
                })
        })
        .collect();
    let unnest_owners: HashSet<usize> = unnest_conditions
        .iter()
        .map(|item| at(&item.ledger.owner))
        .collect();
    // Only the JOIN's input diagnostics are retired; its other errors stay (Gate-1 S05
    // section 5.1).
    let unnest_join_ids: HashSet<usize> = unnest_conditions
        .iter()
        .flat_map(|condition| &condition.diagnostics)
        .filter(|item| matches!(item.code.as_str(), "PIE-S2333" | "PIE-S2334" | "PIE-S2335"))
        .map(id)
        .collect();
    let unnest_join_sites: HashSet<_> = unnest_conditions
        .iter()
        .flat_map(|condition| {
            let clause = ast.get(condition.r#use.clause);
            std::iter::once(clause.span.clone())
                .chain(clause.on_clause.map(|on| ast.get(on).span.clone()))
        })
        .map(|span| _site_key(ast, span))
        .collect();
    let unnest_join_noise = |diagnostic: &Arc<Diagnostic>| {
        unnest_join_ids.contains(&id(diagnostic))
            || (diagnostic.code == "PIE-S2334"
                && unnest_join_sites.contains(&_location_key(&diagnostic.location)))
    };
    let final_entries: HashMap<usize, &E> = effective_outputs
        .entries
        .iter()
        .map(|entry| (at(&entry.owner()), entry))
        .collect();
    // The input row of a relation with JOINs: a field of a binding is read as `d.cost` or `cost`.
    let joined_row = |owner: &Arc<Occurrence>| {
        use crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
        let uses = match conditions? {
            Conditions::ProjectJoinConditionSet(set) => &set.uses,
            Conditions::ProjectJoinConditionCompletion(set) => &set.historical.uses,
        };
        let ledger = (uses.ledgers.iter()).find(|ledger| Arc::ptr_eq(&ledger.owner, owner))?;
        let mut fields = IndexMap::new();
        for binding in &ledger.bindings {
            let target = binding.target.as_ref()?;
            let producer = (final_entries.get(&at(&target.target_occurrence))?).concrete()?;
            let row = crate::_project::project_final_outputs::_entry_schema(&producer);
            for (name, field) in &row.fields {
                fields.insert(format!("{}.{name}", binding.name), Arc::clone(field));
                fields.insert(name.clone(), Arc::clone(field));
            }
        }
        Some(Arc::new(crate::_project::model::ProjectRowSchema {
            fields,
            is_unknown: false,
        }))
    };
    // An Unnest whose producer's row only completion builds checks its field against that
    // completed row; a producer that does not complete has its own error (D-S05-5).
    let unnest_field_diagnostics = |ast: &Ast,
                                    facts: &[Arc<
        crate::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts,
    >]|
     -> Vec<Arc<Diagnostic>> {
        let mut found = Vec::new();
        for item in facts {
            let Some(fact) = item
                .unnest_occurrence
                .as_ref()
                .filter(|fact| fact.awaits_producer_row)
            else {
                continue;
            };
            let target = fact
                .source_target
                .as_ref()
                .expect("AssertionError: an awaited Unnest has its producer");
            let producer = final_entries[&at(&target.target_occurrence)];
            let Some(producer) = producer.concrete() else {
                continue;
            };
            found.extend(
                crate::_project::module_semantic_fact_preservation::unnest_field_diagnostic(
                    ast,
                    fact.query_let,
                    &crate::_project::project_final_outputs::_entry_schema(&producer),
                ),
            );
        }
        found
    };

    for entry in &effective_outputs.entries {
        let completed = match entry {
            E::ProjectExistingEffectiveOutput(existing) => {
                let own = _ordinary_row_diagnostics(&existing.fragment.semantic_facts(), &[]);
                let orders = ambiguous_orders.get(&(Arc::as_ptr(existing) as usize));
                let stops = joined_stops.get(&at(&existing.owner));
                for diagnostic in own
                    .iter()
                    .chain(orders.into_iter().flatten())
                    .chain(stops.into_iter().flatten())
                {
                    if retained_ids.insert(id(diagnostic)) {
                        retained.push(Arc::clone(diagnostic));
                    }
                }
                continue;
            }
            E::ProjectCompletedSetOutput(_) | E::ProjectCompletedValuesOutput(_) => continue,
            E::ProjectCompletedEffectiveOutput(_) => true,
            E::ProjectEffectiveOutputTerminal(_)
            | E::ProjectEffectiveOutputCompletionTerminal(_) => false,
        };
        let owner = entry.owner();
        // A JOIN reader or a reader of a set completes its row without its facts, so the
        // diagnostics of its scalar reads are retained here, as are a JOIN body's Collect reads
        // under SELECT DISTINCT, in source order with the body's own diagnostics. A body
        // without JOIN inputs reports each nested field read with the carrier that types it, in
        // its module facts or its replay.
        let owner_facts = facts_of(&owner);
        let distinct: Vec<Arc<Diagnostic>> = owner_facts
            .iter()
            .flat_map(|facts| facts.nested_references.distinct.iter().cloned())
            .collect();
        let read_types = match &owner_facts[..] {
            [facts] => Some(facts.scalar_read_types(ast)),
            _ => None,
        };
        let own = if completed {
            Vec::new()
        } else {
            _entry_and_mixed_aggregate_diagnostics(
                ast,
                entry,
                read_types.as_ref(),
                &effective_outputs.base,
            )?
        };
        let mut candidates =
            crate::_project::module_semantic_fact_preservation::merge_in_source_order(
                &own, &distinct,
            );
        candidates.extend(unnest_field_diagnostics(ast, &owner_facts));
        candidates.extend(owner_facts.iter().flat_map(_read_diagnostics));
        let mut errors: Vec<Arc<Diagnostic>> = candidates
            .into_iter()
            .filter(|diagnostic| {
                !retired_ids.contains(&id(diagnostic))
                    && !unavailable_ids.contains(&id(diagnostic))
                    && !admissions.contains(diagnostic)
                    && !unnest_join_noise(diagnostic)
            })
            .collect();
        // A JOIN without `on` names what it needs; a JOIN with `on` or a CROSS JOIN retains
        // its own condition diagnostics.
        if !completed {
            if let [facts] = owner_facts.as_slice() {
                independent_order_keys(ast, facts, &mut errors);
            }
            for (clause, cause) in _join_causes(ast, entry, conditions, nested) {
                errors.push(_join_cause_diagnostic(ast, entry, clause, &cause));
            }
        }
        let unresolved = matches!(entry, E::ProjectEffectiveOutputTerminal(terminal)
            if terminal.fragment.semantic_facts().base_row_fact.state.reason
                == RowReason::UnresolvedRelationBlocked);
        let named_input_error = owner_conditions.iter().any(|condition| {
            Arc::ptr_eq(&condition.ledger.owner, &owner)
                && matches!(
                    crate::_project::project_relationship_uses::project_join_mode(
                        ast,
                        condition.r#use.clause
                    )
                    .as_str(),
                    "M3" | "M5"
                )
                && condition.diagnostics.iter().any(|diagnostic| {
                    diagnostic.severity == Severity::Error
                        && !retired_ids.contains(&id(diagnostic))
                        && !unavailable_ids.contains(&id(diagnostic))
                })
        });
        if errors.is_empty()
            && !completed
            && !named_input_error
            && !(unresolved && resolution_reported)
            && !follows(ast, entry)
            && !refused_collect_owners.contains(&at(&owner))
            // An Unnest whose field is untyped has its producer's error.
            && owner.unnest.is_none()
            && !unnest_owners.contains(&at(&owner))
        {
            let input = match &owner_facts[..] {
                [facts] => facts
                    .input_state
                    .as_ref()
                    .and_then(|state| state.schema.clone()),
                _ => None,
            }
            .or_else(|| joined_row(&owner));
            let (fallback, bare) =
                _fallback_diagnostic(ast, entry, read_types.as_ref(), input.as_deref())?;
            // A fallback without a cause adds nothing beside an error that an earlier stage
            // already reports inside the relation.
            let span = ast
                .node(crate::_project::module_catalog::occ_def_raw(
                    &owner.definition,
                ))
                .span()
                .expect("a definition has a span")
                .clone();
            if !bare
                || !reported_values.iter().any(|diagnostic| {
                    pietto_semantic::semantic::analyzer::_within(
                        ast,
                        &diagnostic.location,
                        span.clone(),
                    )
                })
            {
                errors = vec![fallback];
            }
        }
        for diagnostic in errors {
            if retained_ids.insert(id(&diagnostic)) {
                retained.push(diagnostic);
            }
        }
    }
    // The JOIN condition diagnostics follow the relations' own.
    let later: Vec<_> = condition_diagnostics
        .iter()
        .filter(|diagnostic| {
            !unavailable_ids.contains(&id(diagnostic))
                && !retained_ids.contains(&id(diagnostic))
                && !unnest_join_noise(diagnostic)
        })
        .cloned()
        .collect();
    retained.extend(later);
    // A call of a relationship that a failed import alone stops follows that reported error.
    let predicates = condition_predicates.unwrap_or_else(|| {
        Arc::new(
            crate::_project::project_relationship_predicates::ProjectRelationshipPredicateCatalog::new(
                ast,
                Arc::clone(semantic_result),
            ),
        )
    });
    let terminal_entries: Vec<E> = terminals.values().cloned().collect();
    let selected_keys = _selected_unknown_group_keys(ast, &terminal_entries, &retained);
    let kept: Vec<Arc<Diagnostic>> = retained
        .into_iter()
        .filter(|diagnostic| {
            !(diagnostic.code == "PIE-S2604" && predicates.follows_failed_import(diagnostic))
                && !selected_keys.contains(&id(diagnostic))
        })
        .collect();
    Ok(_one_report_per_nested_read(&kept))
}

/// py: `_project/project_completed_semantics.py:2242`. The PIE-S2102 errors (by `id`) at a
/// select item that names a GROUP BY key whose own PIE-S2102 is reported.
pub fn _selected_unknown_group_keys(
    ast: &Ast,
    entries: &[crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry],
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> std::collections::HashSet<usize> {
    use pietto_ast::ast_nodes::{Expr, NameOrDotted};
    use pietto_semantic::semantic::analyzer::_within;
    let unknown: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "PIE-S2102")
        .collect();
    let mut found = std::collections::HashSet::new();
    for entry in entries {
        let owner = entry.owner();
        let (group_by, select_items) = match &owner.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
                (ast.get(*id).group_by_clause, &ast.get(*id).select_items)
            }
            DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
                (ast.get(*id).group_by_clause, &ast.get(*id).select_items)
            }
            _ => continue,
        };
        let Some(group_by) = group_by else {
            continue;
        };
        let mut keys: IndexMap<&str, pietto_ast::ast_nodes::Span> = IndexMap::new();
        for item in &ast.get(group_by).items {
            if let NameOrDotted::NameExpr(key) = ast.get(*item).key {
                keys.insert(&ast.get(key).name, ast.get(key).span.clone());
            }
        }
        for item in select_items {
            let Expr::NameExpr(name) = ast.get(*item).expression else {
                continue;
            };
            let name = ast.get(name);
            let Some(key_span) = keys.get(name.name.as_str()) else {
                continue;
            };
            let message = format!("Unknown field: {}", name.name);
            // The key's own may name its remedy (a computed `let` value).
            let hinted = format!("{message};");
            if unknown.iter().any(|diagnostic| {
                (diagnostic.message == message || diagnostic.message.starts_with(&hinted))
                    && _within(ast, &diagnostic.location, key_span.clone())
            }) {
                found.extend(
                    unknown
                        .iter()
                        .filter(|diagnostic| {
                            (diagnostic.message == message
                                || pietto_semantic::semantic::expressions::without_near_name_hint(
                                    diagnostic,
                                )
                                .is_some_and(|bare| bare.as_str() == Some(message.as_str())))
                                && _within(ast, &diagnostic.location, name.span.clone())
                        })
                        .map(|diagnostic| Arc::as_ptr(diagnostic) as usize),
                );
            }
        }
    }
    found
}

/// py: `_project/project_completed_semantics.py:2288`. The temporary LEGACY_FLAT admission
/// diagnostics a relation's semantic facts hold until its JOIN or set operation completes.
pub fn _legacy_admission_diagnostics(
    ast: &Ast,
    definition: &DefinitionOrValuesRelationDefEtcab6652,
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use pietto_semantic::_flat_relational_admission::syntax_diagnostics;
    match definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(
            definition @ (Definition::TableDef(_) | Definition::QueryDef(_)),
        ) => syntax_diagnostics(ast, *definition, true, false),
        DefinitionOrValuesRelationDefEtcab6652::Definition(
            definition @ Definition::SetRelationDef(_),
        ) => syntax_diagnostics(ast, *definition, false, false),
        _ => Vec::new(),
    }
}

/// py: `_project/project_completed_semantics.py:2301`. For each binding that a JOIN
/// condition reads and that has no input to read, its relation, or whether an error in
/// `reported` reports its name that does not resolve.
pub fn _blocked_inputs(
    condition: &std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinCondition>,
    reported: &std::collections::HashSet<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
) -> Vec<crate::py::ProjectDeclarationOccurrenceOrBool> {
    use crate::py::ProjectDeclarationOccurrenceOrBool as Blocked;
    condition
        .environment
        .blocked_bindings
        .iter()
        .map(|binding| match &binding.target {
            Some(target) => {
                Blocked::ProjectDeclarationOccurrence(Arc::clone(&target.target_occurrence))
            }
            None => Blocked::Bool(binding.relation_issues.iter().any(|issue| {
                issue
                    .diagnostic
                    .iter()
                    .chain(&issue.suppressing_diagnostics)
                    .any(|diagnostic| reported.contains(diagnostic))
            })),
        })
        .collect()
}

/// py: `_project/project_completed_semantics.py:2323`
pub fn _site_key(
    ast: &pietto_ast::ast_nodes::Ast,
    span: pietto_ast::ast_nodes::Span,
) -> (Option<pyvalue::PyStr>, i64, i64, Option<i64>, Option<i64>) {
    let _ = ast;
    (
        span.path.as_deref().cloned(),
        span.line.into(),
        span.column.into(),
        Some(span.end_line.into()),
        Some(span.end_column.into()),
    )
}

/// py: `_project/project_completed_semantics.py:2327`
pub fn _location_key(
    location: &std::sync::Arc<pietto_diag::errors::SourceLocation>,
) -> (Option<pyvalue::PyStr>, i64, i64, Option<i64>, Option<i64>) {
    (
        location.path.clone(),
        location.line,
        location.column,
        location.end_line,
        location.end_column,
    )
}

/// py: `_project/project_completed_semantics.py:2339`. Each read of a nested field reports
/// PIE-S2805 once, however many of the carriers that analyze its expression report it.
pub fn _one_report_per_nested_read(
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    let mut seen = std::collections::HashSet::new();
    diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic.code != "PIE-S2805" || seen.insert(_location_key(&diagnostic.location))
        })
        .cloned()
        .collect()
}

/// py: `_project/project_completed_semantics.py:2364`
pub fn _build_phase62_verification(
    ast: &Ast,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
) -> Result<
    std::sync::Arc<crate::_project::project_phase62_verification::ProjectPhase62VerificationResult>,
    pyvalue::PyError,
> {
    let (Some(semantic_facts), Some(attribution)) = (
        &semantic_result.module_semantic_facts,
        &semantic_result.module_attribution_facts,
    ) else {
        return Err(crate::_project::model::value_error(
            "Completed Project semantics require exact explicit-module sidecars.",
        ));
    };
    let row_keys = crate::_project::project_row_keys::build_project_row_keys(ast, semantic_result)?;
    let value_fds = crate::_project::project_value_fds::build_project_value_fds(&row_keys)?;
    let plan = crate::_project::project_ir_composition::build_project_ir_project_plan(
        ast,
        semantic_facts,
        attribution,
        &crate::_project::project_ir_construction::ProjectIRAllocationState::new(
            crate::_project::project_ir::ProjectIRSnapshotScope::new(),
            0,
            0,
            0,
            0,
        ),
    );
    let evaluation =
        crate::_project::project_ir_evaluation_context::build_project_ir_evaluation_context_stage(
            &plan,
        );
    let origins =
        crate::_project::project_grain::build_project_grain_origins(&value_fds, &evaluation);
    let base_verification =
        crate::_project::project_ir_verification::verify_project_ir_stage(ast, &evaluation);
    let base_relational =
        crate::_project::project_ir_relational_properties::build_project_ir_relational_property_stage(
            ast,
            &origins,
            &base_verification,
        );
    let uses = crate::_project::project_relationship_uses::build_project_relationship_uses(
        ast,
        semantic_result,
        &base_relational,
    );
    let join_regions = crate::_project::project_ir_joins::build_project_ir_join_region(
        &plan,
        &base_relational,
        &uses,
        &plan.ending_allocation,
    );
    let analysis = crate::_project::project_multifact::build_project_multifact_analysis(
        &evaluation,
        &base_relational,
        &join_regions,
    )?;
    Ok(crate::_project::project_phase62_verification::verify_project_phase62(ast, &analysis))
}

/// [`build_project_completed_semantic_result`] as Python runs it with its own frame at `depth`
/// (frames from the console script's): Python's RecursionError when one of its walks needs a
/// frame past the recursion limit, counted up front from the expressions
/// ([`crate::_project::semantic_frames`]) or along its row typings (`run_python_frames`; the
/// walk itself still runs to the end, a panic after it is that RecursionError too, and the
/// caller answers as Python's handler does).
///
/// # Errors
/// An exhausted frame budget or an invalid internal evidence chain.
pub fn build_project_completed_semantic_result_at(
    ast: &mut Ast,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
    depth: usize,
) -> Result<ProjectCompletedSemanticResult, pyvalue::PyError> {
    use crate::_project::semantic_frames::{Pass, RECURSION_LIMIT, deepest_frame};
    use pietto_semantic::semantic::expressions::run_python_frames;
    // A forge test's completion that raises (Python's `monkeypatch.setattr(..., raising)`).
    #[cfg(feature = "forge-hooks")]
    crate::_project::forge_hooks::called(
        "project_completed_semantics.build_project_completed_semantic_result",
    );
    if _non_concrete_reason(semantic_result).is_none() {
        let scripts: Vec<_> = semantic_result
            .modules
            .iter()
            .filter_map(|module| module.parsed_input.as_ref())
            .map(|parsed| parsed.script)
            .collect();
        let frames = deepest_frame(ast, &scripts, false, Pass::Completion);
        if i64::try_from(depth)
            .ok()
            .and_then(|d| d.checked_add(frames))
            .is_none_or(|n| n > RECURSION_LIMIT)
        {
            return Err(crate::_project::model::_recursion_error());
        }
    }
    run_python_frames(depth, || {
        build_project_completed_semantic_result(ast, semantic_result)
    })
    .ok_or_else(crate::_project::model::_recursion_error)?
}

/// py: `_project/project_completed_semantics.py:2403`. Complete explicit-module Project
/// semantics through existing private stages.
pub fn build_project_completed_semantic_result(
    ast: &mut Ast,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
) -> Result<
    crate::_project::project_completed_semantics::ProjectCompletedSemanticResult,
    pyvalue::PyError,
> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit(
        "project_completed_semantics.build_project_completed_semantic_result",
    );
    if let Some(reason) = _non_concrete_reason(semantic_result) {
        return Ok(
            ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(
                ProjectNonConcreteCompletedSemanticResult::new(
                    ast,
                    Arc::clone(semantic_result),
                    reason,
                ),
            ),
        );
    }
    let parsed: Vec<_> = semantic_result
        .modules
        .iter()
        .filter_map(|module| module.parsed_input.as_ref())
        .collect();
    let shadows = pietto_semantic::_builtin_shadows::builtin_shadows(
        ast,
        &parsed
            .iter()
            .flat_map(|module| module.scalar_callables.iter().copied())
            .collect::<Vec<_>>(),
        parsed
            .iter()
            .flat_map(|module| module.imported_nodes.iter().cloned())
            .collect::<Vec<_>>(),
        &parsed.iter().map(|item| item.script).collect::<Vec<_>>(),
    );
    let _open = shadows.enter();
    let roots = _ProjectCompletedSemanticRoots::new(ast, &shadows, Arc::clone(semantic_result))?;
    Ok(
        ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(
            ProjectConcreteCompletedSemanticResult::new(ast, roots, Vec::new()),
        ),
    )
}

/// py: `_project/project_completed_semantics.py:2434`. Check explicit private requests
/// against the same parsed/completed roots.
pub fn with_project_single_match_requests(
    ast: &Ast,
    completed: &std::sync::Arc<
        crate::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
    >,
    requests: &[std::sync::Arc<crate::_project::project_single_match::ProjectSingleMatchRequest>],
) -> std::sync::Arc<
    crate::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
> {
    ProjectConcreteCompletedSemanticResult::new(
        ast,
        Arc::clone(&completed.roots),
        requests.to_vec(),
    )
}

/// `root.records`: the compiled records by address (each record is an identity).
pub type _CompiledRecords = IndexMap<Arc<Address>, Arc<Record>>;

/// A compiled-route result: Python's `CompiledError`, and the `KeyError`/`TypeError`/
/// `ValueError` a malformed record graph raises, which the compiled route's callers catch.
pub type _Compiled<T> = Result<T, SchemaError>;

/// `records[address]`.
fn _compiled_at<'a>(
    records: &'a _CompiledRecords,
    address: &Address,
) -> _Compiled<&'a Arc<Record>> {
    records.get(address).ok_or(SchemaError::Python("KeyError"))
}

/// A record field read as an address.
fn _compiled_address(value: &Value) -> _Compiled<&Address> {
    value.address().ok_or(SchemaError::Python("TypeError"))
}

/// A record field read as a tuple.
fn _compiled_tuple(value: &Value) -> _Compiled<&[Value]> {
    value.tuple().ok_or(SchemaError::Python("TypeError"))
}

/// `CompiledError(category)` on the compiled route.
fn _compiled_fail<T>(category: &str) -> _Compiled<T> {
    Err(SchemaError::Compiled(
        pietto_project_base::_project::project_compiled_schema::CompiledError::new(category),
    ))
}

/// `records.get(value)`: None unless `value` is the address of a record.
fn _compiled_get<'a>(records: &'a _CompiledRecords, value: &Value) -> Option<&'a Arc<Record>> {
    value.address().and_then(|address| records.get(address))
}

/// `value == text` for a record value.
fn _is_str(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(item) if item == text)
}

/// Python truthiness of a record value.
fn _truthy(value: &Value) -> bool {
    match value {
        Value::None => false,
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Str(text) => !text.is_empty(),
        Value::Path(text) => !text.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}

/// The records of each kind, in record order (Python's `by_kind`).
fn _by_kind(records: &_CompiledRecords) -> IndexMap<&str, Vec<&Arc<Record>>> {
    let mut by_kind: IndexMap<&str, Vec<&Arc<Record>>> = IndexMap::new();
    for record in records.values() {
        by_kind
            .entry(record.address.kind.as_str())
            .or_default()
            .push(record);
    }
    by_kind
}

/// `records` as project-base's `Records`, whose readers (`captured_logical`, ...) take that map.
pub fn _plain_records(
    records: &_CompiledRecords,
) -> pietto_project_base::_project::project_compiled_schema::Records {
    records
        .iter()
        .map(|(address, record)| ((**address).clone(), (**record).clone()))
        .collect()
}

/// The `{f.address: f.value for f in facts}` the compiled key readers read, as the two facts
/// they read of each value (`CompiledLiteral`): whether it is 0 and whether it is below 2**53
/// in magnitude.
pub fn compiled_literals(
    facts: &[std::sync::Arc<CompiledScalarFact>],
) -> pietto_project_base::_project::project_compiled_schema::CompiledLiterals<'_> {
    use crate::ports::PyValue;
    use pietto_project_base::_project::project_compiled_schema::CompiledLiteral;
    facts
        .iter()
        .map(|fact| {
            // shortcut: a Decimal value counts as no small number; Int and Float literals
            // bind Int and Float values.
            let literal = match &fact.value {
                PyValue::Int(value) => CompiledLiteral {
                    zero: value.decimal_unlimited() == "0",
                    small: crate::_project::aggregate_grouped_clause_facts::below_2_53(value),
                },
                PyValue::Float(value) => CompiledLiteral {
                    zero: false,
                    small: value.abs() < 9_007_199_254_740_992.0,
                },
                _ => CompiledLiteral::default(),
            };
            (&*fact.address, literal)
        })
        .collect()
}

/// Python `==` of two loaded JSON values: dicts in any key order, bool, int and float as numbers.
fn _json_eq(left: &pyvalue::json::Value, right: &pyvalue::json::Value) -> bool {
    use pyvalue::json::Value as V;
    // shortcut: an int beyond 2**53 never equals a bool or float here; contract dicts hold
    // small ints only.
    let number = |value: &V| match value {
        V::Bool(flag) => Some(f64::from(u8::from(*flag))),
        V::Float(number) => Some(*number),
        V::Int(number) => number
            .decimal_unlimited()
            .parse::<i64>()
            .ok()
            .filter(|number| number.unsigned_abs() <= 1 << 53)
            .map(|number| number as f64),
        _ => None,
    };
    match (left, right) {
        (V::Object(a), V::Object(b)) => {
            a.len() == b.len()
                && a.iter().all(|(key, value)| {
                    b.iter()
                        .any(|(other, item)| key == other && _json_eq(value, item))
                })
        }
        (V::Array(a), V::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| _json_eq(x, y))
        }
        (V::Int(a), V::Int(b)) => a == b,
        _ => match (number(left), number(right)) {
            (Some(a), Some(b)) => a == b,
            _ => left == right,
        },
    }
}

/// py: `_project/project_completed_semantics.py:2450`
#[derive(Debug)]
pub struct CompiledScalarFact {
    pub root: std::sync::Arc<crate::_project::model::CompiledProjectInput>,
    pub address: std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub value: crate::ports::PyValue,
    pub operator: Option<(String, String)>,
    pub operands:
        Vec<std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>>,
    pub realization: Option<std::sync::Arc<crate::ports::Realization>>,
    pub origin: String,
    pub parameters: Option<(i64, i64)>,
    pub introduction:
        Option<std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>>,
    pub nulling:
        Vec<std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>>,
    pub nested: Option<std::sync::Arc<crate::_project::model::ProjectResolvedType>>,
}
/// The operands of the test `(role, token)` that are `Text` literals beside a `Date` or a
/// `Timestamp`, each with the type it compares as; None for every other operand.
pub fn civil_literals(
    role: &str,
    token: &str,
    operands: &[&Arc<CompiledScalarFact>],
) -> Vec<Option<&'static str>> {
    if !(matches!(role, "comparison" | "between" | "membership")
        || role == "scalar_call" && token == "same_value")
    {
        return vec![None; operands.len()];
    }
    let operands: Vec<_> = (operands.iter())
        .map(|fact| {
            let text = match &fact.value {
                crate::ports::PyValue::Str(text) if fact.address.kind == "literal" => text.as_str(),
                _ => None,
            };
            (fact.value_type.resolved_type.name.as_str(), text)
        })
        .collect();
    pietto_semantic::semantic::constants::civil_literals(&operands)
}
/// The types that a NULL of the test or call `(role, token)` may take from its other operands: a
/// builtin name for a `Text` literal that `civil_literals` reads as one, else the operand's own.
fn null_siblings(
    role: &str,
    token: &str,
    siblings: &[&Arc<CompiledScalarFact>],
) -> Vec<Result<String, Arc<pietto_semantic::semantic::model::ValueType>>> {
    (siblings.iter().zip(civil_literals(role, token, siblings)))
        .map(|(fact, civil)| civil.map_or(Err(Arc::clone(&fact.value_type)), |tag| Ok(tag.into())))
        .collect()
}
impl PartialEq for CompiledScalarFact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledScalarFact {}
impl std::hash::Hash for CompiledScalarFact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledScalarFact {
    /// py: line 2469
    pub fn require_realization(&self) -> _Compiled<Arc<crate::ports::Realization>> {
        match &self.realization {
            Some(realization) => Ok(Arc::clone(realization)),
            None => _compiled_fail("COMPILED_LOGICAL_ONLY_FACT"),
        }
    }
}

/// py: `_project/project_completed_semantics.py:2479`
#[derive(Debug)]
pub struct CompiledCompletedSemanticResult {
    pub root: std::sync::Arc<crate::_project::model::CompiledProjectInput>,
    pub values: Vec<crate::ports::PyValue>,
    pub declarations:
        Vec<std::sync::Arc<crate::_project::module_attribution::CompiledDeclarationOccurrence>>,
    pub facts:
        Vec<std::sync::Arc<crate::_project::project_completed_semantics::CompiledScalarFact>>,
    /// `(row address, _SQL_ROW_RETENTION_EFFECTS)` per filtered row.
    pub retention: Vec<(
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        Vec<
            std::sync::Arc<
                crate::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect,
            >,
        >,
    )>,
    pub single_match_requests:
        Vec<std::sync::Arc<crate::_project::project_single_match::CompiledSingleMatchRequest>>,
    pub parameters: Option<Vec<crate::ports::PyValue>>,
}
impl PartialEq for CompiledCompletedSemanticResult {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledCompletedSemanticResult {}
impl std::hash::Hash for CompiledCompletedSemanticResult {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_completed_semantics.py:2492`. A captured field read widened to
/// nullable or unknown by the capture rule. `plain` is `records` as `_plain_records` gives them.
pub fn _captured(
    plain: &pietto_project_base::_project::project_compiled_schema::Records,
    read: &Address,
    typed: Arc<pietto_semantic::semantic::model::ValueType>,
    realized: Option<Arc<crate::ports::Realization>>,
) -> _Compiled<(
    Arc<pietto_semantic::semantic::model::ValueType>,
    Option<Arc<crate::ports::Realization>>,
)> {
    use crate::py::BoolOrStr;
    use pietto_semantic::semantic::model::{EffectiveNullability, ValueType, ValueTypeKind};
    let (_, nullability) =
        pietto_project_base::_project::project_compiled_schema::captured_logical(
            plain,
            &Value::Address(read.clone()),
        )?;
    let (nullability, nullable) = if _is_str(&nullability, "nullable") {
        (EffectiveNullability::Nullable, BoolOrStr::Bool(true))
    } else if _is_str(&nullability, "unknown") {
        (
            EffectiveNullability::Unknown,
            BoolOrStr::Str("unknown".to_owned()),
        )
    } else {
        return Ok((typed, realized));
    };
    Ok((
        Arc::new(ValueType {
            resolved_type: Arc::clone(&typed.resolved_type),
            nullability,
            kind: ValueTypeKind::Known,
        }),
        realized.map(|realized| {
            Arc::new(crate::ports::Realization {
                nullable,
                ..(*realized).clone()
            })
        }),
    ))
}

/// py: `_project/project_completed_semantics.py:2505`. The ports of the terminal result unit one
/// Collect operation reads, in order: its one expression block use names that unit (Phase71
/// S09).
pub fn compiled_collected_ports(
    records: &_CompiledRecords,
    operation: &Value,
) -> _Compiled<Vec<Address>> {
    let mut uses = Vec::new();
    for record in records.values() {
        if record.address.kind == "expression_block_use" && record.get("operation")? == operation {
            uses.push(record);
        }
    }
    let [r#use] = uses[..] else {
        return Err(SchemaError::Compiled(
            pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                "COMPILED_BLOCK_READ",
            ),
        ));
    };
    let producer = r#use.get("producer")?;
    let mut ports = Vec::new();
    for record in records.values() {
        if record.address.kind == "port" && record.get("owner")? == producer {
            ports.push(record.address.clone());
        }
    }
    Ok(ports)
}

/// py: `_project/project_completed_semantics.py:2524`. The value type of a nested fact: no
/// builtin, never NULL (D71.04).
pub fn compiled_nested_value() -> Arc<pietto_semantic::semantic::model::ValueType> {
    use pietto_semantic::semantic::model::{
        EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
    };
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: crate::_project::model::NESTED_RELATION_TYPE_NAME.to_owned(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::NonNull,
        kind: ValueTypeKind::Known,
    })
}

/// py: `_project/project_completed_semantics.py:2540`. A Collect's S04 descriptor from compiled
/// records alone: its let's occurrence and the scalar facts of that let's terminal ports
/// (I-S04-C1).
pub fn _compiled_nested_type(
    records: &_CompiledRecords,
    operation: &Value,
    children: &[Arc<CompiledScalarFact>],
) -> _Compiled<Arc<crate::_project::model::ProjectResolvedType>> {
    use crate::_project::model::{
        ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity,
        ProjectModuleRowFieldKind, ProjectNestedRelationElementField, ProjectNestedRelationType,
        ProjectNominalDeclarationIdentity, ProjectResolvedType, ProjectResolvedTypeKind,
        ProjectRowField, ProjectRowFieldNullability, ProjectRowResultRole, ProjectSymbolKind,
        ProjectSymbolNamespace, nested_relation_type,
    };
    let mut uses = Vec::new();
    for record in records.values() {
        if record.address.kind == "expression_block_use" && record.get("operation")? == operation {
            uses.push(record);
        }
    }
    let [r#use] = uses[..] else {
        return Err(SchemaError::Python("ValueError"));
    };
    let producer = _compiled_at(records, _compiled_address(r#use.get("producer")?)?)?;
    let owner = _compiled_at(records, _compiled_address(producer.get("owner")?)?)?;
    let [
        module,
        module_position,
        position,
        namespace,
        kind,
        label,
        r#let,
    ] = &owner.values[..]
    else {
        return Err(SchemaError::Python("ValueError"));
    };
    if children.is_empty() || children.iter().any(|child| child.nested.is_some()) {
        return _compiled_fail("COMPILED_COLLECT_ELEMENT");
    }
    // The `try` body: its TypeError and ValueError are COMPILED_COLLECT_ELEMENT.
    let element = || {
        SchemaError::Compiled(
            pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                "COMPILED_COLLECT_ELEMENT",
            ),
        )
    };
    let text = |value: &Value| match value {
        Value::Str(text) => Ok(text.clone()),
        _ => Err(element()),
    };
    let int = |value: &Value| match value {
        Value::Int(number) => Ok(*number),
        _ => Err(element()),
    };
    let path = |value: &Value| match value {
        Value::Str(text) => Ok(pyvalue::PyStr::from(text)),
        Value::Path(path) => Ok(path.clone()),
        _ => Err(element()),
    };
    let namespace = ProjectSymbolNamespace::ALL
        .iter()
        .find(|item| _is_str(namespace, item.value()))
        .ok_or_else(element)?;
    let kind = ProjectSymbolKind::ALL
        .iter()
        .find(|item| _is_str(kind, item.value()))
        .ok_or_else(element)?;
    let identity =
        ProjectNominalDeclarationIdentity::new(&path(module)?, *namespace, *kind, &text(label)?)
            .map_err(|_| element())?;
    let relation = ProjectDeclarationOccurrenceIdentity {
        identity: Arc::new(identity),
        module_position: int(module_position)?,
        declaration_position: int(position)?,
        let_position: match r#let {
            Value::None => None,
            other => Some(int(other)?),
        },
        table_function: false,
        unnest_position: None,
    };
    relation.__post_init__().map_err(|_| element())?;
    let relation = Arc::new(relation);
    let mut fields = Vec::new();
    for (ordinal, child) in children.iter().enumerate() {
        let name = match _compiled_at(records, &child.address)?.get("label") {
            Ok(value) => text(value)?,
            Err(SchemaError::Python("ValueError" | "TypeError")) => return Err(element()),
            Err(error) => return Err(error),
        };
        let resolved = ProjectResolvedType {
            name: child.value_type.resolved_type.name.clone(),
            kind: ProjectResolvedTypeKind::Builtin,
            symbol: None,
            nested: None,
        };
        resolved.__post_init__().map_err(|_| element())?;
        let nullability = *ProjectRowFieldNullability::ALL
            .iter()
            .find(|item| item.value() == child.value_type.nullability.value())
            .ok_or_else(element)?;
        let evidence = Arc::new(ProjectRowField {
            name: name.clone(),
            resolved_type: Arc::new(resolved),
            nullability,
            field_def: None,
            provenance: None,
            result_role: ProjectRowResultRole::OrdinaryRowValue,
        });
        let identity = ProjectModuleRowFieldIdentity {
            owner: Arc::clone(&relation),
            kind: ProjectModuleRowFieldKind::RelationOutput,
            field_position: ordinal as i64,
            name,
        };
        identity.__post_init__().map_err(|_| element())?;
        let field = ProjectNestedRelationElementField {
            position: ordinal as i64,
            identity: Arc::new(identity),
            field: evidence,
            effective_nullability: nullability,
        };
        field.__post_init__().map_err(|_| element())?;
        fields.push(Arc::new(field));
    }
    let nested = ProjectNestedRelationType {
        element_relation: relation,
        element_fields: fields,
        collection_depth: 1,
        unique_order: false,
    };
    nested.__post_init__().map_err(|_| element())?;
    Ok(nested_relation_type(&Arc::new(nested)))
}

/// py: `_project/project_completed_semantics.py:2615`. Header records in order; a binding gives
/// every one a valid value.
pub fn _compiled_parameter_values(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
    parameters: Option<&[crate::ports::PyValue]>,
    family: &str,
) -> _Compiled<(
    Vec<Arc<Record>>,
    Option<std::collections::HashMap<Address, crate::ports::PyValue>>,
)> {
    let declared: Vec<Arc<Record>> = records
        .values()
        .filter(|record| record.address.kind == "parameter")
        .cloned()
        .collect();
    let Some(parameters) = parameters else {
        return Ok((declared, None));
    };
    if parameters.len() != declared.len() {
        return _compiled_fail("COMPILED_BINDING_PARAMETERS");
    }
    for (record, value) in declared.iter().zip(parameters) {
        let valid = if matches!(value, crate::ports::PyValue::None) {
            _truthy(record.get("nullable")?)
        } else {
            match record.get("tag")? {
                Value::Str(tag) => {
                    port.parameter_valid(tag, value, family, _decimal_pair(record.get("decimal")?))
                }
                _ => false,
            }
        };
        if !valid {
            return _compiled_fail("COMPILED_BINDING_PARAMETERS");
        }
    }
    let bound = declared
        .iter()
        .zip(parameters)
        .map(|(record, value)| (record.address.clone(), value.clone()))
        .collect();
    Ok((declared, Some(bound)))
}

/// A record's `(precision, scale)` pair (`decimal`), or None.
fn _decimal_pair(value: &Value) -> Option<(i64, i64)> {
    match value.tuple() {
        Some([Value::Int(precision), Value::Int(scale)]) => Some((*precision, *scale)),
        _ => None,
    }
}

/// py: `_project/project_completed_semantics.py:2637`. Arithmetic with a NULL operand, which
/// takes the other operand's type, is NULL on every row: of the operator's result type,
/// nullable (D-12).
pub fn _null_arithmetic_type(
    token: &str,
    typed: &Arc<pietto_semantic::semantic::model::ValueType>,
    operand_kinds: &[&str],
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    use pietto_semantic::semantic::model::{EffectiveNullability, ValueType, ValueTypeKind};
    if matches!(token, "+" | "-" | "*" | "/" | "%")
        && typed.kind == ValueTypeKind::Known
        && operand_kinds.contains(&"null_literal")
    {
        return Arc::new(ValueType {
            resolved_type: Arc::clone(&typed.resolved_type),
            nullability: EffectiveNullability::Nullable,
            kind: ValueTypeKind::Known,
        });
    }
    Arc::clone(typed)
}

/// py: `_project/project_completed_semantics.py:2651`. The compiled row-read test of the
/// comparison law: only a literal, a header parameter or an operation over only those reads no
/// row.
pub fn _compiled_reads_row(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
    let record = _compiled_at(records, address)?;
    let kind = record.address.kind.as_str();
    if matches!(kind, "literal" | "null_literal" | "parameter_read") {
        return Ok(false);
    }
    let operands = if kind == "operation" {
        _compiled_tuple(record.get("operands")?)?
    } else {
        &[]
    };
    if operands.is_empty() {
        return Ok(true);
    }
    for child in operands {
        if _compiled_reads_row(records, _compiled_address(child)?)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// py: `_project/project_completed_semantics.py:2663`. The operand a static Float fold reads,
/// as emission and plain verification read it: a direct, possibly signed, literal, never a let
/// or port read, whose fact carries its literal's origin and value.
pub fn _compiled_float_literal(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
    let mut record = _compiled_at(records, address)?;
    while record.address.kind == "operation" && {
        let operator = record.get("operator")?;
        operator.is_pair("unary", "+") || operator.is_pair("unary", "-")
    } {
        let operands = _compiled_tuple(record.get("operands")?)?;
        let first = operands.first().ok_or(SchemaError::Python("IndexError"))?;
        record = _compiled_at(records, _compiled_address(first)?)?;
    }
    Ok(record.address.kind == "literal")
}

/// The MySQL operations that render a value more than once accept leaves;
/// a Float `round` also accepts what it can write five times. Literal
/// validity and type are checked before either replay reaches the scalar call.
fn compiled_repeatable_operands(
    records: &_CompiledRecords,
    token: &str,
    tag: &str,
    children: &[impl std::borrow::Borrow<Address>],
) -> _Compiled<bool> {
    if children
        .iter()
        .all(|child| matches!(child.borrow().kind.as_str(), "read" | "literal"))
    {
        return Ok(true);
    }
    match children {
        [child] if token == "round" && tag == "Float" => {
            compiled_repeatable(records, child.borrow(), 0)
        }
        _ => Ok(false),
    }
}

/// Whether MySQL's Float `round` may write this value again: it reads no
/// header parameter and no other relation, and `copies`, the Float quotients
/// and computed Float `round` calls above it, stays below two.
fn compiled_repeatable(
    records: &_CompiledRecords,
    address: &Address,
    copies: usize,
) -> _Compiled<bool> {
    if address.kind != "operation" {
        return Ok(matches!(
            address.kind.as_str(),
            "read" | "literal" | "null_literal"
        ));
    }
    let record = _compiled_at(records, address)?;
    let [Value::Str(role), Value::Str(token)] = _compiled_tuple(record.get("operator")?)? else {
        return _compiled_fail("COMPILED_OPERATOR");
    };
    if matches!(role.as_str(), "exists" | "scalar" | "relation_membership") {
        return Ok(false);
    }
    let operands = (_compiled_tuple(record.get("operands")?)?.iter())
        .map(_compiled_address)
        .collect::<_Compiled<Vec<_>>>()?;
    // A signed literal is an operation here and a literal to emission.
    let computed = match operands[..] {
        [operand] => operand.kind == "operation" && !_compiled_float_literal(records, operand)?,
        _ => false,
    };
    let copying = token == "/" || role == "scalar_call" && token == "round" && computed;
    let float = copying && _declared(record.get("logical")?)?.resolved_type.name == "Float";
    let copies = copies + usize::from(float);
    if copies == 2 {
        return Ok(false);
    }
    for operand in operands {
        if !compiled_repeatable(records, operand, copies)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_completed_semantics.py:2676`. R01 from the bundle's records
/// (emission: `rows.mysql_float_memberships`): the relation membership read `use` of a
/// `value_type` value is a Float read of a let with capture lines (a capture record names the
/// read) that is no SELECT item: its consumer is not a projection row whose values reach the
/// read's operation through operations other than ANY or a list operation. The caller checks
/// the MySQL family.
pub fn _compiled_float_membership(
    records: &_CompiledRecords,
    r#use: &Record,
    value_type: &pietto_semantic::semantic::model::ValueType,
) -> _Compiled<bool> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &_CompiledRecords,
            &Record,
            &pietto_semantic::semantic::model::ValueType,
        ) -> _Compiled<bool>,
    >("semantics._compiled_float_membership")
    {
        return replaced(records, r#use, value_type);
    }
    if value_type.resolved_type.name != "Float" {
        return Ok(false);
    }
    let mut captured = false;
    for record in records.values() {
        if record.address.kind == "capture_use"
            && *record.get("read")? == Value::Address(r#use.address.clone())
        {
            captured = true;
            break;
        }
    }
    if !captured {
        return Ok(false);
    }
    let consumer = _compiled_at(records, _compiled_address(r#use.get("consumer")?)?)?;
    if consumer.address.kind != "row"
        || !matches!(consumer.get("stage")?, Value::Str(stage) if stage == "projection")
    {
        return Ok(true);
    }
    // An emitted projection row's values reach its read; the stop at ANY or a list operation
    // and the final True refuse forged records, untested.
    let operation = r#use.get("operation")?;
    let mut pending: Vec<Value> = _compiled_tuple(consumer.get("values")?)?.to_vec();
    while let Some(item) = pending.pop() {
        if item == *operation {
            return Ok(false);
        }
        if let Some(address) = item.address()
            && address.kind == "operation"
        {
            let record = _compiled_at(records, address)?;
            let role = _compiled_tuple(record.get("operator")?)?
                .first()
                .ok_or(SchemaError::Python("IndexError"))?;
            if !matches!(role, Value::Str(role) if role == "exists" || role == "list") {
                pending.extend(_compiled_tuple(record.get("operands")?)?.iter().cloned());
            }
        }
    }
    Ok(true)
}

/// py: `_project/project_completed_semantics.py:2709`
pub const _FLOAT_CELL_KINDS: &[&str] = &[
    "entry",
    "target",
    "premise",
    "policy",
    "declaration",
    "source",
    "source_unique",
    "field",
    "port",
    "use",
    "read",
    "operation",
    "site",
    "literal",
    "row",
    "join",
    "join_value",
    "output",
    "requirement",
    "requirement_origin",
    "requirement_link",
];

/// py: `_project/project_completed_semantics.py:2736`. MC E4B: whether the source field a read
/// carries through JOIN values is declared nullable (its contract representation), or `None`.
pub fn _compiled_declared_null(
    records: &_CompiledRecords,
    address: &Address,
) -> _Compiled<Option<bool>> {
    let mut address = address.clone();
    for _ in 0..3 {
        let Some(read) = records
            .get(&address)
            .filter(|read| read.address.kind == "read")
        else {
            return Ok(None);
        };
        let port = _compiled_at(records, _compiled_address(read.get("port")?)?)?;
        let holder = _compiled_at(records, _compiled_address(port.get("owner")?)?)?;
        let source = _compiled_at(records, _compiled_address(port.get("source")?)?)?;
        match (holder.address.kind.as_str(), source.address.kind.as_str()) {
            ("source", _) => {
                // `json.loads(physical)["nullable"] is True`; KeyError, TypeError and
                // ValueError give `None`.
                let Value::Str(physical) = source.get("physical")? else {
                    return Ok(None);
                };
                let loaded = pyvalue::json_read::loads(
                    &pyvalue::PyStr::from(physical.as_str()),
                    &mut pyvalue::json_read::Hooks::default(),
                );
                return Ok(match loaded {
                    Ok(pyvalue::json::Value::Object(pairs)) => pairs
                        .iter()
                        .rev()
                        .find(|(key, _)| {
                            *key == pyvalue::json::Key::Str(pyvalue::PyStr::from("nullable"))
                        })
                        .map(|(_, value)| matches!(value, pyvalue::json::Value::Bool(true))),
                    _ => None,
                });
            }
            ("join", "join_value") => {
                address = _compiled_address(source.get("input")?)?.clone();
            }
            ("row", "read") => address = source.address.clone(),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

/// A read of `_compiled_float_cell` (its `field`): a read of a source port, or of a WHERE row's
/// or JOIN's port that carries one through its own read or JOIN value; also an ANTI `any` read of
/// a field of I: `(port, carried record)`.
fn _float_cell_field<'a>(
    records: &'a _CompiledRecords,
    item: &Value,
) -> _Compiled<Option<(&'a Arc<Record>, &'a Arc<Record>)>> {
    let mut item = item.clone();
    for _ in 0..3 {
        let Some(read) = _compiled_get(records, &item) else {
            return Ok(None);
        };
        if read.address.kind != "read" {
            return Ok(None);
        }
        let port = _compiled_at(records, _compiled_address(read.get("port")?)?)?;
        let owner = _compiled_at(records, _compiled_address(port.get("owner")?)?)?;
        let carried = _compiled_at(records, _compiled_address(port.get("source")?)?)?;
        let role = read.get("role")?;
        if _is_str(role, "any") {
            return Ok(Some((port, carried)));
        }
        if !_is_str(role, "value") {
            return Ok(None);
        }
        match (owner.address.kind.as_str(), carried.address.kind.as_str()) {
            ("source", _) => return Ok(Some((port, carried))),
            ("join", "join_value") => item = carried.get("input")?.clone(),
            ("row", "read") => item = Value::Address(carried.address.clone()),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

/// A carrier list compared as Python compares a `Counter` of it (any order).
fn _same_multiset(
    left: &[Option<crate::ports::Cell>],
    right: &[Option<crate::ports::Cell>],
) -> bool {
    let mut rest = right.to_vec();
    left.len() == right.len()
        && left
            .iter()
            .all(|item| match rest.iter().position(|other| other == item) {
                Some(at) => {
                    rest.swap_remove(at);
                    true
                }
                None => false,
            })
}

/// py: `_project/project_completed_semantics.py:2761`. The cell (`rows.MYSQL_FLOAT_ROW_CELLS`) of
/// the MySQL Float comparison or `same_value` call at `address`, re-derived from the bundle's own
/// records as emission derives it from its plan (Phase77 S06, ANTI R02, MC E4B P9); a JOIN `on`
/// `same_value` call of a null-safe JOIN cell has that cell (`_compiled_nullsafe_cell`). None
/// outside every cell.
pub fn _compiled_float_cell(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
    address: &Address,
) -> _Compiled<Option<crate::ports::Cell>> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &dyn crate::ports::CompletionPort,
            &_CompiledRecords,
            &Address,
        ) -> _Compiled<Option<crate::ports::Cell>>,
    >("semantics._compiled_float_cell")
    {
        return replaced(port, records, address);
    }
    use crate::ports::Cell;
    if let Some(nullsafe) = _compiled_nullsafe_cell(port, records, address)? {
        return Ok(Some(nullsafe));
    }
    let by_kind = _by_kind(records);
    let get = |kind: &str| by_kind.get(kind).map(Vec::as_slice).unwrap_or(&[]);
    let (sources, joins, rows, uses) = (
        get("source"),
        get("join"),
        get("row"),
        get("expression_block_use"),
    );
    let entries = get("entry");
    // MC E4B's P9: SELECT items that are E4B operations over the JOIN row.
    let computed = if !joins.is_empty() && entries.len() == 1 {
        port.mysql_compiled_float_join_statement(
            records,
            _compiled_at(records, &entries[0].address)?,
        )?
    } else {
        std::collections::BTreeSet::new()
    };
    let mut extra = 0;
    for cell in &computed {
        extra += 1;
        for item in _compiled_tuple(_compiled_at(records, cell)?.get("operands")?)? {
            extra += usize::from(item.kind()? == "operation");
        }
    }
    let operations = get("operation");
    if !by_kind.keys().all(|kind| {
        _FLOAT_CELL_KINDS.contains(kind)
            || !uses.is_empty() && matches!(*kind, "expression_block_use" | "any_value")
    }) || operations.len() > 5 + extra
        || entries.len() != 1
    {
        return Ok(None);
    }
    for record in get("literal") {
        let Some(site) = _compiled_get(records, record.get("site")?) else {
            return Ok(None);
        };
        let role = site.get("role")?;
        if !_is_str(role, "connector") && !(!computed.is_empty() && _is_str(role, "select")) {
            return Ok(None);
        }
    }
    let operation = |item: &Value| {
        _compiled_get(records, item).filter(|record| record.address.kind == "operation")
    };
    let table_names = |sources: &[&Arc<Record>]| -> _Compiled<usize> {
        let mut names = Vec::new();
        for source in sources {
            let name = (
                source.get("namespace")?.clone(),
                source.get("name")?.clone(),
            );
            if !names.contains(&name) {
                names.push(name);
            }
        }
        Ok(names.len())
    };
    let projection;
    let selected;
    let inner;
    let mut root;
    let mut kind;
    let mut place;
    if !joins.is_empty() {
        if joins.len() != 1 || sources.len() != 2 || rows.len() != 1 {
            return Ok(None);
        }
        let join = joins[0];
        projection = rows[0];
        let inputs = _compiled_tuple(join.get("inputs")?)?;
        let mut producers = Vec::new();
        for r#use in inputs {
            let producer = _compiled_at(records, _compiled_address(r#use)?)?.get("producer")?;
            if !producers.contains(&producer) {
                producers.push(producer);
            }
        }
        root = operation(join.get("predicate")?);
        let addresses: Vec<Value> = sources
            .iter()
            .map(|s| Value::Address(s.address.clone()))
            .collect();
        kind = match join.get("kind")? {
            Value::Str(kind) if kind == "inner" || kind == "left" => kind.clone(),
            _ => return Ok(None),
        };
        if _truthy(join.get("equalities")?)
            || inputs.len() != 2
            || producers.len() != addresses.len()
            || !producers
                .iter()
                .all(|producer| addresses.contains(producer))
            || table_names(sources)? != 2
            || !_is_str(projection.get("stage")?, "projection")
            || projection.get("input")?.address() != Some(&join.address)
            || root.is_none()
        {
            return Ok(None);
        }
        inner = Value::None;
        let mut values = _compiled_tuple(projection.get("values")?)?.to_vec();
        if !computed.is_empty() {
            let mut substituted = Vec::new();
            for item in values {
                if !item.address().is_some_and(|a| computed.contains(a)) {
                    substituted.push(item);
                    continue;
                }
                let mut reads = Vec::new();
                for operand in _compiled_tuple(
                    _compiled_at(records, _compiled_address(&item)?)?.get("operands")?,
                )? {
                    if operand.kind()? == "read" {
                        reads.push(_compiled_address(operand)?.clone());
                    }
                }
                let mut nulls = Vec::new();
                for read in &reads {
                    nulls.push(_compiled_declared_null(records, read)?);
                }
                let any = nulls.contains(&Some(true));
                if nulls.contains(&None) {
                    return Ok(None);
                }
                let Some(chosen) = reads
                    .iter()
                    .zip(&nulls)
                    .find(|(_, null)| **null == Some(any))
                else {
                    return Ok(None);
                };
                substituted.push(Value::Address(chosen.0.clone()));
            }
            values = substituted;
        }
        selected = values;
        place = String::new();
    } else {
        inner = uses
            .first()
            .map_or(Ok(Value::None), |r#use| r#use.get("producer").cloned())?;
        let outer: Vec<&Address> = sources
            .iter()
            .map(|source| &source.address)
            .filter(|address| inner.address() != Some(address))
            .collect();
        if sources.len() != 1 + usize::from(!uses.is_empty())
            || !(if uses.is_empty() {
                matches!(rows.len(), 1 | 2)
            } else {
                rows.len() == 2
            })
            || !uses.is_empty() && table_names(sources)? != 2
        {
            return Ok(None);
        }
        projection = *rows.last().ok_or(SchemaError::Python("IndexError"))?;
        let mut upstream = (*outer.first().ok_or(SchemaError::Python("IndexError"))?).clone();
        place = "select".to_owned();
        if rows.len() == 2 {
            let r#where = rows[0];
            if !_is_str(r#where.get("stage")?, "where")
                || r#where.get("input")?.address() != Some(&upstream)
            {
                return Ok(None);
            }
            root = operation(r#where.get("predicate")?);
            upstream = r#where.address.clone();
            place = "where".to_owned();
            selected = _compiled_tuple(projection.get("values")?)?.to_vec();
        } else {
            let values = _compiled_tuple(projection.get("values")?)?;
            let mut trees = Vec::new();
            let mut rest = Vec::new();
            for item in values {
                if item.kind()? == "operation" {
                    trees.push(item);
                } else {
                    rest.push(item.clone());
                }
            }
            root = match trees[..] {
                [tree] => operation(tree),
                _ => None,
            };
            selected = rest;
        }
        if !_is_str(projection.get("stage")?, "projection")
            || projection.get("input")?.address() != Some(&upstream)
        {
            return Ok(None);
        }
        kind = "same_row".to_owned();
        if !uses.is_empty() {
            let exists = match root {
                Some(root)
                    if root.get("operator")?.is_pair("not", "not")
                        && _compiled_tuple(root.get("operands")?)?.len() == 1 =>
                {
                    operation(&_compiled_tuple(root.get("operands")?)?[0])
                }
                _ => None,
            };
            let Some(exists) = exists else {
                return Ok(None);
            };
            if !exists.get("operator")?.is_pair("exists", "exists")
                || _compiled_tuple(exists.get("operands")?)?.len() != 1
            {
                return Ok(None);
            }
            root = operation(&_compiled_tuple(exists.get("operands")?)?[0]);
            kind = "anti".to_owned();
        }
    }
    let mut keys: &[Value] = &[];
    if !joins.is_empty() || !uses.is_empty() {
        let Some(tree) = root else {
            return Ok(None);
        };
        place = "none".to_owned();
        if tree.get("operator")?.is_pair("binary", "and") {
            let [left, right] = _compiled_tuple(tree.get("operands")?)? else {
                return Ok(None);
            };
            root = operation(left);
            let Some(key) = operation(right) else {
                return Ok(None);
            };
            if !key.get("operator")?.is_pair("comparison", "==") {
                return Ok(None);
            }
            keys = _compiled_tuple(key.get("operands")?)?;
            place = "text".to_owned();
        }
    }
    let shape = (kind, place);
    let Some(root) = root else {
        return Ok(None);
    };
    if !projection.get("predicate")?.is_none() {
        return Ok(None);
    }
    let negated = root.get("operator")?.is_pair("not", "not")
        && _compiled_tuple(root.get("operands")?)?.len() == 1;
    let node = if negated {
        operation(&_compiled_tuple(root.get("operands")?)?[0])
    } else {
        Some(root)
    };
    let Some(node) = node else {
        return Ok(None);
    };
    let operands = _compiled_tuple(node.get("operands")?)?;
    if node.address != *address || operands.len() != 2 {
        return Ok(None);
    }
    let operator = node.get("operator")?;
    let form = if operator.is_pair("comparison", "==") {
        "=="
    } else if operator.is_pair("comparison", "!=") {
        "!="
    } else if operator.is_pair("scalar_call", "same_value") {
        "same_value"
    } else {
        return Ok(None);
    };
    if operations.len()
        != 1 + usize::from(negated)
            + 2 * usize::from(!keys.is_empty())
            + 2 * usize::from(!uses.is_empty())
            + extra
    {
        return Ok(None);
    }
    let mut found = Vec::new();
    for item in operands.iter().chain(keys).chain(&selected) {
        found.push(_float_cell_field(records, item)?);
    }
    let Some(reads) = found.into_iter().collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    let carrier = |record: &Record| -> _Compiled<Option<Cell>> {
        Ok(match record.get("physical")? {
            Value::Str(physical) => port.mysql_float_cell_carrier(physical),
            _ => None,
        })
    };
    let mut carriers = Vec::new();
    for (_, record) in &reads {
        carriers.push(carrier(record)?);
    }
    let owners: Vec<&Value> = {
        let mut owners = Vec::new();
        for (port, _) in &reads {
            owners.push(port.get("owner")?);
        }
        owners
    };
    let form = if negated {
        format!("not {form}")
    } else {
        form.to_owned()
    };
    let cell = Cell::Tuple(vec![
        Cell::Str(shape.0.clone()),
        Cell::Str(shape.1),
        Cell::Str(form),
    ]);
    let allowed = port.mysql_float_cell_items(&cell);
    let table: Vec<Option<Cell>> = port
        .mysql_float_cell_table(&shape.0)
        .ok_or(SchemaError::Python("KeyError"))?
        .into_iter()
        .map(Some)
        .collect();
    for source in sources {
        if inner.address() == Some(&source.address) {
            continue;
        }
        let mut held = Vec::new();
        for item in _compiled_tuple(source.get("fields")?)? {
            held.push(carrier(_compiled_at(records, _compiled_address(item)?)?)?);
        }
        // ANTI: O's fields in any order; I's other fields never reach the SQL.
        if if uses.is_empty() {
            held != table
        } else {
            !_same_multiset(&held, &table)
        } {
            return Ok(None);
        }
    }
    let float = Some(Cell::s("float"));
    let widths = port.mysql_float_cell_key_widths();
    if carriers[..2] != [float.clone(), float]
        || reads[0].0.address == reads[1].0.address
        || carriers[2 + keys.len()..].iter().any(|carrier| {
            !carrier
                .as_ref()
                .is_some_and(|carrier| allowed.contains(carrier))
        })
        || (!joins.is_empty() || !uses.is_empty()) && owners[0] == owners[1]
        || !keys.is_empty()
            && (carriers.get(2) != carriers.get(3)
                || !matches!(carriers.get(2), Some(Some(Cell::Int(width))) if widths.contains(width))
                || owners.get(2) == owners.get(3))
    {
        return Ok(None);
    }
    Ok(Some(cell))
}

/// py: `_project/project_completed_semantics.py:3013`. The `first` and `last` of the one MySQL
/// aggregate that compiled replay finds in the S13 statement class (`ranked_records`), by
/// address.
pub fn _ranked_values(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
    entry: &Record,
    family: &str,
) -> _Compiled<std::collections::HashSet<Value>> {
    let aggregate = if family != "mysql" {
        None
    } else {
        port.ranked_records(records, entry, None)?
    };
    let Some(aggregate) = aggregate else {
        return Ok(std::collections::HashSet::new());
    };
    Ok(
        _compiled_tuple(_compiled_at(records, &aggregate)?.get("values")?)?
            .iter()
            .cloned()
            .collect(),
    )
}

/// py: `_project/project_completed_semantics.py:3024`
pub const _FLOAT_KEY_KINDS: &[&str] = &[
    "entry",
    "target",
    "premise",
    "policy",
    "declaration",
    "source",
    "source_unique",
    "field",
    "port",
    "use",
    "read",
    "site",
    "literal",
    "row",
    "output",
    "requirement",
    "requirement_origin",
    "requirement_link",
    "aggregate",
    "aggregate_value",
];

/// A key read of `_compiled_float_key_cell` (its `field`): a read of a source port, directly or
/// through the `let` rows' ports, or of a computed key's operation's one field.
fn _float_key_field<'a>(
    records: &'a _CompiledRecords,
    source: &Record,
    lets: &[&Arc<Record>],
    cells: &std::collections::BTreeSet<Address>,
    item: &Value,
    computed: bool,
) -> _Compiled<Option<(Address, Option<&'a Arc<Record>>)>> {
    let mut item = item.clone();
    for _ in 0..=lets.len() {
        let Some(read) = _compiled_get(records, &item) else {
            return Ok(None);
        };
        if read.address.kind != "read" || !_is_str(read.get("role")?, "value") {
            return Ok(None);
        }
        let Some(port) = _compiled_get(records, read.get("port")?) else {
            return Ok(None);
        };
        let owner = port.get("owner")?;
        if owner.address() == Some(&source.address) {
            return Ok(Some((
                port.address.clone(),
                _compiled_get(records, port.get("source")?),
            )));
        }
        if !lets.iter().any(|row| owner.address() == Some(&row.address)) {
            return Ok(None);
        }
        item = port.get("source")?.clone();
        if !item.is_none() && item.kind()? == "operation" {
            let mut reads = Vec::new();
            for operand in
                _compiled_tuple(_compiled_at(records, _compiled_address(&item)?)?.get("operands")?)?
            {
                if operand.kind()? == "read" {
                    reads.push(operand);
                }
            }
            if !computed || !item.address().is_some_and(|a| cells.contains(a)) || reads.len() != 1 {
                return Ok(None);
            }
            return _float_key_field(records, source, lets, cells, reads[0], false);
        }
    }
    Ok(None)
}

/// py: `_project/project_completed_semantics.py:3050`. The Phase77 S07 cell
/// (`rows.MYSQL_FLOAT_KEY_CELLS`) of a bundle, re-derived from its own records as emission
/// derives it from its plan: one source, an aggregate over it grouped by one to three direct
/// reads with one `count()` of no argument, and one projection row reading the aggregate's
/// outputs in order (MC E4B's P8 `let` rows per computed key included); None outside every cell.
pub fn _compiled_float_key_cell(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
) -> _Compiled<Option<crate::ports::Cell>> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &dyn crate::ports::CompletionPort,
            &_CompiledRecords,
        ) -> _Compiled<Option<crate::ports::Cell>>,
    >("semantics._compiled_float_key_cell")
    {
        return replaced(port, records);
    }
    use crate::ports::Cell;
    let by_kind = _by_kind(records);
    let get = |kind: &str| by_kind.get(kind).map(Vec::as_slice).unwrap_or(&[]);
    let (sources, rows, entries) = (get("source"), get("row"), get("entry"));
    let (aggregates, values, declarations) =
        (get("aggregate"), get("aggregate_value"), get("declaration"));
    let mut lets = Vec::new();
    for row in rows {
        if _is_str(row.get("stage")?, "let") {
            lets.push(*row);
        }
    }
    let cells = if !lets.is_empty() && entries.len() == 1 {
        port.mysql_compiled_float_statement(records, _compiled_at(records, &entries[0].address)?)?
    } else {
        std::collections::BTreeSet::new()
    };
    if !by_kind
        .keys()
        .all(|kind| _FLOAT_KEY_KINDS.contains(kind) || !lets.is_empty() && *kind == "operation")
        || aggregates.len() != 1
        || values.len() != 1
        || sources.len() != 1
        || rows.len() != 1 + lets.len()
        || entries.len() != 1
        || !lets.is_empty() && cells.is_empty()
    {
        return Ok(None);
    }
    let mut relations = 0;
    for item in declarations {
        relations += usize::from(_is_str(item.get("namespace")?, "relation"));
    }
    if relations != 2 {
        return Ok(None);
    }
    for item in declarations {
        let namespace = item.get("namespace")?;
        if !_is_str(namespace, "relation") && !_is_str(namespace, "type")
            || !item.get("let")?.is_none()
        {
            return Ok(None);
        }
    }
    for record in get("literal") {
        let Some(site) = _compiled_get(records, record.get("site")?) else {
            return Ok(None);
        };
        let role = site.get("role")?;
        if !_is_str(role, "connector")
            && !_is_str(role, "type_argument")
            && !(!lets.is_empty() && _is_str(role, "let"))
        {
            return Ok(None);
        }
    }
    let source = sources[0];
    let mut projections = Vec::new();
    for row in rows {
        if !_is_str(row.get("stage")?, "let") {
            projections.push(*row);
        }
    }
    let [projection] = projections[..] else {
        return Err(SchemaError::Python("ValueError"));
    };
    let (aggregate, value) = (aggregates[0], values[0]);
    let (keys, outputs) = (
        _compiled_tuple(aggregate.get("keys")?)?,
        _compiled_tuple(aggregate.get("outputs")?)?,
    );
    let at = |address: &Value, name: &str| -> _Compiled<Value> {
        Ok(match _compiled_get(records, address) {
            None => Value::None,
            Some(record) => record.get(name)?.clone(),
        })
    };
    let reads_port = |item: &Value, port: &Value| -> _Compiled<bool> {
        let Some(read) = _compiled_get(records, item) else {
            return Ok(false);
        };
        Ok(read.address.kind == "read"
            && _is_str(read.get("role")?, "value")
            && read.get("port")? == port)
    };
    let input = lets.last().copied().unwrap_or(source);
    let mut stop = !_is_str(aggregate.get("mode")?, "grouped")
        || aggregate.get("input")?.address() != Some(&input.address)
        || !(1..=3).contains(&keys.len())
        || *aggregate.get("values")? != Value::Tuple(vec![Value::Address(value.address.clone())])
        || !_is_str(value.get("function")?, "count")
        || _truthy(value.get("arguments")?)
        || _truthy(value.get("order_by")?)
        || outputs.len() != keys.len() + 1;
    if !stop {
        let mut sources_of = Vec::new();
        for port in outputs {
            sources_of.push(at(port, "source")?);
        }
        let mut expected = keys.to_vec();
        expected.push(Value::Address(value.address.clone()));
        stop = sources_of != expected
            || projection.get("input")?.address() != Some(&aggregate.address)
            || _compiled_tuple(projection.get("values")?)?.len() != outputs.len();
    }
    if !stop {
        for (item, port) in _compiled_tuple(projection.get("values")?)?
            .iter()
            .zip(outputs)
        {
            if !reads_port(item, port)? {
                stop = true;
                break;
            }
        }
    }
    if stop
        || !_is_str(projection.get("stage")?, "projection")
        || !projection.get("predicate")?.is_none()
        || entries[0].get("terminal")?.address() != Some(&projection.address)
    {
        return Ok(None);
    }
    let mut reads = Vec::new();
    for item in keys {
        if let Some((port, Some(record))) =
            _float_key_field(records, source, &lets, &cells, item, true)?
        {
            reads.push((port, record));
        }
    }
    let ports: std::collections::HashSet<&Address> = reads.iter().map(|(port, _)| port).collect();
    if reads.len() != keys.len() || ports.len() != reads.len() {
        return Ok(None);
    }
    let mut carriers = Vec::new();
    for (_, record) in &reads {
        let tag = _compiled_tuple(record.get("logical")?)?
            .first()
            .ok_or(SchemaError::Python("IndexError"))?;
        let carrier = match (tag, record.get("physical")?) {
            (Value::Str(tag), Value::Str(physical)) => port.mysql_float_key_carrier(tag, physical),
            _ => None,
        };
        // A None carrier is in no cell.
        let Some(carrier) = carrier else {
            return Ok(None);
        };
        carriers.push(Cell::Str(carrier));
    }
    let cell = Cell::Tuple(vec![Cell::s("group"), Cell::Tuple(carriers)]);
    Ok(port.mysql_float_key_cell(&cell).then_some(cell))
}

/// py: `_project/project_completed_semantics.py:3193`. Whether a compiled MySQL Float GROUP BY
/// key emits: its carrier is the finite binary64 DOUBLE and the bundle is an S07 cell
/// (`_compiled_float_key_cell`).
pub fn compiled_float_key_admitted(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
    realization: Option<&crate::ports::Realization>,
) -> _Compiled<bool> {
    let Some(target) = records.get(&Address::new("target", 0)) else {
        return Ok(false);
    };
    if !_is_str(target.get("family")?, "mysql") {
        return Ok(false);
    }
    let Some(realization) = realization else {
        return Ok(false);
    };
    Ok(port.float_carrier(realization, Some("mysql"), false)
        && _compiled_float_key_cell(port, records)?.is_some())
}

/// py: `_project/project_completed_semantics.py:3210`. Whether the operation at `address` lies in
/// a JOIN's `on` tree.
pub fn _compiled_in_on(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
    let mut pending = Vec::new();
    for record in records.values() {
        if record.address.kind == "join" && !record.get("predicate")?.is_none() {
            pending.push(record.get("predicate")?.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    while let Some(item) = pending.pop() {
        if item.address() == Some(address) {
            return Ok(true);
        }
        let Some(record) = _compiled_get(records, &item) else {
            continue;
        };
        if seen.contains(&item) || record.address.kind != "operation" {
            continue;
        }
        pending.extend(_compiled_tuple(record.get("operands")?)?.iter().cloned());
        seen.insert(item);
    }
    Ok(false)
}

/// The state of `_compiled_nullsafe_cell`'s `signature` walk: the JOIN sides in order, the
/// operations seen and the `same_value` calls met.
struct _NullsafeWalk<'a> {
    records: &'a _CompiledRecords,
    sides: [(&'static str, &'a Arc<Record>); 2],
    seen: std::collections::HashSet<Value>,
    calls: Vec<Value>,
}

impl _NullsafeWalk<'_> {
    /// `signature(item)`; None also stands for a tuple holding a None, which is no structure.
    fn signature(&mut self, item: &Value) -> _Compiled<Option<crate::ports::Cell>> {
        use crate::ports::Cell;
        let Some(record) = _compiled_get(self.records, item) else {
            return Ok(None);
        };
        if self.seen.contains(item) || record.address.kind != "operation" {
            return Ok(None);
        }
        self.seen.insert(item.clone());
        let operator = record.get("operator")?;
        let operands = _compiled_tuple(record.get("operands")?)?;
        let token = |operator: &Value| match operator.tuple() {
            Some([_, Value::Str(token)]) => Ok(Cell::Str(token.clone())),
            _ => Err(SchemaError::Python("IndexError")),
        };
        let mut parts = Vec::new();
        if (operator.is_pair("binary", "and") || operator.is_pair("binary", "or"))
            && operands.len() == 2
        {
            parts.push(Some(token(operator)?));
            for child in operands {
                parts.push(self.signature(child)?);
            }
        } else if operator.is_pair("not", "not") && operands.len() == 1 {
            parts.push(Some(Cell::s("not")));
            parts.push(self.signature(&operands[0])?);
        } else {
            if operator.is_pair("scalar_call", "same_value") {
                self.calls.push(item.clone());
            } else if !operator.is_pair("comparison", "==") {
                return Ok(None);
            }
            parts.push(Some(token(operator)?));
            for child in operands {
                parts.push(self.read(child)?);
            }
        }
        Ok(parts
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .map(Cell::Tuple))
    }

    /// `read(item)`: `(side, port index)` of a direct read of one JOIN input's port.
    fn read(&self, item: &Value) -> _Compiled<Option<crate::ports::Cell>> {
        use crate::ports::Cell;
        let Some(record) = _compiled_get(self.records, item) else {
            return Ok(None);
        };
        if record.address.kind != "read" || !_is_str(record.get("role")?, "value") {
            return Ok(None);
        }
        for (side, r#use) in self.sides {
            if record.get("use")?.address() == Some(&r#use.address) {
                let ports = _compiled_tuple(r#use.get("ports")?)?;
                let port = record.get("port")?;
                if let Some(index) = ports.iter().position(|item| item == port) {
                    return Ok(Some(Cell::Tuple(vec![
                        Cell::s(side),
                        Cell::Int(index as i64),
                    ])));
                }
            }
        }
        Ok(None)
    }
}

/// py: `_project/project_completed_semantics.py:3230`. The cell (`rows.NULLSAFE_JOIN_CELLS`) of
/// the JOIN `on` `same_value` call at `address`, re-derived from the bundle's own records as
/// emission derives it from its plan (`rows.nullsafe_join_cell`). None outside every cell.
pub fn _compiled_nullsafe_cell(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
    address: &Address,
) -> _Compiled<Option<crate::ports::Cell>> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &dyn crate::ports::CompletionPort,
            &_CompiledRecords,
            &Address,
        ) -> _Compiled<Option<crate::ports::Cell>>,
    >("semantics._compiled_nullsafe_cell")
    {
        return replaced(port, records, address);
    }
    use crate::ports::Cell;
    let by_kind = _by_kind(records);
    let get = |kind: &str| by_kind.get(kind).map(Vec::as_slice).unwrap_or(&[]);
    let (sources, joins, rows, targets) = (get("source"), get("join"), get("row"), get("target"));
    if !by_kind
        .keys()
        .all(|kind| *kind != "source_unique" && _FLOAT_CELL_KINDS.contains(kind))
        || get("operation").len() > 7
        || get("entry").len() != 1
        || targets.len() != 1
        || joins.len() != 1
        || sources.len() != 2
        || rows.len() != 1
    {
        return Ok(None);
    }
    for record in get("literal") {
        // A source's connector or a Decimal(p, s) type argument only.
        let Some(site) = _compiled_get(records, record.get("site")?) else {
            return Ok(None);
        };
        let role = site.get("role")?;
        if !_is_str(role, "connector") && !_is_str(role, "type_argument") {
            return Ok(None);
        }
    }
    let (family, join, projection) = (targets[0].get("family")?, joins[0], rows[0]);
    let mut inputs = Vec::new();
    for r#use in _compiled_tuple(join.get("inputs")?)? {
        inputs.push(_compiled_at(records, _compiled_address(r#use)?)?);
    }
    let kind = join.get("kind")?;
    if !(_is_str(kind, "inner") || _is_str(kind, "left") || _is_str(kind, "right"))
        || _truthy(join.get("equalities")?)
        || inputs.len() != 2
    {
        return Ok(None);
    }
    let (left, right) = (inputs[0].get("producer")?, inputs[1].get("producer")?);
    let (first, second) = (&sources[0].address, &sources[1].address);
    let mut names = Vec::new();
    for source in sources {
        let name = (
            source.get("namespace")?.clone(),
            source.get("name")?.clone(),
        );
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if !(left.address() == Some(first) && right.address() == Some(second)
        || left.address() == Some(second) && right.address() == Some(first))
        || names.len() != 2
        || !_is_str(projection.get("stage")?, "projection")
        || projection.get("input")?.address() != Some(&join.address)
        || !projection.get("predicate")?.is_none()
    {
        return Ok(None);
    }
    let sides = if _is_str(kind, "right") {
        [("o", inputs[1]), ("i", inputs[0])]
    } else {
        [("o", inputs[0]), ("i", inputs[1])]
    };
    let mut walk = _NullsafeWalk {
        records,
        sides,
        seen: std::collections::HashSet::new(),
        calls: Vec::new(),
    };
    let signature = walk.signature(join.get("predicate")?)?;
    let structure = signature.and_then(|signature| port.nullsafe_join_structure(&signature));
    let mut fields = Vec::new();
    for r#use in &inputs {
        let producer = _compiled_at(records, _compiled_address(r#use.get("producer")?)?)?;
        let mut physical = Vec::new();
        for item in _compiled_tuple(producer.get("fields")?)? {
            physical.push(
                _compiled_at(records, _compiled_address(item)?)?
                    .get("physical")?
                    .clone(),
            );
        }
        fields.push(physical);
    }
    // `NULLSAFE_JOIN_CARRIERS.get(family, {})`: no carrier for a family that is no str.
    let family_text = match family {
        Value::Str(family) => family.as_str(),
        _ => "",
    };
    let mut carrier = None;
    if fields[0].len() > 1 {
        let second = _json_value(&fields[0][1]);
        for name in port.nullsafe_join_carriers(family_text) {
            let expected = port.nullsafe_join_fields(family_text, "S1", &name);
            let expected = expected.get(1).ok_or(SchemaError::Python("IndexError"))?;
            if second
                .as_ref()
                .is_some_and(|second| _json_eq(second, expected))
            {
                carrier = Some(name);
                break;
            }
        }
    }
    let (Some(structure), Some(carrier)) = (structure, carrier) else {
        return Ok(None);
    };
    if !walk.calls.contains(&Value::Address(address.clone()))
        || get("operation").len() != walk.seen.len()
    {
        return Ok(None);
    }
    // A projection value reads a JOIN output whose value reads an input port.
    let carried = |item: &Value| -> _Compiled<Value> {
        let Some(read) = _compiled_get(records, item) else {
            return Ok(Value::None);
        };
        let Some(port) = _compiled_get(records, read.get("port")?) else {
            return Ok(Value::None);
        };
        let Some(value) = _compiled_get(records, port.get("source")?) else {
            return Ok(Value::None);
        };
        if read.address.kind != "read"
            || port.get("owner")?.address() != Some(&join.address)
            || value.address.kind != "join_value"
        {
            return Ok(Value::None);
        }
        Ok(
            _compiled_at(records, _compiled_address(value.get("input")?)?)?
                .get("port")?
                .clone(),
        )
    };
    let mut values = Vec::new();
    for item in _compiled_tuple(projection.get("values")?)? {
        values.push(carried(item)?);
    }
    let mut ports = _compiled_tuple(inputs[0].get("ports")?)?.to_vec();
    ports.extend_from_slice(_compiled_tuple(inputs[1].get("ports")?)?);
    if values != ports {
        return Ok(None);
    }
    let expected = port.nullsafe_join_fields(family_text, &structure, &carrier);
    for source in &fields {
        let loaded: Vec<Option<pyvalue::json::Value>> = source.iter().map(_json_value).collect();
        if loaded.len() != expected.len()
            || !loaded
                .iter()
                .zip(&expected)
                .all(|(item, expected)| item.as_ref().is_some_and(|item| _json_eq(item, expected)))
        {
            return Ok(None);
        }
    }
    let Value::Str(kind) = kind else {
        return Ok(None);
    };
    let cell = Cell::Tuple(vec![
        Cell::s(family_text),
        Cell::Str(kind.clone()),
        Cell::Str(structure),
        Cell::Str(carrier),
    ]);
    Ok(port.nullsafe_join_cell(&cell).then_some(cell))
}

/// py: `_project/project_completed_semantics.py:3380`. `json.loads(text)`; None when it fails
/// (TypeError, ValueError) or loads `null`.
pub fn _json_value(text: &Value) -> Option<pyvalue::json::Value> {
    let Value::Str(text) = text else {
        return None;
    };
    match pyvalue::json_read::loads(
        &pyvalue::PyStr::from(text.as_str()),
        &mut pyvalue::json_read::Hooks::default(),
    ) {
        Ok(pyvalue::json::Value::Null) | Err(_) => None,
        Ok(value) => Some(value),
    }
}

/// py: `_project/project_completed_semantics.py:3389`. Whether this argument of aggregate
/// `function` reads a query parameter, below an operation or through a `let:` value, which
/// compile_query refuses (PIE-S2355) except through a `let:` name that is the whole argument of
/// `count`, `avg`, `min` or `max`.
pub fn _reads_a_parameter(
    records: &_CompiledRecords,
    function: Option<&str>,
    address: &Address,
) -> _Compiled<bool> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&_CompiledRecords, Option<&str>, &Address) -> _Compiled<bool>,
    >("semantics._reads_a_parameter")
    {
        return replaced(records, function, address);
    }
    if address.kind == "read" && matches!(function, Some("count" | "avg" | "min" | "max")) {
        return Ok(false);
    }
    let address = _let_value(records, address)?;
    if address.kind == "parameter_read" {
        return Ok(true);
    }
    if address.kind == "operation" {
        for operand in _compiled_tuple(_compiled_at(records, &address)?.get("operands")?)? {
            if _reads_a_parameter(records, None, _compiled_address(operand)?)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// py: `_project/project_completed_semantics.py:3406`. What `address` holds when it reads a
/// `let:` name of its own statement: the `let:` value, through the stages that carry it on, a
/// GROUP BY key included; `address` itself for a read of an input field, of an aggregate value
/// or of any other record.
pub fn _let_value(records: &_CompiledRecords, address: &Address) -> _Compiled<Address> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&_CompiledRecords, &Address) -> _Compiled<Address>,
    >("semantics._let_value")
    {
        return replaced(records, address);
    }
    if address.kind != "read" {
        return Ok(address.clone());
    }
    let field = |address: &Address, name: &str| -> _Compiled<Address> {
        Ok(_compiled_address(_compiled_at(records, address)?.get(name)?)?.clone())
    };
    let owner = _compiled_at(records, &field(&field(address, "use")?, "consumer")?)?
        .get("owner")?
        .clone();
    let mut address = address.clone();
    while address.kind == "read" {
        let port = _compiled_at(records, &field(&address, "port")?)?;
        let stage = _compiled_address(port.get("owner")?)?;
        if !matches!(stage.kind.as_str(), "row" | "window" | "aggregate")
            || *_compiled_at(records, stage)?.get("owner")? != owner
        {
            break;
        }
        let source = _compiled_address(port.get("source")?)?;
        if source.kind != "read"
            && (stage.kind != "row"
                || !matches!(_compiled_at(records, stage)?.get("stage")?, Value::Str(kind) if kind == "let"))
        {
            break;
        }
        address = source.clone();
    }
    Ok(address)
}

/// py: `_project/project_completed_semantics.py:3430`. Whether `address` reads a computed
/// `let:` value of its own statement, itself or below its operations.
pub fn _reads_a_let_value(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
    if address.kind == "operation" {
        for operand in _compiled_tuple(_compiled_at(records, address)?.get("operands")?)? {
            if _reads_a_let_value(records, _compiled_address(operand)?)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    Ok(address.kind == "read" && _let_value(records, address)?.kind != "read")
}

/// py: `_project/project_completed_semantics.py:3444`. The operands of aggregate `function` that
/// compile_query writes over fields alone, so that none reads a computed `let:` value
/// (`_reads_a_let_value`): each input of a conditional count or sum and of a test of the group
/// (PIE-S2102, PIE-S2334).
pub fn _field_operands<'a>(
    port: &dyn crate::ports::CompletionPort,
    function: &str,
    operands: &'a [Value],
) -> &'a [Value] {
    if port.filtered_functions().contains(&function) {
        operands
    } else {
        &[]
    }
}

/// The reads and constants below `address`, a `let:` value already followed, through these
/// operators and one-argument calls, following each operand's `let:` value; None for any other
/// form (`_source_argument.leaves`).
fn _argument_leaves<'a>(
    records: &'a _CompiledRecords,
    address: &Address,
    unary: &[&str],
    binary: &[&str],
    calls: &[&str],
) -> _Compiled<Option<Vec<&'a Arc<Record>>>> {
    let record = _compiled_at(records, address)?;
    if address.kind != "operation" {
        return Ok(Some(vec![record]));
    }
    let [role, token] = _compiled_tuple(record.get("operator")?)? else {
        return Err(SchemaError::Python("ValueError"));
    };
    let mut operands = Vec::new();
    for operand in _compiled_tuple(record.get("operands")?)? {
        operands.push(_let_value(records, _compiled_address(operand)?)?);
    }
    let among = |tokens: &[&str]| tokens.iter().any(|item| _is_str(token, item));
    let count = operands.len();
    let admitted = _is_str(role, "unary") && count == 1 && among(unary)
        || _is_str(role, "binary")
            && count == 2
            && among(binary)
            // An arithmetic `null` has no type of its own (count's law).
            && (_is_str(token, "and")
                || _is_str(token, "or")
                || operands.iter().all(|operand| operand.kind != "null_literal"))
        || _is_str(role, "scalar_call") && count == 1 && among(calls);
    if !admitted {
        return Ok(None);
    }
    let (mut found, mut missing) = (Vec::new(), false);
    for operand in &operands {
        match _argument_leaves(records, operand, unary, binary, calls)? {
            Some(leaves) => found.extend(leaves),
            None => missing = true,
        }
    }
    Ok((!missing).then_some(found))
}

/// A computed extremum needs one ordinary aggregation over an unjoined row.
/// Match its own declaration, so a JOIN in another query or a producer does
/// not affect it. A missing or shared aggregate value supplies no evidence.
fn single_input_values(
    records: &_CompiledRecords,
) -> _Compiled<std::collections::HashSet<&Address>> {
    use std::collections::HashSet;

    let mut joined = HashSet::new();
    for join in records.values().filter(|r| r.address.kind == "join") {
        joined.insert(_compiled_address(join.get("owner")?)?);
    }
    let mut seen = HashSet::new();
    let mut admitted = HashSet::new();
    for aggregate in records.values().filter(|r| r.address.kind == "aggregate") {
        let single = !joined.contains(_compiled_address(aggregate.get("owner")?)?);
        for value in _compiled_tuple(aggregate.get("values")?)? {
            let value = _compiled_address(value)?;
            if seen.insert(value) && single {
                admitted.insert(value);
            } else {
                admitted.remove(value);
            }
        }
    }
    Ok(admitted)
}

/// py: `_project/project_completed_semantics.py:3456`. Whether compile_query admits this
/// aggregate argument: the semantic projection law (`accepts_projection_argument`)
/// restated over the records, without building a source expression (PL.48 (1)).
pub fn _source_argument(
    records: &_CompiledRecords,
    function: &str,
    argument: &CompiledScalarFact,
    single_input: bool,
) -> _Compiled<bool> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&_CompiledRecords, &str, &CompiledScalarFact) -> _Compiled<bool>,
    >("semantics._source_argument")
    {
        return replaced(records, function, argument);
    }
    use pietto_project_base::_project::project_compiled_schema::ScalarValue;
    use pietto_semantic::semantic::aggregates::{
        is_supported_count_argument, is_supported_numeric_argument,
    };
    use pietto_semantic::semantic::model::TypeKind;
    let builtin = |names: &[&str]| {
        let resolved = &argument.value_type.resolved_type;
        resolved.kind == TypeKind::Builtin && names.contains(&resolved.name.as_str())
    };
    let mut address = (*argument.address).clone();
    if !matches!(function, "min" | "max") {
        address = _let_value(records, &address)?;
    }
    if address.kind == "read" {
        return Ok(true);
    }
    let reads = |record: &&Arc<Record>| record.address.kind == "read";
    match function {
        "min" | "max" if !single_input || address.kind != "operation" => Ok(false),
        "sum" | "avg" | "min" | "max" => {
            let found = _argument_leaves(records, &address, &["+", "-"], &["+", "-", "*"], &[])?;
            let Some(found) = found.filter(|found| found.iter().any(reads)) else {
                return Ok(false);
            };
            let constants: Vec<_> = found.iter().filter(|record| !reads(record)).collect();
            if constants.is_empty() {
                return Ok(is_supported_numeric_argument(&argument.value_type));
            }
            if !builtin(&["Int", "Float"]) {
                return Ok(false);
            }
            for record in constants {
                let admitted = match record.address.kind.as_str() {
                    "literal" => match record.get("value")? {
                        Value::Scalar(scalar) => {
                            matches!(scalar.value, ScalarValue::Int(_) | ScalarValue::Float(_))
                        }
                        _ => return Err(SchemaError::Python("AttributeError")),
                    },
                    "parameter_read" => {
                        let tag =
                            _compiled_at(records, _compiled_address(record.get("parameter")?)?)?
                                .get("tag")?;
                        _is_str(tag, "Int") || _is_str(tag, "Float")
                    }
                    _ => false,
                };
                if !admitted {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        "count" => {
            let found = _argument_leaves(
                records,
                &address,
                &["+", "-"],
                &["+", "-", "*", "%", "and", "or"],
                &["lower", "trim", "len"],
            )?;
            let kinds = ["read", "literal", "null_literal", "parameter_read"];
            Ok(found.is_some_and(|found| {
                found.iter().any(reads)
                    && found
                        .iter()
                        .all(|record| kinds.contains(&record.address.kind.as_str()))
            }) && is_supported_count_argument(&argument.value_type))
        }
        "count_distinct" => {
            let found = _argument_leaves(records, &address, &[], &[], &["lower", "trim"])?;
            Ok(builtin(&["Text"]) && found.is_some_and(|found| found.first().is_some_and(reads)))
        }
        _ => Ok(function == "string_agg" && builtin(&["Text"])),
    }
}

/// py: `_project/project_completed_semantics.py:3548`. The result type of one compiled aggregate
/// value: a `first` or `last` of an aggregation without GROUP BY may read an empty input, which
/// gives None; None when its aggregation's mode is not one of the two.
pub fn _ordered_value_type(
    records: &_CompiledRecords,
    record: &Record,
    typed: Option<Arc<pietto_semantic::semantic::model::ValueType>>,
) -> _Compiled<Option<Arc<pietto_semantic::semantic::model::ValueType>>> {
    let Some(typed) = typed else {
        return Ok(None);
    };
    let function = record.get("function")?;
    if !_is_str(function, "first") && !_is_str(function, "last") {
        return Ok(Some(typed));
    }
    let mut modes: Vec<&Value> = Vec::new();
    for parent in records.values() {
        if parent.address.kind == "aggregate"
            && _compiled_tuple(parent.get("values")?)?
                .iter()
                .any(|value| value.address() == Some(&record.address))
        {
            let mode = parent.get("mode")?;
            if !modes.contains(&mode) {
                modes.push(mode);
            }
        }
    }
    let grouped = match modes[..] {
        [mode] if _is_str(mode, "grouped") => true,
        [mode] if _is_str(mode, "global") => false,
        _ => return Ok(None),
    };
    Ok(Some(
        pietto_semantic::semantic::aggregates::ordered_value_result(&typed, grouped),
    ))
}

/// py: `_project/project_completed_semantics.py:3564`. The S05 cell of a MySQL bundle (its one
/// `aggregate_value` address), from its records alone; None elsewhere.
pub fn _spread_cell(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
    entry: &Record,
    family: &str,
) -> _Compiled<Option<Address>> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &dyn crate::ports::CompletionPort,
            &_CompiledRecords,
            &Record,
            &str,
        ) -> _Compiled<Option<Address>>,
    >("semantics._spread_cell")
    {
        return replaced(port, records, entry, family);
    }
    if family != "mysql" {
        return Ok(None);
    }
    port.mysql_compiled_spread_cell(records, entry)
}

/// The scalar record kinds a compiled fact derives (py 3755).
const _SCALAR_KINDS: &[&str] = &[
    "field",
    "port",
    "read",
    "literal",
    "null_literal",
    "parameter_read",
    "operation",
    "aggregate_value",
    "window_value",
    "set_value",
    "join_value",
];

/// Each MySQL operation or read represents one expression occurrence. Repeated
/// reads of a column or a let share the port but have separate read records.
/// Count only inputs to evaluation, never port, block-use or requirement
/// metadata that points back to that occurrence. Report operation and read
/// uniqueness separately so existing argument diagnostics precede read reuse.
fn mysql_unique_expression_sites(
    family: &str,
    records: &_CompiledRecords,
) -> _Compiled<(bool, bool)> {
    if family != "mysql" {
        return Ok((true, true));
    }
    let mut unique_reads = true;
    let mut seen = std::collections::HashSet::new();
    for record in records.values() {
        // The expression roots checked by compiled verification, plus each
        // operation's immediate inputs. Do not traverse shared upstream units.
        let fields: &[&str] = match record.address.kind.as_str() {
            "row" => &["values", "predicate"],
            "join" => &["predicate"],
            "aggregate_value" => &["arguments"],
            "aggregate_order" => &["value"],
            "operation" => &["operands"],
            _ => continue,
        };
        for field in fields {
            let value = record.get(field)?;
            for input in value.tuple().unwrap_or_else(|| std::slice::from_ref(value)) {
                if let Some(address) = input.address()
                    && matches!(address.kind.as_str(), "operation" | "read")
                    && !seen.insert(address)
                {
                    if address.kind == "operation" {
                        return Ok((false, unique_reads));
                    }
                    unique_reads = false;
                }
            }
        }
    }
    Ok((true, unique_reads))
}

/// `records[value]` for a record value: a KeyError unless it is the address of a record.
fn _compiled_at_value<'a>(
    records: &'a _CompiledRecords,
    value: &Value,
) -> _Compiled<&'a Arc<Record>> {
    _compiled_get(records, value).ok_or(SchemaError::Python("KeyError"))
}

/// A record value read as a str (a TypeError otherwise).
fn _compiled_str(value: &Value) -> _Compiled<&str> {
    match value {
        Value::Str(text) => Ok(text),
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// `facts[address]`: a KeyError when no fact is derived there yet.
fn _fact<'a>(
    facts: &'a std::collections::HashMap<Address, Arc<CompiledScalarFact>>,
    address: &Address,
) -> _Compiled<&'a Arc<CompiledScalarFact>> {
    facts.get(address).ok_or(SchemaError::Python("KeyError"))
}

/// A fact's realization (`fact.realization`, read as one): an AttributeError on None.
fn _realization_of(fact: &CompiledScalarFact) -> _Compiled<&crate::ports::Realization> {
    fact.realization
        .as_deref()
        .ok_or(SchemaError::Python("AttributeError"))
}

/// `ValueType(ResolvedType(name, kind), nullability)`.
/// `expressions.resolved_comparison_value_type(left, right)`, the module function Python's
/// derivation and verifier look up at call time (a `forge-hooks` stand-in when a test set one).
fn _comparison_value_type(
    left: &pietto_semantic::semantic::model::ValueType,
    right: &pietto_semantic::semantic::model::ValueType,
) -> (
    Arc<pietto_semantic::semantic::model::ValueType>,
    Option<&'static str>,
) {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &pietto_semantic::semantic::model::ValueType,
            &pietto_semantic::semantic::model::ValueType,
        ) -> (
            Arc<pietto_semantic::semantic::model::ValueType>,
            Option<&'static str>,
        ),
    >("expressions.resolved_comparison_value_type")
    {
        return replaced(left, right);
    }
    pietto_semantic::semantic::expressions::resolved_comparison_value_type(
        &Ast::new(),
        left,
        right,
        None,
        None,
    )
}

fn _value_type(
    name: &str,
    kind: pietto_semantic::semantic::model::TypeKind,
    nullability: pietto_semantic::semantic::model::EffectiveNullability,
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    use pietto_semantic::semantic::model::{ResolvedType, ValueType, ValueTypeKind};
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: name.to_owned(),
            kind,
            definition: None,
        }),
        nullability,
        kind: ValueTypeKind::Known,
    })
}

/// `ValueType(resolved_type, nullability)`.
fn _retyped(
    resolved_type: &Arc<pietto_semantic::semantic::model::ResolvedType>,
    nullability: pietto_semantic::semantic::model::EffectiveNullability,
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    Arc::new(pietto_semantic::semantic::model::ValueType {
        resolved_type: Arc::clone(resolved_type),
        nullability,
        kind: pietto_semantic::semantic::model::ValueTypeKind::Known,
    })
}

/// `("non_null", "unknown", "nullable").index(nullability.value)`.
fn _nullability_rank(nullability: pietto_semantic::semantic::model::EffectiveNullability) -> u8 {
    use pietto_semantic::semantic::model::EffectiveNullability as N;
    match nullability {
        N::NonNull => 0,
        N::Unknown => 1,
        N::Nullable => 2,
    }
}

/// `max(nullabilities, key=_nullability_rank)`: a ValueError when there is none.
fn _widest<I>(nullabilities: I) -> _Compiled<pietto_semantic::semantic::model::EffectiveNullability>
where
    I: IntoIterator<Item = pietto_semantic::semantic::model::EffectiveNullability>,
{
    let mut widest = None;
    for nullability in nullabilities {
        if widest.is_none_or(|current| _nullability_rank(nullability) > _nullability_rank(current))
        {
            widest = Some(nullability);
        }
    }
    widest.ok_or(SchemaError::Python("ValueError"))
}

/// The `declared(value)` of `derive_compiled_semantics`: a record's `(tag, nullability)` pair.
fn _declared(value: &Value) -> _Compiled<Arc<pietto_semantic::semantic::model::ValueType>> {
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind};
    const TAGS: &[&str] = &[
        "Int",
        "Bool",
        "Float",
        "Text",
        "Decimal",
        "Date",
        "Timestamp",
        "UUID",
        "Bytes",
        "Json",
    ];
    if let Some([Value::Str(tag), Value::Str(nullability)]) = value.tuple()
        && TAGS.contains(&tag.as_str())
        && let Some(nullability) = EffectiveNullability::ALL
            .iter()
            .find(|item| item.value() == nullability)
    {
        return Ok(_value_type(tag, TypeKind::Builtin, *nullability));
    }
    _compiled_fail("COMPILED_LOGICAL_TYPE")
}

/// `json.loads(value)` of a record value: a TypeError for a non-str, a ValueError when it does
/// not parse.
fn _json_loads(value: &Value) -> _Compiled<pyvalue::json::Value> {
    let Value::Str(text) = value else {
        return Err(SchemaError::Python("TypeError"));
    };
    pyvalue::json_read::loads(
        &pyvalue::PyStr::from(text.as_str()),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .map_err(|_| SchemaError::Python("ValueError"))
}

/// `described[key]` of a loaded JSON dict (a TypeError for another value, a KeyError when absent).
fn _json_item<'a>(
    described: &'a pyvalue::json::Value,
    key: &str,
) -> _Compiled<&'a pyvalue::json::Value> {
    let pyvalue::json::Value::Object(pairs) = described else {
        return Err(SchemaError::Python("TypeError"));
    };
    pairs
        .iter()
        .rev()
        .find(|(item, _)| *item == pyvalue::json::Key::Str(pyvalue::PyStr::from(key)))
        .map(|(_, value)| value)
        .ok_or(SchemaError::Python("KeyError"))
}

/// A loaded JSON dict as a `Realization`'s `storage` or `domain` dict.
fn _realization_dict(value: &pyvalue::json::Value) -> _Compiled<crate::ports::RealizationDict> {
    // shortcut: a realization's dicts are typed str -> JSON; another shape (which Python would
    // carry until a reader trips on it) is a TypeError here.
    let pyvalue::json::Value::Object(pairs) = value else {
        return Err(SchemaError::Python("TypeError"));
    };
    pairs
        .iter()
        .map(|(key, item)| match key {
            pyvalue::json::Key::Str(text) => text
                .as_str()
                .map(|text| (text.to_owned(), item.clone()))
                .ok_or(SchemaError::Python("TypeError")),
            _ => Err(SchemaError::Python("TypeError")),
        })
        .collect()
}

/// `physical.Realization(tag, d["storage"], d["nullable"], d["domain"], proven)` of a loaded
/// `{storage, nullable, domain}` dict.
fn _described_realization(
    tag: &str,
    described: &pyvalue::json::Value,
    proven: Option<(i64, i64)>,
) -> _Compiled<crate::ports::Realization> {
    let storage = _realization_dict(_json_item(described, "storage")?)?;
    let nullable = match _json_item(described, "nullable")? {
        pyvalue::json::Value::Bool(flag) => crate::py::BoolOrStr::Bool(*flag),
        pyvalue::json::Value::Str(text) => crate::py::BoolOrStr::Str(
            text.as_str()
                .ok_or(SchemaError::Python("TypeError"))?
                .to_owned(),
        ),
        _ => return Err(SchemaError::Python("TypeError")),
    };
    let domain = _realization_dict(_json_item(described, "domain")?)?;
    Ok(crate::ports::Realization::new(
        tag, storage, nullable, domain, proven,
    ))
}

/// `canonical(value)` (a ValueError for a non-finite float).
fn _canonical(value: &pyvalue::json::Value) -> _Compiled<Vec<u8>> {
    pyvalue::json::dumps_canonical(value).map_err(|_| SchemaError::Python("ValueError"))
}

/// `{"storage": .., "nullable": .., "domain": ..}` of a realization, as JSON.
fn _realization_json(realization: &crate::ports::Realization) -> pyvalue::json::Value {
    use pyvalue::json::{Key, Value as J};
    let dict = |items: &crate::ports::RealizationDict| {
        J::Object(
            items
                .iter()
                .map(|(key, value)| (Key::Str(pyvalue::PyStr::from(key.as_str())), value.clone()))
                .collect(),
        )
    };
    let nullable = match &realization.nullable {
        crate::py::BoolOrStr::Bool(flag) => J::Bool(*flag),
        crate::py::BoolOrStr::Str(text) => J::Str(pyvalue::PyStr::from(text.as_str())),
    };
    J::Object(vec![
        (
            Key::Str(pyvalue::PyStr::from("storage")),
            dict(&realization.storage),
        ),
        (Key::Str(pyvalue::PyStr::from("nullable")), nullable),
        (
            Key::Str(pyvalue::PyStr::from("domain")),
            dict(&realization.domain),
        ),
    ])
}

/// A record `Scalar`'s Python value.
pub fn _scalar_value(
    scalar: &pietto_project_base::_project::project_compiled_schema::Scalar,
) -> crate::ports::PyValue {
    use crate::ports::PyValue;
    use pietto_ast::ast_nodes::{Date, DateTime, LiteralValue};
    use pietto_project_base::_project::project_compiled_schema::ScalarValue;
    match &scalar.value {
        ScalarValue::Str(text) if scalar.tag == "Date" => {
            Date::from_isoformat(text).map_or(PyValue::None, |d| (&LiteralValue::Date(d)).into())
        }
        ScalarValue::Str(text) if scalar.tag == "Timestamp" => DateTime::from_isoformat(text)
            .map_or(PyValue::None, |t| (&LiteralValue::DateTime(t)).into()),
        ScalarValue::Bool(flag) => PyValue::Bool(*flag),
        ScalarValue::Int(number) => PyValue::Int(pyvalue::PyInt::from(*number)),
        ScalarValue::Float(number) => PyValue::Float(*number),
        ScalarValue::Str(text) => PyValue::Str(pyvalue::PyStr::from(text.as_str())),
    }
}

/// A literal value as the AST's literal (`resolved_literal_value_type` reads its type); a
/// compiled literal holds only a `Scalar`'s bool, int, float, str, date or naive datetime
/// (`value_valid` admits no other), so any other value reads as unknown, as Python's does.
fn _literal_value(value: &crate::ports::PyValue) -> pietto_ast::ast_nodes::LiteralValue {
    use crate::ports::PyValue;
    use pietto_ast::ast_nodes::LiteralValue;
    match value {
        PyValue::Bool(flag) => LiteralValue::Bool(*flag),
        PyValue::Int(number) => LiteralValue::Int(number.clone()),
        PyValue::Float(number) => LiteralValue::Float(*number),
        PyValue::Str(text) => LiteralValue::Str(text.as_str().unwrap_or_default().into()),
        PyValue::Date(date) => ast_date(date).map_or(LiteralValue::None, LiteralValue::Date),
        PyValue::Datetime(stamp) if stamp.utcoffset.is_none() => ast_date(&stamp.date)
            .and_then(|date| {
                Some(pietto_ast::ast_nodes::DateTime {
                    date,
                    hour: stamp.hour.try_into().ok()?,
                    minute: stamp.minute.try_into().ok()?,
                    second: stamp.second.try_into().ok()?,
                    microsecond: stamp.microsecond,
                })
            })
            .map_or(LiteralValue::None, LiteralValue::DateTime),
        _ => LiteralValue::None,
    }
}

fn ast_date(date: &crate::ports::Date) -> Option<pietto_ast::ast_nodes::Date> {
    pietto_ast::ast_nodes::Date::new(
        date.year.try_into().ok()?,
        date.month.try_into().ok()?,
        date.day.try_into().ok()?,
    )
}

/// An int value within i64, or None.
fn _int64(value: &crate::ports::PyValue) -> Option<i64> {
    match value {
        crate::ports::PyValue::Int(number) => number.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// `-value` (`token == "-"`) or `+value` of an int or float; None for another value.
fn _signed(value: &crate::ports::PyValue, token: &str) -> Option<crate::ports::PyValue> {
    use crate::ports::PyValue;
    match value {
        PyValue::Int(number) if token == "-" => {
            let text = number.decimal_unlimited();
            let (negative, digits) = match text.strip_prefix('-') {
                Some(digits) => (false, digits),
                None => (true, text.as_str()),
            };
            pyvalue::PyInt::from_decimal(negative, digits).map(PyValue::Int)
        }
        PyValue::Float(number) if token == "-" => Some(PyValue::Float(-number)),
        PyValue::Int(_) | PyValue::Float(_) => Some(value.clone()),
        _ => None,
    }
}

/// The dependencies of one scalar record (py 3705): the raw tuple (None: not a tuple).
fn _value_dependencies(
    records: &_CompiledRecords,
    plain: &pietto_project_base::_project::project_compiled_schema::Records,
    record: &Record,
) -> _Compiled<Option<Vec<Value>>> {
    use pietto_project_base::_project::project_compiled_schema::{
        COLLECT_OPERATOR, scalar_read_port, unnest_field_source,
    };
    let kind = record.address.kind.as_str();
    let raw = |value: &Value| value.tuple().map(<[Value]>::to_vec);
    let address = |value: &Address| Value::Address(value.clone());
    if kind == "field" {
        return Ok(Some(
            unnest_field_source(plain, record)?
                .iter()
                .map(address)
                .collect(),
        ));
    }
    if kind == "operation"
        && record
            .get("operator")?
            .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
    {
        // A Collect reads its let's whole terminal result unit (S09).
        if _truthy(record.get("operands")?) {
            return _compiled_fail("COMPILED_BLOCK_READ");
        }
        let operation = Value::Address(record.address.clone());
        return Ok(Some(
            compiled_collected_ports(records, &operation)?
                .iter()
                .map(address)
                .collect(),
        ));
    }
    if kind == "operation" && record.get("operator")?.is_pair("scalar", "scalar") {
        // A scalar read reads the one producer output its block use names.
        let port = scalar_read_port(plain, &Value::Address(record.address.clone()))?;
        return match port {
            Some(port) if !_truthy(record.get("operands")?) => Ok(Some(vec![Value::Address(port)])),
            _ => _compiled_fail("COMPILED_BLOCK_READ"),
        };
    }
    match kind {
        "operation" => return Ok(raw(record.get("operands")?)),
        "aggregate_value" => return Ok(raw(record.get("arguments")?)),
        "set_value" => return Ok(raw(record.get("inputs")?)),
        _ => {}
    }
    if kind == "join_value"
        || kind == "port"
            && record.get("owner")?.kind()? == "join"
            && record.get("source")?.kind()? == "port"
    {
        let join = _compiled_at_value(records, record.get("owner")?)?;
        let mut children = vec![
            record
                .get(if kind == "join_value" {
                    "input"
                } else {
                    "source"
                })?
                .clone(),
        ];
        for equality in _compiled_tuple(join.get("equalities")?)? {
            let equality = _compiled_at_value(records, equality)?;
            children.push(equality.get("left")?.clone());
            children.push(equality.get("right")?.clone());
        }
        let predicate = join.get("predicate")?;
        if !predicate.is_none() {
            children.push(predicate.clone());
        }
        return Ok(Some(children));
    }
    if kind == "window_value" {
        let spec = _compiled_at_value(records, record.get("specification")?)?;
        let mut children = _compiled_tuple(record.get("inputs")?)?.to_vec();
        for argument in _compiled_tuple(record.get("arguments")?)? {
            let [_, read] = _compiled_tuple(argument)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if read.kind()? != "null_literal" {
                children.push(read.clone());
            }
        }
        children.extend(_compiled_tuple(spec.get("partition")?)?.iter().cloned());
        for item in _compiled_tuple(spec.get("ordering")?)? {
            let [read, _, _] = _compiled_tuple(item)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            children.push(read.clone());
        }
        return Ok(Some(children));
    }
    Ok(Some(match kind {
        "port" => vec![record.get("source")?.clone()],
        "read" => vec![record.get("port")?.clone()],
        _ => Vec::new(),
    }))
}

/// `_value_dependencies` checked (py 3790): each a scalar record's address; None when not.
fn _value_children(
    records: &_CompiledRecords,
    plain: &pietto_project_base::_project::project_compiled_schema::Records,
    record: &Record,
) -> _Compiled<Option<Vec<Arc<Address>>>> {
    let Some(children) = _value_dependencies(records, plain, record)? else {
        return Ok(None);
    };
    Ok(children
        .iter()
        .map(|child| {
            child
                .address()
                .and_then(|address| records.get_key_value(address))
                .filter(|(address, _)| _SCALAR_KINDS.contains(&address.kind.as_str()))
                .map(|(address, _)| Arc::clone(address))
        })
        .collect())
}

/// py: `_project/project_completed_semantics.py:3575`. Derive resolved scalar inputs without
/// calling any source elaborator. `parameters` is None for the unbound template; a binding
/// re-derives every fact from its exact values. (`type(root)`/`type(values)` checks are the
/// signature's types.)
pub fn derive_compiled_semantics(
    port: &dyn crate::ports::CompletionPort,
    root: &Arc<crate::_project::model::CompiledProjectInput>,
    values: &[crate::ports::PyValue],
    parameters: Option<&[crate::ports::PyValue]>,
) -> _Compiled<Arc<CompiledCompletedSemanticResult>> {
    #[cfg(feature = "forge-hooks")]
    let _caller = crate::_project::forge_hooks::frame(
        "project_completed_semantics.derive_compiled_semantics",
    );
    use crate::_project::model::ProjectRowFieldNullability;
    use crate::ports::{PyValue, Realization};
    use pietto_project_base::_project::project_compiled_schema::{
        COLLECT_OPERATOR, selected_records,
    };
    use pietto_semantic::semantic::expressions::{
        resolved_binary_value_type, resolved_like_value_type, resolved_literal_value_type,
        resolved_unary_value_type,
    };
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
    use std::collections::{HashMap, HashSet};

    root.verify()?;
    let records = &root.records;
    let plain = _plain_records(records);
    let query = _compiled_at(records, &root.description.query)?;
    let executable = selected_records(&plain, query)?;
    let slots: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "slot")
        .collect();
    // shortcut: a non-str family (the description check admits none) reads as "".
    let family = match _compiled_at(records, &Address::new("target", 0))?.get("family")? {
        Value::Str(family) => family.as_str(),
        _ => "",
    };
    let spread_cell = _spread_cell(port, records, query, family)?;
    let (unique_operations, unique_reads) = mysql_unique_expression_sites(family, records)?;
    if family == "mysql"
        && (!port.mysql_compiled_typed_cells(records, query)? || !unique_operations)
    {
        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
    }
    let ranked = _ranked_values(port, records, query, family)?;
    let single_inputs = single_input_values(records)?;
    let (mysql_checked, mysql_sums, mysql_remainders, mut mysql_floats) = if family == "mysql" {
        port.mysql_compiled_cells(records, query)?
    } else {
        Default::default()
    };
    if family == "mysql" {
        mysql_floats.extend(port.mysql_compiled_float_statement(records, query)?);
        mysql_floats.extend(port.mysql_compiled_float_join_statement(records, query)?);
    }
    let mysql_s03 = if family == "mysql" {
        port.mysql_s03_compiled(records, query)?
    } else {
        Default::default()
    };
    if values.len() != slots.len() {
        return _compiled_fail("COMPILED_BINDING_SLOTS");
    }
    let mut replacements: HashMap<Value, PyValue> = HashMap::new();
    for (slot, value) in slots.iter().zip(values) {
        let valid = match slot.get("tag")? {
            Value::Str(tag) => port.value_valid(tag, value, family),
            _ => false,
        };
        if !valid {
            return _compiled_fail("COMPILED_BINDING_VALUE");
        }
        replacements.insert(slot.get("literal")?.clone(), value.clone());
    }
    let (_declared_parameters, bound) =
        _compiled_parameter_values(port, records, parameters, family)?;
    // A header parameter read as a window offset, bucket count or position.
    let mut counts: HashMap<Address, String> = HashMap::new();
    for r in records
        .values()
        .filter(|r| r.address.kind == "window_value")
    {
        for argument in _compiled_tuple(r.get("arguments")?)? {
            let [role, address] = _compiled_tuple(argument)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if let Value::Str(role) = role
                && port.window_count_roles().contains(&role.as_str())
                && address.kind()? == "parameter_read"
            {
                counts.insert(_compiled_address(address)?.clone(), role.clone());
            }
        }
    }
    let mut facts: HashMap<Address, Arc<CompiledScalarFact>> = HashMap::new();
    let mut active: HashSet<Address> = HashSet::new();
    let mut null_parents: HashMap<Address, Vec<(Arc<Record>, usize)>> = HashMap::new();
    for record in records.values().filter(|r| r.address.kind == "operation") {
        for (position, operand) in _compiled_tuple(record.get("operands")?)?.iter().enumerate() {
            if operand.kind()? == "null_literal" {
                null_parents
                    .entry(_compiled_address(operand)?.clone())
                    .or_default()
                    .push((Arc::clone(record), position));
            }
        }
    }

    for address in records.keys() {
        if !_SCALAR_KINDS.contains(&address.kind.as_str()) || address.kind == "null_literal" {
            // A contextual NULL has no leaf type. Its retained parent edge supplies the only
            // admitted local constraint after the non-NULL siblings exist.
            continue;
        }
        let mut pending: Vec<(Arc<Address>, bool)> = vec![(Arc::clone(address), false)];
        while let Some((r, returning)) = pending.pop() {
            if facts.contains_key(&*r) {
                continue;
            }
            let record = _compiled_at(records, &r)?;
            if !returning {
                if active.contains(&*r) {
                    return _compiled_fail("COMPILED_VALUE_CYCLE");
                }
                active.insert((*r).clone());
                pending.push((Arc::clone(&r), true));
                let Some(mut children) = _value_children(records, &plain, record)? else {
                    return _compiled_fail("COMPILED_VALUE_DEPENDENCY");
                };
                children.sort_by_key(|child| child.kind == "null_literal");
                pending.extend(children.into_iter().rev().map(|child| (child, false)));
                continue;
            }
            active.remove(&*r);
            let kind = record.address.kind.as_str();
            let get = move |name: &str| record.get(name);
            let mut value = PyValue::None;
            let mut operator: Option<(String, String)> = None;
            let operands = _value_children(records, &plain, record)?.unwrap_or_default();
            let physical_required = executable.contains(&*r);
            let mut origin = String::from("unsupported");
            let mut type_parameters: Option<(i64, i64)> = None;
            let mut introduction: Option<Arc<Address>> = None;
            let mut nulling: Vec<Arc<Address>> = Vec::new();
            let mut nested = None;
            let typed;
            let mut realized: Option<Arc<Realization>>;
            let operand_fact = |position: usize| -> _Compiled<&Arc<CompiledScalarFact>> {
                _fact(
                    &facts,
                    operands
                        .get(position)
                        .ok_or(SchemaError::Python("IndexError"))?,
                )
            };
            if kind == "field" {
                origin = "field".to_owned();
                type_parameters = _decimal_pair(get("decimal")?);
                typed = _declared(get("logical")?)?;
                if !operands.is_empty() {
                    let child = operand_fact(0)?;
                    if *child.value_type != *typed
                        || child.nested.is_some()
                        || child.parameters != type_parameters
                    {
                        return _compiled_fail("COMPILED_UNNEST_FIELD");
                    }
                    realized = if physical_required {
                        child.realization.clone()
                    } else {
                        None
                    };
                    if physical_required {
                        let described = _json_loads(get("physical")?)?;
                        let same = match &realized {
                            None => false,
                            Some(realized) => {
                                _canonical(&described)? == _canonical(&_realization_json(realized))?
                            }
                        };
                        if !same {
                            return _compiled_fail("COMPILED_UNNEST_FIELD");
                        }
                    }
                } else if physical_required {
                    let described = _json_loads(get("physical")?)?;
                    realized = port.source_realization(&Arc::new(_described_realization(
                        &typed.resolved_type.name,
                        &described,
                        None,
                    )?));
                    if realized.is_none() {
                        return _compiled_fail("COMPILED_FIELD_DOMAIN");
                    }
                } else {
                    realized = None;
                }
            } else if kind == "literal" {
                origin = "literal".to_owned();
                let Value::Scalar(original) = get("value")? else {
                    return _compiled_fail("COMPILED_LITERAL");
                };
                value = replacements
                    .get(&Value::Address((*r).clone()))
                    .cloned()
                    .unwrap_or_else(|| _scalar_value(original));
                if !port.value_valid(&original.tag, &value, family) {
                    return _compiled_fail("COMPILED_BINDING_VALUE");
                }
                typed = resolved_literal_value_type(&_literal_value(&value));
                realized = if physical_required {
                    let described = port.literal_representation(&original.tag, &value, family)?;
                    let proven = (original.tag == "Int")
                        .then(|| _int64(&value))
                        .flatten()
                        .map(|n| (n, n));
                    Some(Arc::new(_described_realization(
                        &original.tag,
                        &described,
                        proven,
                    )?))
                } else {
                    None
                };
            } else if kind == "parameter_read" {
                origin = "parameter".to_owned();
                let declaration = _compiled_at_value(records, get("parameter")?)?;
                let nullable = _truthy(declaration.get("nullable")?);
                let tag = _compiled_str(declaration.get("tag")?)?;
                typed = _value_type(
                    tag,
                    TypeKind::Builtin,
                    if nullable {
                        EffectiveNullability::Nullable
                    } else {
                        EffectiveNullability::NonNull
                    },
                );
                let bound_value = || match &bound {
                    None => Ok(PyValue::None),
                    Some(bound) => bound
                        .get(&declaration.address)
                        .cloned()
                        .ok_or(SchemaError::Python("KeyError")),
                };
                if !physical_required {
                    realized = None;
                } else if let Some(role) = counts.get(&*r) {
                    if tag != "Int" || nullable {
                        return _compiled_fail("COMPILED_WINDOW_PARAMETER");
                    }
                    realized = port.count_realization(
                        family,
                        role,
                        bound.is_some(),
                        _int64(&bound_value()?),
                    );
                    if realized.is_none() {
                        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
                    }
                } else {
                    realized = Some(port.parameter_realization(
                        family,
                        tag,
                        nullable,
                        bound.is_some(),
                        &bound_value()?,
                        _decimal_pair(declaration.get("decimal")?),
                    )?);
                }
            } else if kind == "null_literal" {
                let site = _compiled_at_value(records, get("site")?)?;
                if !_is_str(site.get("reason")?, "contextual_typed_null") {
                    return _compiled_fail("COMPILED_NULL_CONTEXT");
                }
                // A candidate: a builtin type name or a sibling's value type.
                let mut candidates: Vec<
                    Result<String, Arc<pietto_semantic::semantic::model::ValueType>>,
                > = Vec::new();
                let sibling_type = |sibling: &Value| {
                    sibling
                        .address()
                        .and_then(|address| facts.get(address))
                        .map(|fact| Arc::clone(&fact.value_type))
                };
                for (parent, position) in
                    null_parents.get(&*r).map(Vec::as_slice).unwrap_or_default()
                {
                    let position = *position;
                    let [role, token] = _compiled_tuple(parent.get("operator")?)? else {
                        return Err(SchemaError::Python("ValueError"));
                    };
                    let (role, token) = (
                        if let Value::Str(role) = role {
                            role.as_str()
                        } else {
                            ""
                        },
                        if let Value::Str(token) = token {
                            token.as_str()
                        } else {
                            ""
                        },
                    );
                    let parent_operands = _compiled_tuple(parent.get("operands")?)?;
                    if role == "exists"
                        && token == "exists"
                        && position == 0
                        && parent_operands.len() == 1
                        || role == "conditional" && position == 1
                    {
                        candidates.push(Ok("Bool".to_owned()));
                    } else if role == "conditional" && (position == 0 || position == 2) {
                        let sibling = parent_operands
                            .get(if position == 0 { 2 } else { 0 })
                            .ok_or(SchemaError::Python("IndexError"))?;
                        candidates.extend(sibling_type(sibling).map(Err));
                    } else if role == "between"
                        && parent_operands.len() == 3
                        && matches!(position, 1 | 2)
                        && parent_operands[3 - position].kind()? != "null_literal"
                    {
                        // Only a bound takes its type from the tested value.
                        candidates.extend(sibling_type(&parent_operands[0]).map(Err));
                    } else if role == "binary"
                        && ["+", "-", "*", "/", "%"].contains(&token)
                        && parent_operands.len() == 2
                    {
                        // An arithmetic NULL takes its other operand's type (D-12), the Int its
                        // rendering CASTs to.
                        candidates.extend(sibling_type(&parent_operands[1 - position]).map(Err));
                    } else if (role == "membership" || role == "scalar_call")
                        && (role == "membership" || token == "coalesce" || token == "nullif")
                    {
                        let siblings: Vec<_> = (parent_operands.iter())
                            .filter_map(Value::address)
                            .filter(|address| *address != &*r)
                            .filter_map(|address| facts.get(address))
                            .collect();
                        candidates.extend(null_siblings(role, token, &siblings));
                    } else if role == "relation_membership" && position == 0 {
                        // A bare NULL left value takes the read column's type.
                        for r#use in records.values() {
                            if r#use.address.kind != "expression_block_use"
                                || *r#use.get("operation")?
                                    != Value::Address(parent.address.clone())
                            {
                                continue;
                            }
                            for column in records.values() {
                                if column.address.kind == "port"
                                    && column.get("owner")? == r#use.get("producer")?
                                {
                                    candidates.push(Err(_declared(column.get("logical")?)?));
                                }
                            }
                        }
                    } else if role == "scalar_call"
                        && let Some(signature) =
                            pietto_semantic::semantic::catalog::builtin_signature(
                                token,
                                parent_operands.len() as i64,
                            )
                        && let Some(parameter) = signature.parameter_types.get(position)
                    {
                        candidates.push(Ok(parameter.clone()));
                    }
                }
                let mut resolved = Vec::new();
                for candidate in candidates {
                    let candidate = match candidate {
                        Ok(name) if name == "Int|Decimal" || name == "T" => continue,
                        Ok(name) => {
                            _value_type(&name, TypeKind::Builtin, EffectiveNullability::Nullable)
                        }
                        Err(value_type) => value_type,
                    };
                    if candidate.kind == ValueTypeKind::Known {
                        resolved.push(Arc::clone(&candidate.resolved_type));
                    }
                }
                let Some(first) = resolved.first() else {
                    return _compiled_fail("COMPILED_NULL_CONTEXT");
                };
                if resolved[1..].iter().any(|item| item != first) {
                    return _compiled_fail("COMPILED_NULL_CONTEXT");
                }
                typed = _retyped(first, EffectiveNullability::Nullable);
                origin = "literal".to_owned();
                realized = physical_required.then(|| {
                    let typed_null: crate::ports::RealizationDict = [(
                        "kind".to_owned(),
                        pyvalue::json::Value::Str(pyvalue::PyStr::from("typed_null")),
                    )]
                    .into_iter()
                    .collect();
                    Arc::new(Realization::new(
                        &typed.resolved_type.name,
                        typed_null.clone(),
                        crate::py::BoolOrStr::Bool(true),
                        typed_null,
                        None,
                    ))
                });
            } else if kind == "aggregate_value" {
                origin = "aggregate".to_owned();
                use pietto_semantic::semantic::aggregates::{
                    filtered_aggregate_result_value_type, semantic_aggregate_result_value_type,
                };
                let function = match get("function")? {
                    Value::Str(function) => function.as_str(),
                    _ => return _compiled_fail("COMPILED_AGGREGATE_SIGNATURE"),
                };
                if !port
                    .aggregate_spelling()
                    .iter()
                    .any(|(name, _)| *name == function)
                    || !port.signature_arity(function, operands.len() as i64)
                {
                    return _compiled_fail("COMPILED_AGGREGATE_SIGNATURE");
                }
                let mut reads = false;
                for operand in &operands {
                    if _reads_a_parameter(records, Some(function), operand)? {
                        reads = true;
                        break;
                    }
                }
                if !reads {
                    let raw: Vec<Value> = operands
                        .iter()
                        .map(|o| Value::Address((**o).clone()))
                        .collect();
                    let mut lets: Vec<Value> = _field_operands(port, function, &raw).to_vec();
                    for item in _compiled_tuple(get("order_by")?)? {
                        lets.push(_compiled_at_value(records, item)?.get("value")?.clone());
                    }
                    for item in &lets {
                        if _reads_a_let_value(records, _compiled_address(item)?)? {
                            reads = true;
                            break;
                        }
                    }
                }
                if reads {
                    return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                }
                if function == "count_distinct_tuple" {
                    for position in 1..operands.len() {
                        let item = operand_fact(position)?;
                        if physical_required
                            && port
                                .resolved_argument_problem(
                                    function,
                                    item.address.kind == "read",
                                    item.realization.as_deref(),
                                    family,
                                    false,
                                    false,
                                    false,
                                    false,
                                )
                                .is_some()
                            || semantic_aggregate_result_value_type(
                                "count_distinct",
                                Some(&item.value_type),
                            )
                            .is_none()
                        {
                            // Each field of a distinct-tuple count is one direct read.
                            return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                        }
                    }
                }
                let argument = if operands.is_empty() {
                    None
                } else {
                    Some(Arc::clone(operand_fact(0)?))
                };
                let delimiter = if operands.len() < 2 {
                    None
                } else {
                    Some(Arc::clone(operand_fact(1)?))
                };
                if physical_required && function == "string_agg" {
                    let problem = match (&argument, &delimiter) {
                        (Some(argument), Some(delimiter)) => {
                            port.string_agg_argument_problem(_realization_of(argument)?)
                                .is_some()
                                || port
                                    .string_agg_argument_problem(_realization_of(delimiter)?)
                                    .is_some()
                        }
                        _ => true,
                    };
                    if problem {
                        return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                    }
                }
                if function == "quantile"
                    && delimiter
                        .as_ref()
                        .is_none_or(|d| d.address.kind != "literal")
                {
                    // Its fraction is a literal, never a read.
                    return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                }
                let result = if port.filtered_functions().contains(&function) {
                    let inputs = (0..operands.len())
                        .map(operand_fact)
                        .collect::<_Compiled<Vec<_>>>()?;
                    if physical_required
                        && port
                            .resolved_filtered_problem(
                                function,
                                &inputs
                                    .iter()
                                    .map(|item| {
                                        (item.address.kind.clone(), item.realization.clone())
                                    })
                                    .collect::<Vec<_>>(),
                                family,
                                mysql_s03.contains(&*r),
                                mysql_sums.contains(&*r),
                            )
                            .is_some()
                    {
                        return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                    }
                    filtered_aggregate_result_value_type(
                        function,
                        &inputs
                            .iter()
                            .map(|item| Arc::clone(&item.value_type))
                            .collect::<Vec<_>>(),
                    )
                } else {
                    // Each field of a distinct-tuple count is an argument.
                    let members = if function == "count_distinct_tuple" {
                        operands.len()
                    } else {
                        operands.len().min(1)
                    };
                    for position in 0..members {
                        if !_source_argument(
                            records,
                            function,
                            operand_fact(position)?,
                            single_inputs.contains(&record.address),
                        )? {
                            return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                        }
                    }
                    if physical_required
                        && function != "string_agg"
                        && let Some(argument) = &argument
                        && (!["read", "operation"].contains(&argument.address.kind.as_str())
                            || port
                                .resolved_argument_problem(
                                    function,
                                    argument.address.kind == "read",
                                    argument.realization.as_deref(),
                                    family,
                                    mysql_sums.contains(&*r),
                                    spread_cell.as_ref() == Some(&*r),
                                    ranked.contains(&Value::Address(record.address.clone())),
                                    mysql_s03.contains(&*r),
                                )
                                .is_some())
                    {
                        return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                    }
                    _ordered_value_type(
                        records,
                        record,
                        semantic_aggregate_result_value_type(
                            if function == "count_distinct_tuple" {
                                "count_distinct"
                            } else {
                                function
                            },
                            argument.as_ref().map(|argument| &*argument.value_type),
                        ),
                    )?
                };
                typed = match result {
                    Some(result) if *result == *_declared(get("logical")?)? => result,
                    _ => return _compiled_fail("COMPILED_AGGREGATE_TYPE"),
                };
                realized = if physical_required {
                    let retained = (
                        typed.resolved_type.name.clone(),
                        port.nullability(typed.nullability),
                    );
                    match port.result_realization(
                        family,
                        function,
                        argument
                            .as_ref()
                            .and_then(|argument| argument.realization.as_deref()),
                        &retained,
                        false,
                    ) {
                        (Some(realized), None) => Some(realized),
                        _ => return _compiled_fail("COMPILED_AGGREGATE_DOMAIN"),
                    }
                } else {
                    None
                };
            } else if kind == "join_value"
                || kind == "port"
                    && get("owner")?.kind()? == "join"
                    && get("source")?.kind()? == "port"
            {
                let join = _compiled_at_value(records, get("owner")?)?;
                let join_kind = _compiled_str(join.get("kind")?)?;
                let (incoming, r#use, input_port) = if kind == "join_value" {
                    let read = _compiled_at_value(records, get("input")?)?;
                    let incoming = Arc::clone(_fact(&facts, &read.address)?);
                    (
                        incoming,
                        _compiled_at_value(records, read.get("use")?)?,
                        read.get("port")?.clone(),
                    )
                } else {
                    let uses = _compiled_tuple(join.get("inputs")?)?
                        .iter()
                        .map(|address| _compiled_at_value(records, address))
                        .collect::<_Compiled<Vec<_>>>()?;
                    let taken = if join_kind == "semi" || join_kind == "anti" {
                        uses.len().min(1)
                    } else {
                        uses.len()
                    };
                    let mut pairs = Vec::new();
                    for r#use in &uses[..taken] {
                        for item in _compiled_tuple(r#use.get("ports")?)? {
                            pairs.push((*r#use, item));
                        }
                    }
                    let (r#use, input_port) = match get("ordinal")? {
                        Value::Int(ordinal)
                            if (0..pairs.len() as i64).contains(ordinal)
                                && pairs[*ordinal as usize].1 == get("source")? =>
                        {
                            pairs[*ordinal as usize]
                        }
                        _ => return _compiled_fail("COMPILED_HIDDEN_JOIN_PORT"),
                    };
                    let incoming = Arc::clone(_fact(&facts, _compiled_address(input_port)?)?);
                    if incoming.nested.is_none() {
                        return _compiled_fail("COMPILED_HIDDEN_JOIN_PORT");
                    }
                    value = incoming.value.clone();
                    (incoming, r#use, input_port.clone())
                };
                let rejections = port.compiled_join_rejections(records, join)?;
                let rejected = input_port.address().is_some_and(|input_port| {
                    rejections.contains(&(r#use.address.clone(), input_port.clone()))
                });
                let ordinal = r#use.get("ordinal")?;
                let preserve =
                    *ordinal == Value::Int(0) && r#use.get("producer")?.kind()? == "join";
                introduction = if preserve {
                    incoming.introduction.clone()
                } else {
                    Some(Arc::new(r#use.address.clone()))
                };
                nulling = if preserve {
                    incoming.nulling.clone()
                } else {
                    Vec::new()
                };
                if join_kind == "full"
                    || join_kind == "left" && *ordinal == Value::Int(1)
                    || join_kind == "right" && *ordinal == Value::Int(0)
                {
                    nulling.push(Arc::new(join.address.clone()));
                }
                let join_kind_enum = pietto_ast::ast_nodes::AuthoredJoinKind::from_value(join_kind)
                    .ok_or(SchemaError::Python("ValueError"))?;
                let incoming_nullability = ProjectRowFieldNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == incoming.value_type.nullability.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                let resolved =
                    crate::_project::project_current_joins::resolved_join_field_nullability(
                        join_kind_enum,
                        incoming_nullability,
                        !nulling.is_empty(),
                        rejected,
                    );
                let nullable = EffectiveNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == resolved.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                origin = incoming.origin.clone();
                type_parameters = incoming.parameters;
                typed = _retyped(&incoming.value_type.resolved_type, nullable);
                if incoming.nested.is_some() {
                    if !get("logical")?.is_pair("collection", nullable.value()) {
                        return _compiled_fail("COMPILED_JOIN_NULLABILITY");
                    }
                    nested = incoming.nested.clone();
                    realized = None;
                } else if *typed != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_JOIN_NULLABILITY");
                } else if physical_required {
                    realized = match port.resolved_port_realization(
                        &typed.resolved_type.name,
                        &port.nullability(nullable),
                        incoming.realization.as_deref(),
                        true,
                        rejected,
                    ) {
                        (Some(realized), None) => Some(realized),
                        _ => return _compiled_fail("COMPILED_JOIN_DOMAIN"),
                    };
                } else {
                    realized = None;
                }
            } else if kind == "set_value" {
                use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
                let operation = _compiled_at_value(records, get("owner")?)?;
                let inputs = (0..operands.len())
                    .map(operand_fact)
                    .collect::<_Compiled<Vec<_>>>()?;
                let first = *inputs.first().ok_or(SchemaError::Python("IndexError"))?;
                if inputs.iter().any(|item| {
                    item.value_type.resolved_type != first.value_type.resolved_type
                        || item.parameters != first.parameters
                }) {
                    return _compiled_fail("COMPILED_SET_TYPE");
                }
                type_parameters = first.parameters;
                let set_kind = SetOperationKind::from_value(_compiled_str(operation.get("kind")?)?)
                    .ok_or(SchemaError::Python("ValueError"))?;
                let quantifier = SetOperationQuantifier::from_value(_compiled_str(
                    operation.get("quantifier")?,
                )?)
                .ok_or(SchemaError::Python("ValueError"))?;
                let states = inputs
                    .iter()
                    .map(|item| {
                        ProjectRowFieldNullability::ALL
                            .iter()
                            .copied()
                            .find(|state| state.value() == item.value_type.nullability.value())
                            .ok_or(SchemaError::Python("ValueError"))
                    })
                    .collect::<_Compiled<Vec<_>>>()?;
                let nullable = crate::_project::project_set_operations::resolved_set_nullability(
                    set_kind, &states,
                );
                let nullable = EffectiveNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == nullable.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                typed = _retyped(&first.value_type.resolved_type, nullable);
                if *typed != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_SET_NULLABILITY");
                }
                let reasons: Vec<_> = inputs
                    .iter()
                    .map(|item| {
                        crate::_project::project_row_equivalence::resolved_builtin_equivalence_reason(
                            &item.value_type.resolved_type.name,
                        )
                    })
                    .collect();
                realized = if physical_required {
                    match port.resolved_column_realization(
                        set_kind,
                        quantifier,
                        &port.nullability(typed.nullability),
                        &inputs
                            .iter()
                            .map(|item| item.realization.clone())
                            .collect::<Vec<_>>(),
                        &reasons,
                    ) {
                        (Some(realized), None) => Some(realized),
                        _ => return _compiled_fail("COMPILED_SET_DOMAIN"),
                    }
                } else {
                    None
                };
            } else if kind == "window_value" {
                origin = "window".to_owned();
                let function = _compiled_str(get("function")?)?;
                let arguments = get("arguments")?;
                let r#static = port.resolved_arguments(function, arguments, records, family)?;
                let mut value_reads = Vec::new();
                for argument in _compiled_tuple(arguments)? {
                    if let [role, read] = _compiled_tuple(argument)?
                        && _is_str(role, "value")
                    {
                        value_reads.push(read);
                    }
                }
                for read in &value_reads {
                    if _reads_a_let_value(records, _compiled_address(read)?)? {
                        // A window's value is a field (an alias `let:` reads as one).
                        return _compiled_fail("COMPILED_WINDOW_ARGUMENT");
                    }
                }
                let argument = match value_reads.first() {
                    Some(read) => Some(Arc::clone(_fact(&facts, _compiled_address(read)?)?)),
                    None => None,
                };
                typed = port.resolved_result_type(
                    function,
                    argument.as_ref().map(|argument| &*argument.value_type),
                    &r#static,
                )?;
                type_parameters = argument.as_ref().and_then(|argument| argument.parameters);
                if *typed != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_WINDOW_TYPE");
                }
                let retained = (
                    typed.resolved_type.name.clone(),
                    port.nullability(typed.nullability),
                );
                realized = if !physical_required {
                    None
                } else {
                    let result = match &argument {
                        Some(argument)
                            if !port.window_aggregate_functions().contains(&function) =>
                        {
                            let default = _window_default(
                                port,
                                &r#static,
                                &typed.resolved_type.name,
                                family,
                            )?;
                            // A parameter value is its carrier anchor: MySQL reads a SIGNED
                            // anchor like a literal's.
                            let argument_origin = if value_reads[0].kind()? == "parameter_read" {
                                let physical = port
                                    .physical(family, &argument.value_type.resolved_type.name)
                                    .ok_or(SchemaError::Python("KeyError"))?;
                                if physical == "my_signed_int" {
                                    "literal"
                                } else {
                                    "unsupported"
                                }
                            } else {
                                match argument.origin.as_str() {
                                    // The relation read computes it (a held parameter too).
                                    "unsupported" | "parameter" => "computed",
                                    origin => origin,
                                }
                            };
                            port.resolved_value_result(
                                family,
                                _realization_of(argument)?,
                                argument_origin,
                                default.as_deref(),
                                &retained,
                            )
                        }
                        _ => {
                            // An aggregate over a window keeps R13's argument law.
                            match port.aggregate_argument_problem(
                                family,
                                function,
                                argument.as_ref(),
                            ) {
                                Some(problem) => (None, Some(problem)),
                                None => port.project_sql_emission_windows_result_realization(
                                    family,
                                    function,
                                    argument.as_ref(),
                                    &retained,
                                ),
                            }
                        }
                    };
                    match result {
                        (Some(realized), None) => Some(realized),
                        _ => return _compiled_fail("COMPILED_WINDOW_DOMAIN"),
                    }
                };
            } else if kind == "operation"
                && get("operator")?.is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
            {
                // A nested value: no scalar realization, so every scalar reader of it fails
                // closed (Phase71 S09).
                if !get("logical")?.is_pair("collection", "non_null") {
                    return _compiled_fail("COMPILED_COLLECT_LOGICAL");
                }
                origin = "collect".to_owned();
                operator = Some((COLLECT_OPERATOR.0.to_owned(), COLLECT_OPERATOR.1.to_owned()));
                let children = (0..operands.len())
                    .map(|position| operand_fact(position).map(Arc::clone))
                    .collect::<_Compiled<Vec<_>>>()?;
                nested = Some(_compiled_nested_type(
                    records,
                    &Value::Address(record.address.clone()),
                    &children,
                )?);
                typed = compiled_nested_value();
                realized = None;
            } else if kind == "operation"
                && match get("operator")? {
                    Value::Tuple(items) => _is_str(
                        items.first().ok_or(SchemaError::Python("IndexError"))?,
                        "list",
                    ),
                    Value::Str(_) => false,
                    _ => return Err(SchemaError::Python("TypeError")),
                }
            {
                // A list operation (S06) over its row's collected field: `len` and `sum` an Int,
                // `any` a Bool, NULL exactly when the container may be missing; a sum adds Int
                // elements and the tests are Bool.
                let pair = _compiled_tuple(get("operator")?)?;
                let token = match pair.get(1).ok_or(SchemaError::Python("IndexError"))? {
                    Value::Str(token) => token.as_str(),
                    _ => "",
                };
                let read = operand_fact(0)?;
                if read.nested.is_none() || !["len", "sum", "any"].contains(&token) {
                    return _compiled_fail("COMPILED_LIST_READ");
                }
                let parts = (1..operands.len())
                    .map(|position| {
                        operand_fact(position)
                            .map(|fact| fact.value_type.resolved_type.name.clone())
                    })
                    .collect::<_Compiled<Vec<_>>>()?;
                let wanted: &[&str] = match token {
                    "len" => &[],
                    "any" => &["Bool"],
                    _ if parts.len() == 1 => &["Int"],
                    _ => &["Int", "Bool"],
                };
                if parts != wanted {
                    return _compiled_fail("COMPILED_OPERATOR_TYPE");
                }
                origin = "list".to_owned();
                operator = Some(("list".to_owned(), token.to_owned()));
                let container = read.value_type.nullability;
                typed = _value_type(
                    if token == "any" { "Bool" } else { "Int" },
                    TypeKind::Builtin,
                    container,
                );
                if *typed != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_OPERATOR_TYPE");
                }
                let nullable = port.nullability(container);
                realized = if token == "any" {
                    Some(port._bool(family, &nullable))
                } else {
                    let storage: crate::ports::RealizationDict = [(
                        "kind".to_owned(),
                        pyvalue::json::Value::Str(pyvalue::PyStr::from("pg_int8")),
                    )]
                    .into_iter()
                    .collect();
                    let (low, high) = port.signed64();
                    port._checked_int(
                        Some(&storage),
                        if token == "len" { 0 } else { low },
                        high,
                        nullable,
                    )
                };
                if family != "postgres" || realized.is_none() {
                    return _compiled_fail("COMPILED_LIST_DOMAIN");
                }
            } else if kind == "port" || kind == "read" {
                let first = Arc::clone(operand_fact(0)?);
                origin = first.origin.clone();
                value = first.value.clone();
                type_parameters = first.parameters;
                introduction = first.introduction.clone();
                nulling = first.nulling.clone();
                if kind == "port" && get("owner")?.kind()? == "aggregate" {
                    origin = "aggregate".to_owned();
                }
                let mut read_type = Arc::clone(&first.value_type);
                realized = first.realization.clone();
                nested = first.nested.clone();
                if kind == "port"
                    && if nested.is_some() {
                        !get("logical")?.is_pair("collection", read_type.nullability.value())
                    } else {
                        *_declared(get("logical")?)? != *read_type
                    }
                {
                    return _compiled_fail("COMPILED_PORT_TYPE");
                }
                if kind == "read" && _is_str(get("role")?, "capture") {
                    (read_type, realized) = _captured(&plain, &r, read_type, realized)?;
                }
                typed = read_type;
            } else {
                let [role, token] = get("operator")?.tuple().unwrap_or_default() else {
                    return _compiled_fail("COMPILED_OPERATOR");
                };
                operator = Some((
                    if let Value::Str(role) = role {
                        role.clone()
                    } else {
                        String::new()
                    },
                    if let Value::Str(token) = token {
                        token.clone()
                    } else {
                        String::new()
                    },
                ));
                let (role, token) = operator
                    .as_ref()
                    .map(|(role, token)| (role.as_str(), token.as_str()))
                    .unwrap_or_default();
                let input_facts = (0..operands.len())
                    .map(|position| operand_fact(position).map(Arc::clone))
                    .collect::<_Compiled<Vec<_>>>()?;
                let civil = civil_literals(role, token, &input_facts.iter().collect::<Vec<_>>());
                let arguments: Vec<_> = (input_facts.iter().zip(&civil))
                    .map(|(fact, civil)| match civil {
                        Some(tag) => {
                            _value_type(tag, TypeKind::Builtin, fact.value_type.nullability)
                        }
                        None => Arc::clone(&fact.value_type),
                    })
                    .collect();
                let comparison =
                    |left: &pietto_semantic::semantic::model::ValueType,
                     right: &pietto_semantic::semantic::model::ValueType| {
                        _comparison_value_type(left, right)
                    };
                let mut error: Option<String> = None;
                let bool_type = |nullability| _value_type("Bool", TypeKind::Builtin, nullability);
                let n = arguments.len();
                let result: Arc<pietto_semantic::semantic::model::ValueType>;
                if (role == "unary" || role == "not")
                    && ["+", "-", "not"].contains(&token)
                    && n == 1
                {
                    let (unary, problem) = resolved_unary_value_type(token, &arguments[0]);
                    (result, error) = (unary, problem.map(str::to_owned));
                    origin = input_facts[0].origin.clone();
                    if origin != "literal" {
                        origin = "unsupported".to_owned();
                    }
                } else if role == "binary"
                    && ["+", "-", "*", "/", "%", "and", "or"].contains(&token)
                    && n == 2
                {
                    let (binary, problem) =
                        resolved_binary_value_type(token, &arguments[0], &arguments[1], true);
                    error = problem;
                    let kinds: Vec<&str> =
                        operands.iter().map(|child| child.kind.as_str()).collect();
                    result = _null_arithmetic_type(token, &binary, &kinds);
                } else if role == "comparison"
                    && ["==", "!=", "<", "<=", ">", ">=", "like", "not like"].contains(&token)
                    && n == 2
                {
                    let (compared, problem) = if token == "like" || token == "not like" {
                        resolved_like_value_type(&arguments[0], &arguments[1])
                    } else {
                        comparison(&arguments[0], &arguments[1])
                    };
                    (result, error) = (compared, problem.map(str::to_owned));
                } else if role == "null_test"
                    && (token == "is_null" || token == "is_not_null")
                    && n == 1
                {
                    result = bool_type(EffectiveNullability::NonNull);
                } else if role == "between" && n == 3 {
                    error = arguments[1..]
                        .iter()
                        .map(|bound| comparison(&arguments[0], bound).1)
                        .find_map(|problem| problem.map(str::to_owned));
                    result = bool_type(EffectiveNullability::Unknown);
                } else if role == "conditional" && n == 3 {
                    let branches = (&arguments[0], &arguments[2]);
                    if !(arguments[1].resolved_type.name == "Bool"
                        && branches.0.resolved_type == branches.1.resolved_type)
                    {
                        error = Some("conditional operands".to_owned());
                    }
                    result = _retyped(
                        &branches.0.resolved_type,
                        _widest([branches.0.nullability, branches.1.nullability])?,
                    );
                } else if role == "membership" && n > 0 {
                    if !arguments
                        .iter()
                        .all(|item| item.resolved_type == arguments[0].resolved_type)
                    {
                        error = Some("membership operands".to_owned());
                    }
                    result = bool_type(if n == 1 {
                        EffectiveNullability::NonNull
                    } else {
                        _widest(arguments.iter().map(|item| item.nullability))?
                    });
                } else if role == "exists"
                    && token == "exists"
                    && (n == 0 || n == 1 && arguments[0].resolved_type.name == "Bool")
                {
                    // An existence read of one whole producer block is never NULL.
                    result = bool_type(EffectiveNullability::NonNull);
                } else if role == "scalar" && token == "scalar" && n == 1 {
                    // A scalar read is its column's type; no row reads NULL.
                    result = _retyped(&arguments[0].resolved_type, EffectiveNullability::Nullable);
                } else if role == "relation_membership"
                    && (token == "in" || token == "not_in")
                    && n == 1
                {
                    // Three-valued membership in a whole producer block's one column is
                    // conservatively nullable.
                    result = bool_type(EffectiveNullability::Nullable);
                } else if role == "cast"
                    && (token == "int_to_float" || token == "int_to_text")
                    && n == 1
                {
                    if arguments[0].resolved_type.name != "Int" {
                        error = Some("cast operand".to_owned());
                    }
                    result = _value_type(
                        if token == "int_to_float" {
                            "Float"
                        } else {
                            "Text"
                        },
                        TypeKind::Builtin,
                        arguments[0].nullability,
                    );
                } else if role == "scalar_call" {
                    (result, error) = _scalar_call_type(token, &arguments)?;
                } else {
                    return _compiled_fail("COMPILED_OPERATOR");
                }
                if error.is_some() || *result != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_OPERATOR_TYPE");
                }
                typed = result;
                if role == "unary"
                    && let Some(signed) = _signed(&input_facts[0].value, token)
                {
                    value = signed;
                }
                realized = if !physical_required {
                    None
                } else {
                    let inputs = (input_facts.iter().zip(&civil))
                        .map(|(item, civil)| match civil {
                            Some(tag) => port.parameter_realization(
                                family,
                                tag,
                                false,
                                false,
                                &PyValue::None,
                                None,
                            ),
                            None => item.require_realization(),
                        })
                        .collect::<_Compiled<Vec<_>>>()?;
                    let nullable = port.nullability(typed.nullability);
                    let tag = typed.resolved_type.name.as_str();
                    let reads_rows = || -> _Compiled<bool> {
                        for child in &operands {
                            if !_compiled_reads_row(records, child)? {
                                return Ok(false);
                            }
                        }
                        Ok(true)
                    };
                    let resolved: crate::ports::RowResolved = if role == "scalar_call" {
                        let static_values: Vec<Option<(String, PyValue)>> = input_facts
                            .iter()
                            .map(|fact| {
                                (fact.origin == "literal"
                                    && matches!(fact.value, PyValue::Int(_) | PyValue::Str(_)))
                                .then(|| {
                                    (
                                        fact.value_type.resolved_type.name.clone(),
                                        fact.value.clone(),
                                    )
                                })
                            })
                            .collect();
                        let rows_both_sides = reads_rows()?;
                        let float_cell = if family == "mysql" && token == "same_value" {
                            _compiled_float_cell(port, records, &r)?
                        } else {
                            None
                        };
                        let resolved = port.resolved_scalar_call_realization(
                            family,
                            token,
                            tag,
                            &nullable,
                            &inputs,
                            Some(static_values.as_slice()),
                            rows_both_sides,
                            float_cell.as_ref(),
                            compiled_repeatable_operands(records, token, tag, &operands)?,
                            mysql_checked.contains(&*r),
                        );
                        if token == "same_value"
                            && _compiled_in_on(records, &r)?
                            && _compiled_nullsafe_cell(port, records, &r)?.is_none()
                        {
                            // A JOIN `on` `same_value` emits only in a cell.
                            Err(("PIE-B1003", "join_on_expression_not_admitted"))
                        } else {
                            resolved
                        }
                    } else if role == "conditional" {
                        port.resolved_conditional_realization(family, tag, &nullable, &inputs)
                    } else if role == "membership" {
                        let mut pair = _compiled_reads_row(records, &operands[0])?;
                        if pair {
                            pair = false;
                            for child in &operands[1..] {
                                if _compiled_reads_row(records, child)? {
                                    pair = true;
                                    break;
                                }
                            }
                        }
                        port.resolved_membership_realization(family, tag, &nullable, &inputs, pair)
                    } else if role == "cast" {
                        port.resolved_cast_realization(family, tag, &nullable, &inputs[0])
                    } else if role == "between" {
                        port.resolved_between_realization(family, tag, &nullable, &inputs)
                    } else if (role == "unary" || role == "not") && token == "not" {
                        Ok(port._bool(family, &nullable))
                    } else if role == "binary" {
                        let mut origins = Vec::new();
                        for item in &input_facts {
                            let name = item.value_type.resolved_type.name.as_str();
                            let computed = matches!(family, "postgres" | "mysql")
                                && ["read", "port", "operation"]
                                    .contains(&item.address.kind.as_str())
                                && item.realization.is_some();
                            let decimal = |realization: &Arc<Realization>| {
                                port._decimal_parameters(family, realization).is_some()
                            };
                            let bounded = |realization: &Arc<Realization>| {
                                port.proven_int_bounds(realization).is_some()
                            };
                            origins.push(
                                if name == "Decimal"
                                    && (item.origin == "field"
                                        || computed
                                            && item.realization.as_ref().is_some_and(decimal))
                                {
                                    Some("decimal")
                                } else if name == "Decimal" && item.origin == "parameter" {
                                    Some("decimal_parameter")
                                } else if name == "Int"
                                    && item.origin == "literal"
                                    && matches!(item.value, PyValue::Int(_))
                                {
                                    Some("int_literal")
                                } else if name == "Int"
                                    && (item.origin == "field"
                                        || computed
                                            && item.realization.as_ref().is_some_and(bounded))
                                {
                                    Some("int")
                                } else if name == "Int" && item.origin == "parameter" {
                                    Some("int_parameter")
                                } else {
                                    None
                                }
                                .map(str::to_owned),
                            );
                        }
                        let mut floats = Vec::new();
                        for (child, item) in operands.iter().zip(&input_facts) {
                            match item.value {
                                _ if !_compiled_float_literal(records, child)? => break,
                                PyValue::Float(number) if number.is_finite() => floats.push(number),
                                _ => break,
                            }
                        }
                        let float_values = (floats.len() == 2).then(|| (floats[0], floats[1]));
                        port.resolved_binary_realization(
                            family,
                            token,
                            tag,
                            &nullable,
                            &inputs[0],
                            &inputs[1],
                            input_facts.iter().all(|item| item.origin == "field"),
                            Some(origins.as_slice()),
                            float_values.as_ref(),
                            mysql_checked.contains(&*r),
                            mysql_remainders.contains(&*r),
                            mysql_floats.contains(&*r),
                        )
                    } else if role == "comparison" {
                        if token == "like" || token == "not like" {
                            port.resolved_like_realization(
                                family, tag, &nullable, &inputs[0], &inputs[1],
                            )
                        } else {
                            let rows_both_sides = reads_rows()?;
                            let float_cell = if family == "mysql"
                                && (token == "==" || token == "!=")
                                && inputs[0].tag == "Float"
                            {
                                _compiled_float_cell(port, records, &r)?
                            } else {
                                None
                            };
                            port.resolved_comparison_realization(
                                family,
                                tag,
                                &nullable,
                                &inputs[0],
                                &inputs[1],
                                Some(token),
                                rows_both_sides,
                                float_cell.as_ref(),
                            )
                        }
                    } else if role == "null_test" || role == "exists" {
                        Ok(port._bool(family, &crate::py::BoolOrStr::Bool(false)))
                    } else if role == "scalar" {
                        Ok(port.scalar_read_realization(&inputs[0]))
                    } else if role == "relation_membership" {
                        Ok(port._bool(family, &nullable))
                    } else if let Some(signed) = _signed(&input_facts[0].value, token) {
                        value = signed;
                        let described = port.literal_representation(tag, &value, family)?;
                        let proven = (tag == "Int")
                            .then(|| _int64(&value))
                            .flatten()
                            .map(|n| (n, n));
                        Ok(Arc::new(_described_realization(tag, &described, proven)?))
                    } else if tag == "Decimal" && matches!(family, "postgres" | "mysql") {
                        let inner = &inputs[0];
                        if port._decimal_parameters(family, inner).is_none() {
                            return _compiled_fail("COMPILED_UNARY_DOMAIN");
                        }
                        Ok(Arc::new(Realization::new(
                            "Decimal",
                            inner.storage.clone(),
                            nullable.clone(),
                            inner.domain.clone(),
                            None,
                        )))
                    } else if tag == "Float" {
                        port.float_sign(family, &inputs[0], &nullable, mysql_floats.contains(&*r))
                            .ok_or(("", ""))
                    } else {
                        let inner = &inputs[0];
                        let Some((low, high)) =
                            port.proven_int_bounds(inner).filter(|_| tag == "Int")
                        else {
                            return _compiled_fail("COMPILED_UNARY_DOMAIN");
                        };
                        let (low, high) = if token == "-" {
                            (-i128::from(high), -i128::from(low))
                        } else {
                            (i128::from(low), i128::from(high))
                        };
                        port._unary_int(
                            family,
                            inner,
                            low,
                            high,
                            &nullable,
                            mysql_checked.contains(&*r),
                        )
                        .ok_or(("", ""))
                    };
                    match resolved {
                        Ok(realized) => Some(realized),
                        Err(_) => return _compiled_fail("COMPILED_PHYSICAL_DOMAIN"),
                    }
                };
            }
            if !physical_required {
                realized = None;
            }
            facts.insert(
                (*r).clone(),
                Arc::new(CompiledScalarFact {
                    root: Arc::clone(root),
                    address: Arc::clone(&r),
                    value_type: typed,
                    value,
                    operator,
                    operands,
                    realization: realized,
                    origin,
                    parameters: type_parameters,
                    introduction,
                    nulling,
                    nested,
                }),
            );
        }
    }
    let scalar_count = records
        .keys()
        .filter(|address| _SCALAR_KINDS.contains(&address.kind.as_str()))
        .count();
    if facts.len() != scalar_count {
        return _compiled_fail("COMPILED_NULL_CONTEXT");
    }
    for record in records.values() {
        if record.address.kind != "expression_block_use" {
            continue;
        }
        let operation = _compiled_at_value(records, record.get("operation")?)?;
        let role = _compiled_tuple(operation.get("operator")?)?
            .first()
            .ok_or(SchemaError::Python("IndexError"))?;
        if !_is_str(role, "relation_membership") {
            continue;
        }
        // A membership read pairs its left value with its producer's one column under the
        // literal-list type and carrier rules of emission.
        let mut columns = Vec::new();
        for r in records.values() {
            if r.address.kind == "port" && r.get("owner")? == record.get("producer")? {
                columns.push(r.get("source")?);
            }
        }
        let left_address = _compiled_tuple(operation.get("operands")?)?
            .first()
            .ok_or(SchemaError::Python("IndexError"))?;
        let left = _fact(&facts, _compiled_address(left_address)?)?;
        let [column] = columns[..] else {
            return _compiled_fail("COMPILED_OPERATOR_TYPE");
        };
        let column = _fact(&facts, _compiled_address(column)?)?;
        if left.value_type.resolved_type != column.value_type.resolved_type {
            return _compiled_fail("COMPILED_OPERATOR_TYPE");
        }
        if executable.contains(&operation.address) {
            let resolved = port.resolved_membership_realization(
                family,
                "Bool",
                &crate::py::BoolOrStr::Bool(true),
                &[left.require_realization()?, column.require_realization()?],
                false,
            );
            if resolved.is_err()
                || family == "mysql"
                    && _compiled_float_membership(records, record, &left.value_type)?
            {
                return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
            }
        }
    }
    let mut retention = Vec::new();
    for (address, record) in records {
        if address.kind == "row" && !record.get("predicate")?.is_none() {
            retention.push((
                Arc::clone(address),
                crate::_project::project_joined_row_filter::_SQL_ROW_RETENTION_EFFECTS.clone(),
            ));
        }
    }
    let declarations = crate::_project::module_attribution::compiled_declarations(root)?;
    let single_match_requests =
        crate::_project::project_single_match::compiled_requests(root, &declarations)?;
    if !unique_reads {
        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
    }
    Ok(Arc::new(CompiledCompletedSemanticResult {
        root: Arc::clone(root),
        values: values.to_vec(),
        declarations,
        facts: records
            .keys()
            .filter_map(|address| facts.get(&**address).cloned())
            .collect(),
        retention,
        single_match_requests,
        parameters: parameters.map(<[PyValue]>::to_vec),
    }))
}

/// The `(type, problem)` of a scalar call over its arguments' value types (the `scalar_call`
/// typing that `derive_compiled_semantics` and `verify_compiled_semantics` share).
fn _scalar_call_type(
    token: &str,
    arguments: &[Arc<pietto_semantic::semantic::model::ValueType>],
) -> _Compiled<(
    Arc<pietto_semantic::semantic::model::ValueType>,
    Option<String>,
)> {
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind};
    let n = arguments.len();
    let comparison = |left: &pietto_semantic::semantic::model::ValueType,
                      right: &pietto_semantic::semantic::model::ValueType| {
        _comparison_value_type(left, right)
    };
    let bool_type = |nullability| _value_type("Bool", TypeKind::Builtin, nullability);
    let mut error: Option<String> = None;
    let result;
    if token == "now" {
        // The UTC statement snapshot, never None.
        if n > 0 {
            error = Some("scalar call signature".to_owned());
        }
        result = _value_type(
            "Timestamp",
            TypeKind::Builtin,
            EffectiveNullability::NonNull,
        );
    } else if token == "same_value" {
        // NULL-safe equality of `==` operands is never NULL.
        error = if n == 2 {
            comparison(&arguments[0], &arguments[1])
                .1
                .map(str::to_owned)
        } else {
            Some("same_value operands".to_owned())
        };
        result = bool_type(EffectiveNullability::NonNull);
    } else if token == "coalesce" || token == "nullif" {
        let arity = if token == "coalesce" { n >= 2 } else { n == 2 };
        if !(arity
            && arguments
                .iter()
                .all(|item| item.resolved_type == arguments[0].resolved_type))
        {
            error = Some("common call operands".to_owned());
        }
        let any = |wanted| arguments.iter().any(|item| item.nullability == wanted);
        let nullability = if token == "coalesce" {
            if any(EffectiveNullability::NonNull) {
                EffectiveNullability::NonNull
            } else if any(EffectiveNullability::Unknown) {
                EffectiveNullability::Unknown
            } else {
                EffectiveNullability::Nullable
            }
        } else {
            match arguments
                .first()
                .ok_or(SchemaError::Python("IndexError"))?
                .nullability
            {
                EffectiveNullability::NonNull => EffectiveNullability::Nullable,
                other => other,
            }
        };
        let first = arguments.first().ok_or(SchemaError::Python("IndexError"))?;
        result = _retyped(&first.resolved_type, nullability);
    } else {
        use pietto_semantic::semantic::catalog::CIVIL_DATE_PART_NAMES;
        let civil_part = CIVIL_DATE_PART_NAMES.contains(&token);
        let special = civil_part || token == "sign" || token == "months_between";
        let name = |position: usize| arguments[position].resolved_type.name.as_str();
        let fits = |signature: &pietto_semantic::semantic::catalog::BuiltinFunction| {
            n == signature.parameter_types.len()
                && arguments
                    .iter()
                    .zip(&signature.parameter_types)
                    .all(|(argument, expected)| argument.resolved_type.name == *expected)
        };
        // The signature the arguments fit, as `add_months` of a Timestamp, else the first.
        let signatures = pietto_semantic::semantic::catalog::builtin_signatures(token, n as i64);
        let signature = signatures
            .iter()
            .find(|signature| fits(signature))
            .or(signatures.first())
            .cloned();
        let c5_kept = token == "round"
            && (n == 1 || n == 2)
            && ["Decimal", "Float"].contains(&name(0))
            && (n == 1 || name(1) == "Int")
            || token == "date_trunc"
                && n == 2
                && name(0) == "Text"
                && ["Date", "Timestamp"].contains(&name(1));
        // `abs` keeps an Int or Float argument's type.
        let kept = token == "abs" && n == 1 && ["Int", "Float"].contains(&name(0));
        if !(kept
            || c5_kept
            || token == "sign" && n == 1 && ["Int", "Decimal"].contains(&name(0))
            || civil_part && n == 1 && ["Date", "Timestamp"].contains(&name(0))
            || token == "months_between"
                && n == 2
                && name(0) == name(1)
                && ["Date", "Timestamp"].contains(&name(0))
            || signature.as_deref().is_some_and(fits))
        {
            error = Some("scalar call signature".to_owned());
        }
        let result_name = if special {
            "Int".to_owned()
        } else if kept || c5_kept {
            name(if token == "date_trunc" && n == 2 {
                1
            } else {
                0
            })
            .to_owned()
        } else {
            signature.as_ref().map_or_else(
                || "<unknown>".to_owned(),
                |signature| signature.return_type.clone(),
            )
        };
        let known = special || c5_kept || signature.is_some();
        result = _value_type(
            &result_name,
            if known {
                TypeKind::Builtin
            } else {
                TypeKind::Unknown
            },
            // The semantic catalog leaves native regular expression nullability unknown.
            if token == "matches" || signature.is_none() && !special && !c5_kept {
                EffectiveNullability::Unknown
            } else {
                _widest(arguments.iter().map(|item| item.nullability))?
            },
        );
    }
    Ok((result, error))
}

/// The rendered `default` of a window value function's static arguments (None: no default).
fn _window_default(
    port: &dyn crate::ports::CompletionPort,
    r#static: &[(String, crate::ports::WindowStatic)],
    typed: &str,
    family: &str,
) -> _Compiled<Option<String>> {
    use crate::ports::WindowStatic;
    use pietto_ast::ast_nodes::LiteralValue;
    Ok(match r#static.iter().find(|(role, _)| role == "default") {
        None => None,
        Some((_, WindowStatic::Literal(LiteralValue::None))) => Some("NULL".to_owned()),
        Some((_, WindowStatic::Parameter { .. })) => Some(port.window_binding_default().to_owned()),
        Some((_, WindowStatic::Literal(LiteralValue::Str(text)))) if typed == "Text" => {
            port._text_literal(text, family)
        }
        Some((_, WindowStatic::Literal(literal))) => Some(match literal {
            LiteralValue::Str(text) => text.to_string(),
            LiteralValue::Int(number) => number.decimal_unlimited(),
            LiteralValue::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
            LiteralValue::Float(number) => pyvalue::float::repr(*number),
            LiteralValue::Decimal(number) => pyvalue::float::repr(number.to_f64()),
            // resolved_arguments yields only None, int and str literals.
            _ => return Err(SchemaError::Python("TypeError")),
        }),
    })
}

/// A raised exception of an emission law (a port call's `Err`: `Class`, `Class: message`, or a
/// ValueError's bare message): its class, with Python's message when the port carries one.
fn _raised(error: &'static str) -> SchemaError {
    const CLASSES: [&str; 5] = [
        "KeyError",
        "TypeError",
        "IndexError",
        "AttributeError",
        "ValueError",
    ];
    match error.split_once(": ") {
        _ if CLASSES.contains(&error) => SchemaError::Python(error),
        Some((class, message)) if CLASSES.contains(&class) => SchemaError::Raised(class, message),
        _ => SchemaError::Raised("ValueError", error),
    }
}

/// `name, nullable = value` of a record's `(name, nullability)` pair, read as
/// `ResolvedType(name, BUILTIN)` and `EffectiveNullability(nullable)`.
fn _logical(
    value: &Value,
) -> _Compiled<(&str, pietto_semantic::semantic::model::EffectiveNullability)> {
    let [name, nullable] = _compiled_tuple(value)? else {
        return Err(SchemaError::Python("ValueError"));
    };
    let nullability = pietto_semantic::semantic::model::EffectiveNullability::ALL
        .iter()
        .copied()
        .find(|item| _is_str(nullable, item.value()))
        .ok_or(SchemaError::Python("ValueError"))?;
    Ok((_compiled_str(name)?, nullability))
}

/// A realization's `str` key -> `str` value dict.
fn _str_dict(items: &[(&str, &str)]) -> crate::ports::RealizationDict {
    items
        .iter()
        .map(|(key, value)| {
            (
                (*key).to_owned(),
                pyvalue::json::Value::Str(pyvalue::PyStr::from(*value)),
            )
        })
        .collect()
}

/// py: `_project/project_completed_semantics.py:4991`. Independently inspect derived facts;
/// never invoke their constructor. The error is a `CompiledError` category or a Python exception
/// class (qbir's compiled IR verification calls it). Python's exact-type checks (`SEMANTIC_ROOT`,
/// the tuple and fact types) are the Rust types.
pub fn verify_compiled_semantics(
    port: &dyn crate::ports::CompletionPort,
    value: &Arc<CompiledCompletedSemanticResult>,
) -> Result<(), SchemaError> {
    #[cfg(feature = "forge-hooks")]
    let _caller = crate::_project::forge_hooks::frame(
        "project_completed_semantics.verify_compiled_semantics",
    );
    use crate::_project::model::ProjectRowFieldNullability;
    use crate::_project::project_single_match::{ProjectSingleMatchScope, ProjectSingleMatchUnit};
    use crate::ports::{PyValue, Realization};
    use crate::py::BoolOrStr;
    use pietto_project_base::_project::project_compiled_schema::{
        COLLECT_OPERATOR, scalar_read_port, selected_records,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    use pietto_semantic::semantic::expressions::{
        resolved_binary_value_type, resolved_like_value_type, resolved_literal_value_type,
        resolved_unary_value_type,
    };
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
    use std::collections::{HashMap, HashSet};

    let root = &value.root;
    root.verify()?;
    let records = &root.records;
    let plain = _plain_records(records);
    let query = _compiled_at(records, &root.description.query)?;
    let executable = selected_records(&plain, query)?;

    let declarations: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "declaration")
        .collect();
    need(
        value.declarations.len() == declarations.len(),
        "SEMANTIC_DECLARATIONS",
    )?;
    let mut owners = HashMap::new();
    for (declaration, record) in value.declarations.iter().zip(&declarations) {
        let expected = [
            Value::Path(declaration.module_path.clone()),
            Value::Int(declaration.module_position),
            Value::Int(declaration.declaration_position),
            Value::Str(declaration.namespace.clone()),
            Value::Str(declaration.kind.clone()),
            Value::Str(declaration.name.clone()),
            declaration.let_position.map_or(Value::None, Value::Int),
        ];
        need(
            Arc::ptr_eq(&declaration.root, root)
                && *declaration.address == record.address
                && record.values[..] == expected[..],
            "SEMANTIC_DECLARATION",
        )?;
        owners.insert(&record.address, declaration);
    }
    let expected_requests = _compiled_tuple(query.get("requests")?)?;
    need(
        value.single_match_requests.len() == expected_requests.len(),
        "SEMANTIC_REQUEST_INVENTORY",
    )?;
    let mut request_objects: HashMap<&Address, &Arc<_>> = HashMap::new();
    for (request, address) in value.single_match_requests.iter().zip(expected_requests) {
        let record = _compiled_at_value(records, address)?;
        let address = _compiled_address(address)?;
        let same = 'same: {
            if !(Arc::ptr_eq(&request.root, root) && request.address == *address) {
                break 'same false;
            }
            let owner = record
                .get("owner")?
                .address()
                .and_then(|owner| owners.get(owner))
                .ok_or(SchemaError::Python("KeyError"))?;
            if !Arc::ptr_eq(&request.owner, owner)
                || !Arc::ptr_eq(
                    &request.r#use,
                    _compiled_at_value(records, record.get("use")?)?,
                )
            {
                break 'same false;
            }
            let scope = record.get("scope")?;
            let scope = ProjectSingleMatchScope::ALL
                .iter()
                .copied()
                .find(|item| _is_str(scope, item.value()))
                .ok_or(SchemaError::Python("ValueError"))?;
            if request.scope != scope {
                break 'same false;
            }
            let unit = record.get("unit")?;
            let unit = ProjectSingleMatchUnit::ALL
                .iter()
                .copied()
                .find(|item| _is_str(unit, item.value()))
                .ok_or(SchemaError::Python("ValueError"))?;
            if request.unit != unit {
                break 'same false;
            }
            let path = match record.get("path")? {
                Value::None => None,
                path => Some(_compiled_at_value(records, path)?),
            };
            (match (&request.path, path) {
                (None, None) => true,
                (Some(ours), Some(theirs)) => Arc::ptr_eq(ours, theirs),
                _ => false,
            }) && request.hop.as_ref().unwrap_or(&Value::None) == record.get("hop")?
                && request.input_pairs == *record.get("pairs")?
        };
        need(same, "SEMANTIC_REQUEST")?;
        need(
            request_objects
                .get(address)
                .is_none_or(|known| Arc::ptr_eq(known, request)),
            "SEMANTIC_REQUEST_ALIAS",
        )?;
        request_objects.insert(address, request);
    }
    // shortcut: a non-str family (the description check admits none) reads as "".
    let family = match _compiled_at(records, &Address::new("target", 0))?.get("family")? {
        Value::Str(family) => family.as_str(),
        _ => "",
    };
    let spread_cell = _spread_cell(port, records, query, family)?;
    let (unique_operations, unique_reads) = mysql_unique_expression_sites(family, records)?;
    need(
        family != "mysql" || port.mysql_compiled_typed_cells(records, query)? && unique_operations,
        "SEMANTIC_DOMAIN",
    )?;
    let ranked = _ranked_values(port, records, query, family)?;
    let single_inputs = single_input_values(records)?;
    let (mysql_checked, mysql_sums, mysql_remainders, mut mysql_floats) = if family == "mysql" {
        port.mysql_compiled_cells(records, query)?
    } else {
        Default::default()
    };
    if family == "mysql" {
        mysql_floats.extend(port.mysql_compiled_float_statement(records, query)?);
        mysql_floats.extend(port.mysql_compiled_float_join_statement(records, query)?);
    }
    let mysql_s03 = if family == "mysql" {
        port.mysql_s03_compiled(records, query)?
    } else {
        Default::default()
    };
    let slots: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "slot")
        .collect();
    need(slots.len() == value.values.len(), "SEMANTIC_BINDING")?;
    let mut replacements: HashMap<Value, PyValue> = HashMap::new();
    for (slot, scalar) in slots.iter().zip(&value.values) {
        let valid = match slot.get("tag")? {
            Value::Str(tag) => port.value_valid(tag, scalar, family),
            _ => false,
        };
        need(valid, "SEMANTIC_BINDING")?;
        replacements.insert(slot.get("literal")?.clone(), scalar.clone());
    }
    let declared_parameters: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "parameter")
        .collect();
    let parameters_valid = match &value.parameters {
        None => true,
        Some(parameters) if parameters.len() != declared_parameters.len() => false,
        Some(parameters) => 'valid: {
            for (r, v) in declared_parameters.iter().zip(parameters) {
                let valid = if matches!(v, PyValue::None) {
                    _truthy(r.get("nullable")?)
                } else {
                    match r.get("tag")? {
                        Value::Str(tag) => port.value_valid(tag, v, family),
                        _ => false,
                    }
                };
                if !valid {
                    break 'valid false;
                }
            }
            true
        }
    };
    need(parameters_valid, "SEMANTIC_BINDING")?;
    let bound_parameters: Option<HashMap<&Address, &PyValue>> =
        value.parameters.as_ref().map(|parameters| {
            declared_parameters
                .iter()
                .map(|r| &r.address)
                .zip(parameters)
                .collect()
        });
    // A window count parameter, against the emission verifier's own interval.
    let mut count_roles: HashMap<Address, String> = HashMap::new();
    for r in records
        .values()
        .filter(|r| r.address.kind == "window_value")
    {
        for argument in _compiled_tuple(r.get("arguments")?)? {
            let [role, address] = _compiled_tuple(argument)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if let Value::Str(role) = role
                && port.count_lower().iter().any(|(item, _)| item == role)
                && address.kind()? == "parameter_read"
            {
                count_roles.insert(_compiled_address(address)?.clone(), role.clone());
            }
        }
    }
    let mut null_parents: HashMap<Address, Vec<(&Arc<Record>, usize)>> = HashMap::new();
    for record in records.values().filter(|r| r.address.kind == "operation") {
        for (position, operand) in _compiled_tuple(record.get("operands")?)?.iter().enumerate() {
            if operand.kind()? == "null_literal" {
                null_parents
                    .entry(_compiled_address(operand)?.clone())
                    .or_default()
                    .push((record, position));
            }
        }
    }
    let expected_records: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| _SCALAR_KINDS.contains(&r.address.kind.as_str()))
        .collect();
    need(
        value.facts.len() == expected_records.len(),
        "SEMANTIC_INVENTORY",
    )?;
    let mut by_address: IndexMap<Address, &Arc<CompiledScalarFact>> = IndexMap::new();
    for (fact, record) in value.facts.iter().zip(&expected_records) {
        need(
            Arc::ptr_eq(&fact.root, root)
                && *fact.address == record.address
                && !by_address.contains_key(&*fact.address),
            "SEMANTIC_FACT",
        )?;
        need(
            if executable.contains(&*fact.address) && fact.nested.is_none() {
                fact.realization.is_some()
            } else {
                fact.realization.is_none()
            },
            "SEMANTIC_FACT_TYPE",
        )?;
        by_address.insert(record.address.clone(), fact);
    }
    let fact_of = |value: &Value| -> _Compiled<&Arc<CompiledScalarFact>> {
        value
            .address()
            .and_then(|address| by_address.get(address))
            .copied()
            .ok_or(SchemaError::Python("KeyError"))
    };
    let reads_rows = |children: &[Address], every: bool| -> _Compiled<bool> {
        // `all(...)` (every) or `any(...)` of `_compiled_reads_row`, short-circuiting.
        for child in children {
            if _compiled_reads_row(records, child)? != every {
                return Ok(!every);
            }
        }
        Ok(every)
    };
    let mut checked: HashSet<Address> = HashSet::new();
    let mut active: HashSet<Address> = HashSet::new();
    for address in by_address.keys() {
        if address.kind == "null_literal" {
            continue;
        }
        let mut stack = vec![(address.clone(), false)];
        while let Some((current, returning)) = stack.pop() {
            if checked.contains(&current) {
                continue;
            }
            let record = _compiled_at(records, &current)?;
            let actual = *by_address
                .get(&current)
                .ok_or(SchemaError::Python("KeyError"))?;
            let kind = record.address.kind.as_str();
            let get = move |name: &str| record.get(name);
            let at_current = Value::Address(current.clone());
            let collect = kind == "operation"
                && get("operator")?.is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1);
            let raw_children =
                if kind == "operation" && get("operator")?.is_pair("scalar", "scalar") {
                    Some(
                        scalar_read_port(&plain, &at_current)?
                            .into_iter()
                            .map(Value::Address)
                            .collect(),
                    )
                } else if collect {
                    Some(
                        compiled_collected_ports(records, &at_current)?
                            .into_iter()
                            .map(Value::Address)
                            .collect(),
                    )
                } else {
                    _value_dependencies(records, &plain, record)?
                };
            let children: Option<Vec<Address>> = raw_children.and_then(|items| {
                items
                    .iter()
                    .map(|child| {
                        child
                            .address()
                            .filter(|child| by_address.contains_key(*child))
                            .cloned()
                    })
                    .collect()
            });
            let Some(children) = children else {
                return _compiled_fail("COMPILED_SEMANTIC_DEPENDENCY");
            };
            if !returning {
                need(!active.contains(&current), "SEMANTIC_CYCLE")?;
                active.insert(current.clone());
                stack.push((current, true));
                let mut ordered = children;
                ordered.sort_by_key(|child| child.kind == "null_literal");
                stack.extend(ordered.into_iter().rev().map(|child| (child, false)));
                continue;
            }
            active.remove(&current);
            let inputs: Vec<&Arc<CompiledScalarFact>> =
                children.iter().map(|child| by_address[child]).collect();
            let input = |position: usize| {
                inputs
                    .get(position)
                    .copied()
                    .ok_or(SchemaError::Python("IndexError"))
            };
            let mut expected_value = PyValue::None;
            let mut operator: Option<Value> = None;
            let physical_required = executable.contains(&current);
            let mut origin = String::from("unsupported");
            let mut type_parameters: Option<(i64, i64)> = None;
            let mut introduction: Option<Arc<Address>> = None;
            let mut nulling: Vec<Arc<Address>> = Vec::new();
            let mut nested = None;
            let typed: Arc<pietto_semantic::semantic::model::ValueType>;
            let mut realization: Option<Arc<Realization>>;
            let join_like = kind == "join_value"
                || kind == "port"
                    && get("owner")?.kind()? == "join"
                    && get("source")?.kind()? == "port";
            if kind == "field" {
                origin = "field".to_owned();
                type_parameters = _decimal_pair(get("decimal")?);
                let (name, nullability) = _logical(get("logical")?)?;
                typed = _value_type(name, TypeKind::Builtin, nullability);
                if let Some(child) = inputs.first() {
                    if *child.value_type != *typed
                        || child.nested.is_some()
                        || child.parameters != type_parameters
                    {
                        return Err(SchemaError::Python("ValueError"));
                    }
                    realization = if physical_required {
                        child.realization.clone()
                    } else {
                        None
                    };
                    if physical_required {
                        let expected = _json_loads(get("physical")?)?;
                        let same = match &realization {
                            None => false,
                            Some(realization) => {
                                _canonical(&expected)?
                                    == _canonical(&_realization_json(realization))?
                            }
                        };
                        if !same {
                            return Err(SchemaError::Python("ValueError"));
                        }
                    }
                } else if physical_required {
                    let expected = _json_loads(get("physical")?)?;
                    realization = port.source_realization(&Arc::new(_described_realization(
                        name, &expected, None,
                    )?));
                    if realization.is_none() {
                        return Err(SchemaError::Python("ValueError"));
                    }
                } else {
                    realization = None;
                }
            } else if kind == "literal" {
                origin = "literal".to_owned();
                let Value::Scalar(original) = get("value")? else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                expected_value = replacements
                    .get(&at_current)
                    .cloned()
                    .unwrap_or_else(|| _scalar_value(original));
                typed = resolved_literal_value_type(&_literal_value(&expected_value));
                realization = if physical_required {
                    let tag = _compiled_str(get("tag")?)?;
                    let expected = port.literal_representation(tag, &expected_value, family)?;
                    let proven = (tag == "Int")
                        .then(|| _int64(&expected_value))
                        .flatten()
                        .map(|n| (n, n));
                    Some(Arc::new(_described_realization(tag, &expected, proven)?))
                } else {
                    None
                };
            } else if kind == "parameter_read" {
                origin = "parameter".to_owned();
                let declaration = _compiled_at_value(records, get("parameter")?)?;
                need(
                    declaration.address.kind == "parameter",
                    "SEMANTIC_PARAMETER",
                )?;
                let tag = _compiled_str(declaration.get("tag")?)?;
                let nullable = _truthy(declaration.get("nullable")?);
                typed = _value_type(
                    tag,
                    TypeKind::Builtin,
                    if nullable {
                        EffectiveNullability::Nullable
                    } else {
                        EffectiveNullability::NonNull
                    },
                );
                if !physical_required {
                    realization = None;
                } else if let Some(role) = count_roles.get(&current) {
                    need(
                        tag == "Int" && *declaration.get("nullable")? == Value::Bool(false),
                        "SEMANTIC_WINDOW_COUNT",
                    )?;
                    let entry = |table: &[(&'static str, i64)], key: &str| {
                        table
                            .iter()
                            .find(|(item, _)| *item == key)
                            .map(|(_, bound)| *bound)
                            .ok_or(SchemaError::Python("KeyError"))
                    };
                    let mut low = entry(port.count_lower(), role)?;
                    let mut high = entry(port.count_upper(), family)?;
                    if let Some(bound) = &bound_parameters {
                        let bound_value = bound
                            .get(&declaration.address)
                            .ok_or(SchemaError::Python("KeyError"))?;
                        let Some(number) =
                            _int64(bound_value).filter(|number| (low..=high).contains(number))
                        else {
                            return _compiled_fail("COMPILED_SEMANTIC_WINDOW_COUNT");
                        };
                        (low, high) = (number, number);
                    }
                    let storage = port
                        .count_storage()
                        .iter()
                        .find(|(item, _)| *item == family)
                        .map(|(_, storage)| *storage)
                        .ok_or(SchemaError::Python("KeyError"))?;
                    realization = Some(Arc::new(Realization {
                        tag: "Int".to_owned(),
                        storage: _str_dict(&[("kind", storage)]),
                        nullable: BoolOrStr::Bool(false),
                        domain: _str_dict(&[
                            ("kind", "int_range"),
                            ("min", &low.to_string()),
                            ("max", &high.to_string()),
                        ]),
                        proven_int_range: Some((low, high)),
                        binding: bound_parameters.is_none(),
                        obligation: bound_parameters
                            .is_none()
                            .then(|| "structural_count_interval".to_owned()),
                    }));
                } else {
                    let bound_value = match &bound_parameters {
                        None => PyValue::None,
                        Some(bound) => (*bound
                            .get(&declaration.address)
                            .ok_or(SchemaError::Python("KeyError"))?)
                        .clone(),
                    };
                    realization = Some(port.parameter_realization(
                        family,
                        tag,
                        nullable,
                        bound_parameters.is_some(),
                        &bound_value,
                        _decimal_pair(declaration.get("decimal")?),
                    )?);
                }
            } else if kind == "null_literal" {
                let site = _compiled_at_value(records, get("site")?)?;
                need(
                    _is_str(site.get("reason")?, "contextual_typed_null"),
                    "SEMANTIC_NULL",
                )?;
                // A candidate: a builtin type name or a fact's value type.
                let mut candidates: Vec<
                    Result<String, Arc<pietto_semantic::semantic::model::ValueType>>,
                > = Vec::new();
                let sibling_type = |sibling: &Value| {
                    sibling
                        .address()
                        .and_then(|address| by_address.get(address))
                        .map(|fact| Arc::clone(&fact.value_type))
                };
                for (parent, position) in null_parents
                    .get(&current)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                {
                    let position = *position;
                    let [role, token] = _compiled_tuple(parent.get("operator")?)? else {
                        return Err(SchemaError::Python("ValueError"));
                    };
                    let role = if let Value::Str(role) = role {
                        role.as_str()
                    } else {
                        ""
                    };
                    let token = if let Value::Str(token) = token {
                        token.as_str()
                    } else {
                        ""
                    };
                    let parent_operands = _compiled_tuple(parent.get("operands")?)?;
                    if role == "exists"
                        && token == "exists"
                        && position == 0
                        && parent_operands.len() == 1
                        || role == "conditional" && position == 1
                    {
                        candidates.push(Ok("Bool".to_owned()));
                    } else if role == "conditional" && (position == 0 || position == 2) {
                        let sibling = parent_operands
                            .get(if position == 0 { 2 } else { 0 })
                            .ok_or(SchemaError::Python("IndexError"))?;
                        candidates.extend(sibling_type(sibling).map(Err));
                    } else if role == "between"
                        && parent_operands.len() == 3
                        && matches!(position, 1 | 2)
                        && parent_operands[3 - position].kind()? != "null_literal"
                    {
                        // Only a bound takes its type from the tested value.
                        candidates.extend(sibling_type(&parent_operands[0]).map(Err));
                    } else if role == "binary"
                        && ["+", "-", "*", "/", "%"].contains(&token)
                        && parent_operands.len() == 2
                    {
                        candidates.extend(sibling_type(&parent_operands[1 - position]).map(Err));
                    } else if (role == "membership" || role == "scalar_call")
                        && (role == "membership" || token == "coalesce" || token == "nullif")
                    {
                        let siblings: Vec<_> = (parent_operands.iter())
                            .filter(|operand| **operand != at_current)
                            .filter_map(|operand| by_address.get(operand.address()?).copied())
                            .collect();
                        candidates.extend(null_siblings(role, token, &siblings));
                    } else if role == "relation_membership" && position == 0 {
                        // A bare NULL left value takes the read column's type.
                        for r#use in records.values() {
                            if r#use.address.kind != "expression_block_use"
                                || *r#use.get("operation")?
                                    != Value::Address(parent.address.clone())
                            {
                                continue;
                            }
                            for column in records.values() {
                                if column.address.kind == "port"
                                    && column.get("owner")? == r#use.get("producer")?
                                {
                                    let fact = by_address
                                        .get(&column.address)
                                        .ok_or(SchemaError::Python("KeyError"))?;
                                    candidates.push(Err(Arc::clone(&fact.value_type)));
                                }
                            }
                        }
                    } else if role == "scalar_call"
                        && let Some(signature) =
                            pietto_semantic::semantic::catalog::builtin_signature(
                                token,
                                parent_operands.len() as i64,
                            )
                        && let Some(parameter) = signature.parameter_types.get(position)
                    {
                        candidates.push(Ok(parameter.clone()));
                    }
                }
                let mut resolved = Vec::new();
                for candidate in candidates {
                    let candidate = match candidate {
                        Ok(name) if name == "Int|Decimal" || name == "T" => continue,
                        Ok(name) => {
                            _value_type(&name, TypeKind::Builtin, EffectiveNullability::Nullable)
                        }
                        Err(value_type) => value_type,
                    };
                    if candidate.kind == ValueTypeKind::Known {
                        resolved.push(Arc::clone(&candidate.resolved_type));
                    }
                }
                let Some(first) = resolved.first() else {
                    return _compiled_fail("COMPILED_SEMANTIC_NULL");
                };
                need(
                    resolved[1..].iter().all(|item| item == first),
                    "SEMANTIC_NULL",
                )?;
                typed = _retyped(first, EffectiveNullability::Nullable);
                origin = "literal".to_owned();
                realization = physical_required.then(|| {
                    let typed_null = _str_dict(&[("kind", "typed_null")]);
                    Arc::new(Realization::new(
                        &typed.resolved_type.name,
                        typed_null.clone(),
                        BoolOrStr::Bool(true),
                        typed_null,
                        None,
                    ))
                });
            } else if kind == "aggregate_value" {
                origin = "aggregate".to_owned();
                use pietto_semantic::semantic::aggregates::{
                    filtered_aggregate_result_value_type, semantic_aggregate_result_value_type,
                };
                let function = match get("function")? {
                    Value::Str(function) => function.as_str(),
                    _ => "",
                };
                need(
                    port.aggregate_spelling()
                        .iter()
                        .any(|(name, _)| *name == function)
                        && port.signature_arity(function, inputs.len() as i64),
                    "SEMANTIC_AGGREGATE_SIGNATURE",
                )?;
                let mut reads = false;
                for item in &inputs {
                    if _reads_a_parameter(records, Some(function), &item.address)? {
                        reads = true;
                        break;
                    }
                }
                if !reads {
                    let mut lets: Vec<Value> =
                        _field_operands(port, function, _compiled_tuple(get("arguments")?)?)
                            .to_vec();
                    for item in _compiled_tuple(get("order_by")?)? {
                        lets.push(_compiled_at_value(records, item)?.get("value")?.clone());
                    }
                    for item in &lets {
                        if _reads_a_let_value(records, _compiled_address(item)?)? {
                            reads = true;
                            break;
                        }
                    }
                }
                need(!reads, "SEMANTIC_AGGREGATE_ARGUMENT")?;
                let distinct_tuple = function == "count_distinct_tuple";
                if distinct_tuple && physical_required {
                    // Each field of a distinct-tuple count is one direct read.
                    need(
                        inputs.iter().skip(1).all(|member| {
                            port.resolved_argument_problem(
                                function,
                                member.address.kind == "read",
                                member.realization.as_deref(),
                                family,
                                false,
                                false,
                                false,
                                false,
                            )
                            .is_none()
                        }),
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )?;
                }
                let argument = inputs.first().copied();
                let delimiter = inputs.get(1).copied();
                let filtered = port.filtered_functions().contains(&function);
                if !filtered {
                    let members = if distinct_tuple {
                        inputs.len()
                    } else {
                        inputs.len().min(1)
                    };
                    let mut sourced = true;
                    for member in &inputs[..members] {
                        if !_source_argument(
                            records,
                            function,
                            member,
                            single_inputs.contains(&record.address),
                        )? {
                            sourced = false;
                            break;
                        }
                    }
                    need(sourced, "SEMANTIC_AGGREGATE_ARGUMENT")?;
                }
                if physical_required && function == "string_agg" {
                    let admitted = match (argument, delimiter) {
                        (Some(argument), Some(delimiter)) => {
                            port.string_agg_argument_problem(_realization_of(argument)?)
                                .is_none()
                                && port
                                    .string_agg_argument_problem(_realization_of(delimiter)?)
                                    .is_none()
                        }
                        _ => false,
                    };
                    need(admitted, "SEMANTIC_AGGREGATE_ARGUMENT")?;
                } else if physical_required && filtered {
                    need(
                        port.resolved_filtered_problem(
                            function,
                            &inputs
                                .iter()
                                .map(|item| (item.address.kind.clone(), item.realization.clone()))
                                .collect::<Vec<_>>(),
                            family,
                            mysql_s03.contains(&current),
                            mysql_sums.contains(&current),
                        )
                        .is_none(),
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )?;
                } else if physical_required && let Some(argument) = argument {
                    need(
                        ["read", "operation"].contains(&argument.address.kind.as_str())
                            && port
                                .resolved_argument_problem(
                                    function,
                                    argument.address.kind == "read",
                                    argument.realization.as_deref(),
                                    family,
                                    mysql_sums.contains(&current),
                                    spread_cell.as_ref() == Some(&current),
                                    ranked.contains(&Value::Address(record.address.clone())),
                                    mysql_s03.contains(&current),
                                )
                                .is_none(),
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )?;
                }
                let result = if filtered {
                    filtered_aggregate_result_value_type(
                        function,
                        &inputs
                            .iter()
                            .map(|item| Arc::clone(&item.value_type))
                            .collect::<Vec<_>>(),
                    )
                } else {
                    _ordered_value_type(
                        records,
                        record,
                        semantic_aggregate_result_value_type(
                            if distinct_tuple {
                                "count_distinct"
                            } else {
                                function
                            },
                            argument.map(|argument| &*argument.value_type),
                        ),
                    )?
                };
                let Some(result) = result else {
                    return Err(SchemaError::Python("ValueError"));
                };
                typed = result;
                realization = if physical_required {
                    let retained = (
                        typed.resolved_type.name.clone(),
                        port.nullability(typed.nullability),
                    );
                    Some(
                        port._aggregate_result_realization(
                            family,
                            function,
                            argument.and_then(|argument| argument.realization.as_deref()),
                            &retained,
                            false,
                        )
                        .map_err(_raised)?,
                    )
                } else {
                    None
                };
            } else if join_like {
                let join = _compiled_at_value(records, get("owner")?)?;
                let join_kind = _compiled_str(join.get("kind")?)?;
                let (incoming, r#use, input_port) = if kind == "join_value" {
                    let read = _compiled_at_value(records, get("input")?)?;
                    let incoming = *by_address
                        .get(&read.address)
                        .ok_or(SchemaError::Python("KeyError"))?;
                    (
                        incoming,
                        _compiled_at_value(records, read.get("use")?)?,
                        read.get("port")?.clone(),
                    )
                } else {
                    let uses = _compiled_tuple(join.get("inputs")?)?
                        .iter()
                        .map(|address| _compiled_at_value(records, address))
                        .collect::<_Compiled<Vec<_>>>()?;
                    let taken = if join_kind == "semi" || join_kind == "anti" {
                        uses.len().min(1)
                    } else {
                        uses.len()
                    };
                    let mut pairs = Vec::new();
                    for r#use in &uses[..taken] {
                        for item in _compiled_tuple(r#use.get("ports")?)? {
                            pairs.push((*r#use, item));
                        }
                    }
                    let (r#use, input_port) = match get("ordinal")? {
                        Value::Int(ordinal)
                            if (0..pairs.len() as i64).contains(ordinal)
                                && pairs[*ordinal as usize].1 == get("source")? =>
                        {
                            pairs[*ordinal as usize]
                        }
                        _ => return Err(SchemaError::Python("ValueError")),
                    };
                    let incoming = fact_of(input_port)?;
                    if incoming.nested.is_none() {
                        return Err(SchemaError::Python("ValueError"));
                    }
                    expected_value = incoming.value.clone();
                    (incoming, r#use, input_port.clone())
                };
                let rejections = port.compiled_join_rejections(records, join)?;
                let rejected = input_port.address().is_some_and(|input_port| {
                    rejections.contains(&(r#use.address.clone(), input_port.clone()))
                });
                let ordinal = r#use.get("ordinal")?;
                let preserve =
                    *ordinal == Value::Int(0) && r#use.get("producer")?.kind()? == "join";
                introduction = if preserve {
                    incoming.introduction.clone()
                } else {
                    Some(Arc::new(r#use.address.clone()))
                };
                nulling = if preserve {
                    incoming.nulling.clone()
                } else {
                    Vec::new()
                };
                if join_kind == "full"
                    || join_kind == "left" && *ordinal == Value::Int(1)
                    || join_kind == "right" && *ordinal == Value::Int(0)
                {
                    nulling.push(Arc::new(join.address.clone()));
                }
                let join_kind_enum = pietto_ast::ast_nodes::AuthoredJoinKind::from_value(join_kind)
                    .ok_or(SchemaError::Python("ValueError"))?;
                let incoming_nullability = ProjectRowFieldNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == incoming.value_type.nullability.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                let resolved =
                    crate::_project::project_current_joins::resolved_join_field_nullability(
                        join_kind_enum,
                        incoming_nullability,
                        !nulling.is_empty(),
                        rejected,
                    );
                let nullable = EffectiveNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == resolved.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                origin = incoming.origin.clone();
                type_parameters = incoming.parameters;
                typed = _retyped(&incoming.value_type.resolved_type, nullable);
                if incoming.nested.is_some() {
                    need(
                        get("logical")?.is_pair("collection", nullable.value()),
                        "SEMANTIC_JOIN_NULLABILITY",
                    )?;
                    nested = incoming.nested.clone();
                    realization = None;
                } else if physical_required {
                    realization = match port.resolved_port_realization(
                        &typed.resolved_type.name,
                        &port.nullability(nullable),
                        incoming.realization.as_deref(),
                        true,
                        rejected,
                    ) {
                        (Some(realization), None) => Some(realization),
                        _ => return Err(SchemaError::Python("ValueError")),
                    };
                } else {
                    realization = None;
                }
            } else if kind == "set_value" {
                use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
                let operation = _compiled_at_value(records, get("owner")?)?;
                let first = input(0)?;
                need(
                    inputs.iter().all(|item| {
                        item.value_type.resolved_type == first.value_type.resolved_type
                            && item.parameters == first.parameters
                    }),
                    "SEMANTIC_SET_TYPE",
                )?;
                type_parameters = first.parameters;
                let set_kind = SetOperationKind::from_value(_compiled_str(operation.get("kind")?)?)
                    .ok_or(SchemaError::Python("ValueError"))?;
                let quantifier = SetOperationQuantifier::from_value(_compiled_str(
                    operation.get("quantifier")?,
                )?)
                .ok_or(SchemaError::Python("ValueError"))?;
                let states = inputs
                    .iter()
                    .map(|item| {
                        ProjectRowFieldNullability::ALL
                            .iter()
                            .copied()
                            .find(|state| state.value() == item.value_type.nullability.value())
                            .ok_or(SchemaError::Python("ValueError"))
                    })
                    .collect::<_Compiled<Vec<_>>>()?;
                let nullable = crate::_project::project_set_operations::resolved_set_nullability(
                    set_kind, &states,
                );
                let nullable = EffectiveNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == nullable.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                typed = _retyped(&first.value_type.resolved_type, nullable);
                realization = if physical_required {
                    let reasons: Vec<_> = inputs
                        .iter()
                        .map(|item| {
                            crate::_project::project_row_equivalence::resolved_builtin_equivalence_reason(
                                &item.value_type.resolved_type.name,
                            )
                        })
                        .collect();
                    let reads = inputs
                        .iter()
                        .map(|item| _realization_of(item))
                        .collect::<_Compiled<Vec<_>>>()?;
                    Some(
                        port.resolved_set_column_realization(
                            set_kind,
                            quantifier,
                            &port.nullability(typed.nullability),
                            &reads,
                            &reasons,
                        )
                        .map_err(_raised)?,
                    )
                } else {
                    None
                };
            } else if kind == "window_value" {
                origin = "window".to_owned();
                let function = _compiled_str(get("function")?)?;
                let arguments = get("arguments")?;
                let r#static = port.resolved_arguments(function, arguments, records, family)?;
                let mut reads = Vec::new();
                for argument in _compiled_tuple(arguments)? {
                    let [role, read] = _compiled_tuple(argument)? else {
                        return Err(SchemaError::Python("ValueError"));
                    };
                    if _is_str(role, "value") {
                        reads.push(read);
                    }
                }
                let mut let_read = false;
                for read in &reads {
                    if _reads_a_let_value(records, _compiled_address(read)?)? {
                        let_read = true;
                        break;
                    }
                }
                need(!let_read, "SEMANTIC_WINDOW_ARGUMENT")?;
                let argument = match reads.first() {
                    Some(read) => Some(fact_of(read)?),
                    None => None,
                };
                typed = port.resolved_result_type(
                    function,
                    argument.map(|argument| &*argument.value_type),
                    &r#static,
                )?;
                type_parameters = argument.and_then(|argument| argument.parameters);
                let retained = (
                    typed.resolved_type.name.clone(),
                    port.nullability(typed.nullability),
                );
                realization = match argument {
                    _ if !physical_required => None,
                    Some(argument) if !port.window_aggregate_functions().contains(&function) => {
                        let default =
                            _window_default(port, &r#static, &typed.resolved_type.name, family)?;
                        // A parameter value is its own anchor (a MySQL SIGNED anchor reads like a
                        // literal), never a column origin.
                        let argument_origin = if reads[0].kind()? == "parameter_read" {
                            if family == "mysql" && argument.value_type.resolved_type.name == "Int"
                            {
                                "literal"
                            } else {
                                "unsupported"
                            }
                        } else {
                            match argument.origin.as_str() {
                                // The relation read computes it (a held parameter too).
                                "unsupported" | "parameter" => "computed",
                                origin => origin,
                            }
                        };
                        Some(
                            port.resolved_window_value_result(
                                family,
                                _realization_of(argument)?,
                                argument_origin,
                                default.as_deref(),
                                &retained,
                            )
                            .map_err(_raised)?,
                        )
                    }
                    _ => {
                        need(
                            port.aggregate_argument_problem(family, function, argument)
                                .is_none(),
                            "SEMANTIC_WINDOW_ARGUMENT",
                        )?;
                        Some(
                            port._window_result_realization(family, function, argument, &retained)
                                .map_err(_raised)?,
                        )
                    }
                };
            } else if collect {
                need(!_truthy(get("operands")?), "SEMANTIC_COLLECT")?;
                origin = "collect".to_owned();
                operator = Some(get("operator")?.clone());
                nested = Some(_compiled_nested_type(
                    records,
                    &at_current,
                    &inputs
                        .iter()
                        .map(|item| Arc::clone(item))
                        .collect::<Vec<_>>(),
                )?);
                typed = compiled_nested_value();
                realization = None;
            } else if kind == "operation"
                && match get("operator")? {
                    Value::Tuple(items) => _is_str(
                        items.first().ok_or(SchemaError::Python("IndexError"))?,
                        "list",
                    ),
                    Value::Str(_) => false,
                    _ => return Err(SchemaError::Python("TypeError")),
                }
            {
                // A list operation (S06): its type from its token and its container's
                // nullability; its operands' types are fixed.
                operator = Some(get("operator")?.clone());
                let token = match _compiled_tuple(get("operator")?)?
                    .get(1)
                    .ok_or(SchemaError::Python("IndexError"))?
                {
                    Value::Str(token) => token.as_str(),
                    _ => "",
                };
                let parts: Vec<&str> = inputs
                    .iter()
                    .skip(1)
                    .map(|item| item.value_type.resolved_type.name.as_str())
                    .collect();
                let wanted: &[&str] = match token {
                    "len" => &[],
                    "any" => &["Bool"],
                    _ if parts.len() == 1 => &["Int"],
                    _ => &["Int", "Bool"],
                };
                need(
                    family == "postgres" && input(0)?.nested.is_some() && parts == wanted,
                    "SEMANTIC_TYPE",
                )?;
                origin = "list".to_owned();
                let container = input(0)?.value_type.nullability;
                typed = _value_type(
                    if token == "any" { "Bool" } else { "Int" },
                    TypeKind::Builtin,
                    container,
                );
                let nullable = port.nullability(container);
                realization = if !physical_required {
                    None
                } else if token == "any" {
                    Some(Arc::new(Realization::new(
                        "Bool",
                        _str_dict(&[("kind", "pg_bool")]),
                        nullable,
                        _str_dict(&[("kind", "bool01")]),
                        None,
                    )))
                } else {
                    let low = if token == "len" { 0 } else { i64::MIN };
                    Some(Arc::new(Realization::new(
                        "Int",
                        _str_dict(&[("kind", "pg_int8")]),
                        nullable,
                        _str_dict(&[
                            ("kind", "int_range"),
                            ("min", &low.to_string()),
                            ("max", &i64::MAX.to_string()),
                        ]),
                        Some((low, i64::MAX)),
                    )))
                };
            } else if kind == "read" || kind == "port" {
                origin = if kind == "port" && get("owner")?.kind()? == "aggregate" {
                    "aggregate".to_owned()
                } else {
                    input(0)?.origin.clone()
                };
                let first = input(0)?;
                expected_value = first.value.clone();
                let mut read_type = Arc::clone(&first.value_type);
                realization = first.realization.clone();
                nested = first.nested.clone();
                if kind == "port" && nested.is_some() {
                    need(
                        get("logical")?.is_pair("collection", read_type.nullability.value()),
                        "SEMANTIC_COLLECT",
                    )?;
                }
                if kind == "read" && _is_str(get("role")?, "capture") {
                    (read_type, realization) = _captured(&plain, &current, read_type, realization)?;
                }
                typed = read_type;
                type_parameters = first.parameters;
                introduction = first.introduction.clone();
                nulling = first.nulling.clone();
            } else {
                let raw = get("operator")?;
                let [role, token] = _compiled_tuple(raw)? else {
                    return Err(SchemaError::Python("ValueError"));
                };
                operator = Some(raw.clone());
                let role = if let Value::Str(role) = role {
                    role.as_str()
                } else {
                    ""
                };
                let token = if let Value::Str(token) = token {
                    token.as_str()
                } else {
                    ""
                };
                let civil = civil_literals(role, token, &inputs);
                let arguments: Vec<Arc<pietto_semantic::semantic::model::ValueType>> = (inputs
                    .iter()
                    .zip(&civil))
                .map(|(item, civil)| match civil {
                    Some(tag) => _value_type(tag, TypeKind::Builtin, item.value_type.nullability),
                    None => Arc::clone(&item.value_type),
                })
                .collect();
                let n = arguments.len();
                let comparison =
                    |left: &pietto_semantic::semantic::model::ValueType,
                     right: &pietto_semantic::semantic::model::ValueType| {
                        _comparison_value_type(left, right)
                    };
                let bool_type = |nullability| _value_type("Bool", TypeKind::Builtin, nullability);
                // `f(*types)` of a two-operand law: a TypeError for another arity.
                let two = || match &arguments[..] {
                    [left, right] => Ok((left, right)),
                    _ => Err(SchemaError::Python("TypeError")),
                };
                let mut problem: Option<String> = None;
                let result: Arc<pietto_semantic::semantic::model::ValueType>;
                if role == "unary" || role == "not" {
                    origin = if input(0)?.origin == "literal" {
                        "literal"
                    } else {
                        "unsupported"
                    }
                    .to_owned();
                    let (unary, error) = resolved_unary_value_type(token, &input(0)?.value_type);
                    (result, problem) = (unary, error.map(str::to_owned));
                } else if role == "binary" {
                    let (left, right) = two()?;
                    let (binary, error) = resolved_binary_value_type(token, left, right, true);
                    let kinds: Vec<&str> = inputs
                        .iter()
                        .map(|item| item.address.kind.as_str())
                        .collect();
                    (result, problem) = (_null_arithmetic_type(token, &binary, &kinds), error);
                } else if role == "comparison" {
                    let (left, right) = two()?;
                    let (compared, error) = if token == "like" || token == "not like" {
                        resolved_like_value_type(left, right)
                    } else {
                        comparison(left, right)
                    };
                    (result, problem) = (compared, error.map(str::to_owned));
                } else if role == "null_test"
                    && (token == "is_null" || token == "is_not_null")
                    && n == 1
                {
                    result = bool_type(EffectiveNullability::NonNull);
                } else if role == "between" && n == 3 {
                    problem = arguments[1..]
                        .iter()
                        .find_map(|bound| comparison(&arguments[0], bound).1)
                        .map(str::to_owned);
                    result = bool_type(EffectiveNullability::Unknown);
                } else if role == "conditional" && n == 3 {
                    let branches = (&arguments[0], &arguments[2]);
                    if !(arguments[1].resolved_type.name == "Bool"
                        && branches.0.resolved_type == branches.1.resolved_type)
                    {
                        problem = Some("conditional operands".to_owned());
                    }
                    result = _retyped(
                        &branches.0.resolved_type,
                        _widest([branches.0.nullability, branches.1.nullability])?,
                    );
                } else if role == "membership" && n > 0 {
                    if !arguments
                        .iter()
                        .all(|item| item.resolved_type == arguments[0].resolved_type)
                    {
                        problem = Some("membership operands".to_owned());
                    }
                    result = bool_type(if n == 1 {
                        EffectiveNullability::NonNull
                    } else {
                        _widest(arguments.iter().map(|item| item.nullability))?
                    });
                } else if role == "exists"
                    && token == "exists"
                    && (n == 0 || n == 1 && arguments[0].resolved_type.name == "Bool")
                {
                    result = bool_type(EffectiveNullability::NonNull);
                } else if role == "scalar"
                    && token == "scalar"
                    && n == 1
                    && !_truthy(get("operands")?)
                {
                    result = _retyped(&arguments[0].resolved_type, EffectiveNullability::Nullable);
                } else if role == "relation_membership"
                    && (token == "in" || token == "not_in")
                    && n == 1
                {
                    result = bool_type(EffectiveNullability::Nullable);
                } else if role == "cast"
                    && (token == "int_to_float" || token == "int_to_text")
                    && n == 1
                {
                    if arguments[0].resolved_type.name != "Int" {
                        problem = Some("cast operand".to_owned());
                    }
                    result = _value_type(
                        if token == "int_to_float" {
                            "Float"
                        } else {
                            "Text"
                        },
                        TypeKind::Builtin,
                        arguments[0].nullability,
                    );
                } else if role == "scalar_call" {
                    (result, problem) = _scalar_call_type(token, &arguments)?;
                } else {
                    problem = Some("operator".to_owned());
                    result = _value_type(
                        "<unknown>",
                        TypeKind::Unknown,
                        EffectiveNullability::Unknown,
                    );
                }
                need(problem.is_none(), "SEMANTIC_TYPE")?;
                typed = result;
                if role == "unary"
                    && let Some(first) = inputs.first()
                    && let Some(signed) = _signed(&first.value, token)
                {
                    expected_value = signed;
                }
                realization = if !physical_required {
                    None
                } else {
                    let realizations = (inputs.iter().zip(&civil))
                        .map(|(item, civil)| match civil {
                            Some(tag) => port
                                .parameter_realization(
                                    family,
                                    tag,
                                    false,
                                    false,
                                    &PyValue::None,
                                    None,
                                )
                                .map(Some),
                            None => Ok(item.realization.clone()),
                        })
                        .collect::<_Compiled<Vec<Option<Arc<Realization>>>>>()?;
                    // The emission laws read each realization (an AttributeError on None).
                    let required = || {
                        realizations
                            .iter()
                            .map(|item| item.clone().ok_or(SchemaError::Python("AttributeError")))
                            .collect::<_Compiled<Vec<_>>>()
                    };
                    let domain = |resolved: crate::ports::RowResolved| {
                        resolved.or_else(|_| _compiled_fail("COMPILED_SEMANTIC_DOMAIN"))
                    };
                    let nullable = port.nullability(typed.nullability);
                    let tag = typed.resolved_type.name.as_str();
                    if role == "scalar_call" {
                        let static_values: Vec<Option<(String, PyValue)>> = inputs
                            .iter()
                            .map(|item| {
                                (item.origin == "literal"
                                    && matches!(item.value, PyValue::Int(_) | PyValue::Str(_)))
                                .then(|| {
                                    (
                                        item.value_type.resolved_type.name.clone(),
                                        item.value.clone(),
                                    )
                                })
                            })
                            .collect();
                        let rows_both_sides = reads_rows(&children, true)?;
                        let float_cell = if family == "mysql" && token == "same_value" {
                            _compiled_float_cell(port, records, &current)?
                        } else {
                            None
                        };
                        let realized = domain(port.resolved_scalar_call_realization(
                            family,
                            token,
                            tag,
                            &nullable,
                            &required()?,
                            Some(static_values.as_slice()),
                            rows_both_sides,
                            float_cell.as_ref(),
                            compiled_repeatable_operands(records, token, tag, &children)?,
                            mysql_checked.contains(&current),
                        ))?;
                        need(
                            token != "same_value"
                                || !_compiled_in_on(records, &current)?
                                || _compiled_nullsafe_cell(port, records, &current)?.is_some(),
                            "SEMANTIC_DOMAIN",
                        )?;
                        Some(realized)
                    } else if role == "conditional" {
                        Some(domain(port.resolved_conditional_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?,
                        ))?)
                    } else if role == "membership" {
                        let pair = reads_rows(&children[..1], false)?
                            && reads_rows(&children[1..], false)?;
                        Some(domain(port.resolved_membership_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?,
                            pair,
                        ))?)
                    } else if role == "cast" {
                        Some(domain(port.resolved_cast_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?[0],
                        ))?)
                    } else if role == "between" {
                        Some(domain(port.resolved_between_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?,
                        ))?)
                    } else if role == "not" || role == "exists" || role == "relation_membership" {
                        Some(port._bool(family, &nullable))
                    } else if role == "scalar" {
                        let read = input(0)?.require_realization()?;
                        Some(Arc::new(Realization::new(
                            &read.tag,
                            read.storage.clone(),
                            BoolOrStr::Bool(true),
                            read.domain.clone(),
                            read.proven_int_range,
                        )))
                    } else if role == "unary"
                        && let Some(signed) = _signed(&input(0)?.value, token)
                    {
                        expected_value = signed;
                        let expected = port.literal_representation(tag, &expected_value, family)?;
                        let proven = (tag == "Int")
                            .then(|| _int64(&expected_value))
                            .flatten()
                            .map(|n| (n, n));
                        Some(Arc::new(_described_realization(tag, &expected, proven)?))
                    } else {
                        let mut origins = Vec::new();
                        for item in &inputs {
                            let name = item.value_type.resolved_type.name.as_str();
                            let computed = matches!(family, "postgres" | "mysql")
                                && ["read", "port", "operation"]
                                    .contains(&item.address.kind.as_str());
                            origins.push(
                                if name == "Decimal"
                                    && (item.origin == "field"
                                        || computed
                                            && item.realization.as_ref().is_some_and(
                                                |realization| {
                                                    port._decimal_parameters(family, realization)
                                                        .is_some()
                                                },
                                            ))
                                {
                                    Some("decimal")
                                } else if name == "Decimal" && item.origin == "parameter" {
                                    Some("decimal_parameter")
                                } else if name == "Int"
                                    && item.origin == "literal"
                                    && matches!(item.value, PyValue::Int(_))
                                {
                                    Some("int_literal")
                                } else if name == "Int"
                                    && (item.origin == "field"
                                        || computed
                                            && item.realization.as_ref().is_some_and(
                                                |realization| {
                                                    port.proven_int_bounds(realization).is_some()
                                                },
                                            ))
                                {
                                    Some("int")
                                } else if name == "Int" && item.origin == "parameter" {
                                    Some("int_parameter")
                                } else {
                                    None
                                }
                                .map(str::to_owned),
                            );
                        }
                        let mut floats = Some(Vec::new());
                        for (child, item) in children.iter().zip(&inputs) {
                            match item.value {
                                _ if !_compiled_float_literal(records, child)? => {
                                    floats = None;
                                    break;
                                }
                                PyValue::Float(number) if number.is_finite() => {
                                    if let Some(floats) = &mut floats {
                                        floats.push(number);
                                    }
                                }
                                _ => {
                                    floats = None;
                                    break;
                                }
                            }
                        }
                        let rows_both_sides = if role == "comparison" {
                            Some(reads_rows(&children, true)?)
                        } else {
                            None
                        };
                        let float_cell = if family == "mysql"
                            && role == "comparison"
                            && (token == "==" || token == "!=")
                            && input(0)?
                                .realization
                                .as_ref()
                                .is_some_and(|realization| realization.tag == "Float")
                        {
                            _compiled_float_cell(port, records, &current)?
                        } else {
                            None
                        };
                        Some(
                            port.resolved_row_realization(
                                family,
                                role,
                                token,
                                tag,
                                &nullable,
                                &realizations,
                                inputs.iter().all(|item| item.origin == "field"),
                                Some(origins.as_slice()),
                                floats.as_deref(),
                                rows_both_sides,
                                float_cell.as_ref(),
                                mysql_checked.contains(&current),
                                mysql_remainders.contains(&current),
                                mysql_floats.contains(&current),
                            )
                            .map_err(_raised)?,
                        )
                    }
                };
            }
            if kind == "operation" {
                let logical = get("logical")?;
                need(
                    if collect {
                        logical.is_pair("collection", typed.nullability.value())
                    } else {
                        logical.is_pair(&typed.resolved_type.name, typed.nullability.value())
                    },
                    "SEMANTIC_LOGICAL",
                )?;
            }
            need(actual.nested == nested, "SEMANTIC_COLLECT")?;
            let same_operator = match (&actual.operator, &operator) {
                (None, None) => true,
                (Some((role, token)), Some(expected)) => expected.is_pair(role, token),
                _ => false,
            };
            need(
                *actual.value_type == *typed
                    && actual.origin == origin
                    && actual.parameters == type_parameters
                    && actual.introduction == introduction
                    && actual.nulling == nulling
                    && port.same_value(&actual.value, &expected_value)?
                    && same_operator
                    && actual.operands.len() == children.len()
                    && actual
                        .operands
                        .iter()
                        .zip(&children)
                        .all(|(ours, theirs)| **ours == *theirs),
                "SEMANTIC_DERIVATION",
            )?;
            if physical_required && nested.is_none() {
                let observed = actual.require_realization()?;
                let Some(realization) = &realization else {
                    return Err(SchemaError::Python("ValueError"));
                };
                need(
                    matches!(
                        (&observed.nullable, &realization.nullable),
                        (BoolOrStr::Bool(_), BoolOrStr::Bool(_))
                            | (BoolOrStr::Str(_), BoolOrStr::Str(_))
                    ) && observed.proven_int_range.is_some()
                        == realization.proven_int_range.is_some(),
                    "SEMANTIC_REALIZATION",
                )?;
                // The proven Int range feeds every later arithmetic proof.
                need(
                    observed.tag == realization.tag
                        && observed.binding == realization.binding
                        && observed.obligation == realization.obligation
                        && observed.proven_int_range == realization.proven_int_range
                        && _canonical(&_realization_json(&observed))?
                            == _canonical(&_realization_json(realization))?,
                    "SEMANTIC_REALIZATION",
                )?;
            } else {
                need(actual.realization.is_none(), "SEMANTIC_LOGICAL_ONLY")?;
            }
            checked.insert(current);
        }
    }
    need(
        checked.len() == by_address.len() && by_address.keys().all(|a| checked.contains(a)),
        "SEMANTIC_NULL",
    )?;
    for record in records.values() {
        if record.address.kind != "expression_block_use" {
            continue;
        }
        let operation = _compiled_at_value(records, record.get("operation")?)?;
        let role = _compiled_tuple(operation.get("operator")?)?
            .first()
            .ok_or(SchemaError::Python("IndexError"))?;
        if !_is_str(role, "relation_membership") {
            continue;
        }
        // Membership pairs the left value with the producer's one column.
        let mut columns = Vec::new();
        for r in records.values() {
            if r.address.kind == "port" && r.get("owner")? == record.get("producer")? {
                columns.push(fact_of(r.get("source")?)?);
            }
        }
        let left = fact_of(
            _compiled_tuple(operation.get("operands")?)?
                .first()
                .ok_or(SchemaError::Python("IndexError"))?,
        )?;
        need(
            columns.len() == 1
                && left.value_type.resolved_type == columns[0].value_type.resolved_type,
            "SEMANTIC_TYPE",
        )?;
        if executable.contains(&operation.address) {
            let pair = match (&left.realization, &columns[0].realization) {
                (Some(left), Some(column)) => [Arc::clone(left), Arc::clone(column)],
                _ => return _compiled_fail("COMPILED_SEMANTIC_DOMAIN"),
            };
            let resolved = port.resolved_membership_realization(
                family,
                "Bool",
                &BoolOrStr::Bool(true),
                &pair,
                false,
            );
            need(
                resolved.is_ok()
                    && !(family == "mysql"
                        && _compiled_float_membership(records, record, &left.value_type)?),
                "SEMANTIC_DOMAIN",
            )?;
        }
    }
    let effects = &crate::_project::project_joined_row_filter::_SQL_ROW_RETENTION_EFFECTS;
    let mut expected_retention = Vec::new();
    for (address, record) in records {
        if address.kind == "row" && !record.get("predicate")?.is_none() {
            expected_retention.push(address);
        }
    }
    need(
        value.retention.len() == expected_retention.len()
            && value.retention.iter().zip(&expected_retention).all(
                |((address, retained), expected)| {
                    **address == ***expected
                        && retained.len() == effects.len()
                        && retained
                            .iter()
                            .zip(effects.iter())
                            .all(|(ours, theirs)| Arc::ptr_eq(ours, theirs) || ours == theirs)
                },
            ),
        "SEMANTIC_RETENTION",
    )?;
    need(unique_reads, "SEMANTIC_DOMAIN")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::_project::module_semantic_fact_preservation::merge_in_source_order;

    #[test]
    fn raised_keeps_the_class_and_python_message() {
        assert_eq!(_raised("KeyError"), SchemaError::Python("KeyError"));
        assert_eq!(_raised("ValueError"), SchemaError::Python("ValueError"));
        assert_eq!(
            _raised("ValueError: scalar call arity"),
            SchemaError::Raised("ValueError", "scalar call arity")
        );
        assert_eq!(
            _raised("float result outside finite range"),
            SchemaError::Raised("ValueError", "float result outside finite range")
        );
    }

    fn at(code: &str, path: &str, line: i64, column: i64) -> Arc<Diagnostic> {
        Arc::new(Diagnostic::new(
            code,
            Severity::Error,
            code.to_owned(),
            Arc::new(SourceLocation::new(
                Some(path.into()),
                line,
                column,
                None,
                None,
            )),
            None,
        ))
    }

    fn codes(diagnostics: &[Arc<Diagnostic>]) -> Vec<&str> {
        diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect()
    }

    #[test]
    fn merge_places_each_later_before_the_first_written_after_it() {
        let own = [at("a", "m.pto", 2, 1), at("b", "m.pto", 5, 1)];
        let later = [
            at("x", "m.pto", 1, 9),
            at("y", "m.pto", 3, 1),
            at("z", "n.pto", 1, 1),
        ];
        // `z` is in another file: it stops the merge and trails with what follows it.
        assert_eq!(
            codes(&merge_in_source_order(&own, &later)),
            ["x", "a", "y", "b", "z"]
        );
        let later = [at("z", "n.pto", 1, 1), at("y", "m.pto", 3, 1)];
        assert_eq!(
            codes(&merge_in_source_order(&own, &later)),
            ["a", "b", "z", "y"]
        );
        // A diagnostic at the same position stays after the authored one.
        assert_eq!(
            codes(&merge_in_source_order(&own, &[at("s", "m.pto", 2, 1)])),
            ["a", "s", "b"]
        );
    }

    #[test]
    fn compiled_row_reads_and_signed_literals() {
        let address = |kind: &str, position| Address::new(kind, position);
        let operation = |operator: &str, operands: Vec<Address>| Record {
            address: address("operation", 0),
            values: vec![
                Value::Tuple(vec![
                    Value::Str("unary".into()),
                    Value::Str(operator.into()),
                ]),
                Value::Tuple(operands.into_iter().map(Value::Address).collect()),
                Value::None,
                Value::None,
            ],
        };
        let mut records: _CompiledRecords = IndexMap::new();
        let mut put = |position, mut record: Record| {
            record.address.position = position;
            records.insert(Arc::new(record.address.clone()), Arc::new(record));
        };
        put(0, operation("-", vec![address("literal", 0)]));
        put(1, operation("-", vec![address("operation", 0)]));
        put(2, operation("not", vec![address("parameter_read", 0)]));
        put(3, operation("-", vec![address("read", 0)]));
        put(4, operation("-", vec![]));
        let literal = Record {
            address: address("literal", 0),
            values: vec![Value::Str("Float".into()), Value::None, Value::None],
        };
        records.insert(Arc::new(literal.address.clone()), Arc::new(literal));
        // Neither leaf's fields are read; each must exist (`records[address]`).
        for leaf in [address("parameter_read", 0), address("read", 0)] {
            let record = Record {
                address: leaf.clone(),
                values: Vec::new(),
            };
            records.insert(Arc::new(leaf), Arc::new(record));
        }
        let reads = |position| _compiled_reads_row(&records, &address("operation", position));
        assert!(!reads(1).unwrap() && !reads(2).unwrap());
        assert!(reads(3).unwrap() && reads(4).unwrap());
        assert!(_compiled_float_literal(&records, &address("operation", 1)).unwrap());
        assert!(!_compiled_float_literal(&records, &address("operation", 2)).unwrap());
        let call = |role: &str, token: &str, operand: Address| Record {
            values: vec![
                Value::Tuple(vec![Value::Str(role.into()), Value::Str(token.into())]),
                Value::Tuple(vec![Value::Address(operand)]),
                Value::Tuple(vec![
                    Value::Str("Float".into()),
                    Value::Str("nullable".into()),
                ]),
                Value::None,
            ],
            address: address("operation", 0),
        };
        for (position, role, token, operand) in [
            (5, "scalar_call", "round", address("read", 0)),
            (6, "scalar_call", "round", address("operation", 5)),
            (7, "scalar_call", "round", address("operation", 6)),
            (8, "arithmetic", "/", address("operation", 6)),
            (10, "scalar", "scalar", address("read", 0)),
        ] {
            let mut record = call(role, token, operand);
            record.address.position = position;
            records.insert(Arc::new(record.address.clone()), Arc::new(record));
        }
        let repeatable = |token, tag, position| {
            let operand = [address("operation", position)];
            compiled_repeatable_operands(&records, token, tag, &operand).unwrap()
        };
        let rounds = |position| repeatable("round", "Float", position);
        assert!(rounds(0) && rounds(3) && rounds(5) && rounds(6));
        // A header parameter, a third level of copies and another relation.
        assert!(!rounds(2) && !rounds(7) && !rounds(8) && !rounds(10));
        assert!(!repeatable("lpad", "Float", 0) && !repeatable("round", "Decimal", 0));
        // `records[address]` of a missing record is Python's KeyError.
        assert!(_compiled_reads_row(&records, &address("operation", 9)).is_err());
    }

    #[test]
    fn compiled_on_trees_ordered_values_and_json() {
        use pietto_semantic::semantic::model::EffectiveNullability;
        let address = |kind: &str, position| Address::new(kind, position);
        let a = |kind: &str, position| Value::Address(address(kind, position));
        let mut records: _CompiledRecords = IndexMap::new();
        let mut put = |kind: &str, position, values: Vec<Value>| {
            let record = Record {
                address: address(kind, position),
                values,
            };
            records.insert(Arc::new(record.address.clone()), Arc::new(record));
        };
        // JOIN 0's `on` is operation 0 = and(operation 1, read 0); operation 2 is elsewhere.
        let mut join = vec![Value::None; 10];
        join[7] = a("operation", 0);
        put("join", 0, join);
        let and = |operands: Vec<Value>| {
            vec![
                Value::Tuple(vec![Value::str("binary"), Value::str("and")]),
                Value::Tuple(operands),
                Value::None,
                Value::None,
            ]
        };
        put("operation", 0, and(vec![a("operation", 1), a("read", 0)]));
        put("operation", 1, and(vec![]));
        put("operation", 2, and(vec![]));
        // `first` 0 under a global aggregate only, `first` 1 under both modes, `count` 2.
        let aggregate = |mode: &str, values: Vec<Value>| {
            let mut fields = vec![Value::None; 9];
            fields[3] = Value::str(mode);
            fields[6] = Value::Tuple(values);
            fields
        };
        let global = aggregate(
            "global",
            vec![a("aggregate_value", 0), a("aggregate_value", 1)],
        );
        put("aggregate", 0, global);
        put(
            "aggregate",
            1,
            aggregate("grouped", vec![a("aggregate_value", 1)]),
        );
        let value = |function: &str| {
            vec![
                Value::str(function),
                Value::Tuple(Vec::new()),
                Value::Tuple(Vec::new()),
                Value::None,
            ]
        };
        put("aggregate_value", 0, value("first"));
        put("aggregate_value", 1, value("first"));
        put("aggregate_value", 2, value("count"));
        let on = |position| _compiled_in_on(&records, &address("operation", position)).unwrap();
        assert!(on(1) && !on(2));
        assert!(_compiled_in_on(&records, &address("read", 0)).unwrap());
        let typed = compiled_nested_value();
        let ordered = |position| {
            let record = &records[&address("aggregate_value", position)];
            _ordered_value_type(&records, record, Some(Arc::clone(&typed))).unwrap()
        };
        assert_eq!(
            ordered(0).unwrap().nullability,
            EffectiveNullability::Nullable
        );
        assert!(ordered(1).is_none());
        assert!(Arc::ptr_eq(&ordered(2).unwrap(), &typed));
        // JSON: dicts in any key order, `true == 1`; `null` and bad text load as None.
        let load = |text: &str| _json_value(&Value::str(text));
        let (left, right) = (
            load(r#"{"a": 1, "b": [true]}"#),
            load(r#"{"b": [1], "a": 1.0}"#),
        );
        assert!(_json_eq(left.as_ref().unwrap(), right.as_ref().unwrap()));
        assert!(!_json_eq(
            left.as_ref().unwrap(),
            load(r#"{"a": 2, "b": [1]}"#).as_ref().unwrap()
        ));
        assert!(
            load("null").is_none() && load("{").is_none() && _json_value(&Value::None).is_none()
        );
    }

    #[test]
    fn name_lists() {
        let names = |items: &[&str]| {
            items
                .iter()
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(_and_list(&names(&["JOIN a"])), "JOIN a");
        assert_eq!(_and_list(&names(&["a", "b", "c"])), "a, b and c");
        assert_eq!(_or_list(&names(&["a", "b"])), "a or b");
    }
}
