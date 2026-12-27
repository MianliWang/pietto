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

use crate::_project::model::TYPED_NONE;
use crate::_project::module_semantic_fact_preservation::{
    CompletedRow, CompletedRows, awaited_rows,
};
use crate::py::{DefinitionOrValuesRelationDefEtcab6652, TableDefOrQueryDef};
use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Id, Node};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Conversion, Record, SchemaError, Value, aggregate_function, compiled_grouping_sets,
};
use pietto_semantic::semantic::aggregates::{
    ALWAYS_NONE, always_none_branch, contains_semantic_aggregate,
};
use pietto_semantic::semantic::decimal_quotients::{self, Fraction, Part};
use pietto_semantic::semantic::expressions::_reads_only_null;
use pietto_semantic::semantic::generators::is_argument_let;
use pietto_semantic::semantic::habit_warnings::_nodes;
use pietto_semantic::semantic::window_stages::{WrittenStage, settle_stage_diagnostics, stage_key};
use std::collections::{HashMap, HashSet};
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
                    &crate::_project::project_final_outputs::existing_outputs(&facts),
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
                Source::ProjectNoJoinGroupedOutput(_) => {
                    // Keep all sibling leaves, including keys and arguments without predicates.
                    if let Some(predicate) = root.predicate_expressions.iter().find(|record| {
                        Arc::ptr_eq(&record.owner, &root.owner)
                            && record.context == item.raw()
                            && record.authored == ast.get(item).expression
                    }) {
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
    /// The proof of each order that a result depends on.
    pub order_proofs: Vec<crate::_project::project_total_order::ProjectOrderProof>,
    pub verification: std::sync::Arc<
        crate::_project::project_phase62_verification::ProjectPhase62VerificationResult,
    >,
    pub completion: std::sync::Arc<crate::_project::project_completion::ProjectCompletion>,
    pub effective_outputs:
        std::sync::Arc<crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion>,
    pub join_conditions: crate::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion,
    pub declarations: pietto_semantic::semantic::analyzer::CheckedDeclarations,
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
        mut semantic_result: Arc<crate::_project::model::ProjectSemanticResult>,
    ) -> Result<Arc<Self>, pyvalue::PyError> {
        let _frames = pietto_semantic::semantic::expressions::PythonFrames::enter(2); // py: `__init__`, `__post_init__`
        use crate::_project::project_final_outputs::{
            ProjectEffectiveOutputCompletionEntry as E, completed_set_admission_diagnostics,
        };
        use crate::_project::project_reliances::fan_out;
        use pietto_ast::ast_nodes::Expr;
        if semantic_result.compilation_mode
            != crate::_project::module_carrier::ProjectCompilationMode::ExplicitModules
        {
            return Err(crate::_project::model::type_error(
                "Completed Project semantics require exact concrete roots.",
            ));
        }
        let source_diagnostics = _source_connector_diagnostics(ast, shadows, &semantic_result);
        let mut rows = CompletedRows::new();
        let (verification, completion, effective_outputs) = loop {
            let verification = _build_phase62_verification(ast, &semantic_result)?;
            let join_conditions =
                crate::_project::project_join_conditions::build_project_join_conditions(
                    ast,
                    &verification.root.join_regions.uses,
                );
            let completion =
                crate::_project::project_completion::build_project_completion(ast, &verification)?;
            let filters =
                crate::_project::project_joined_row_filter::build_project_joined_row_filters(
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
            // A read that types its column before completion is typed again with the row that
            // completion has found, so each round ends one more relation of a chain of them.
            let Some(typed) =
                _with_completed_rows(ast, &semantic_result, &effective_outputs, &mut rows)?
            else {
                break (verification, completion, effective_outputs);
            };
            semantic_result = typed;
        };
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
        let declarations = _checked_declarations(ast, shadows, &semantic_result);
        let mut reported = _final_diagnostics(
            ast,
            &declarations.diagnostics,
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
        let mut ordered = crate::_project::ordered_value_facts::ordered_value_project_diagnostics(
            ast,
            &semantic_result,
            &effective_outputs,
            &reported,
        );
        let earlier: Vec<_> = (reported.iter())
            .chain(ordered.iter().map(|(_, error)| error))
            .cloned()
            .collect();
        let order_proofs = crate::_project::project_total_order::project_order_proofs(
            ast,
            &semantic_result,
            &effective_outputs,
            &earlier,
            None,
        );
        ordered.extend(order_proofs.iter().filter_map(|proof| {
            let error = Arc::clone(proof.keys.as_ref().err()?);
            let owner = crate::_project::module_catalog::occ_def_raw(&proof.owner.definition);
            Some((pietto_semantic::py::span(ast, owner).clone(), error))
        }));
        // An aggregate that adds a stored row more than once.
        for entry in effective_outputs.entries.iter().filter_map(E::concrete) {
            let read = |_: &Expr| true;
            let (_, refusals) = fan_out(ast, &effective_outputs.base, &entry, &read)?;
            let owner = crate::_project::module_catalog::occ_def_raw(&entry.owner().definition);
            let span = pietto_semantic::py::span(ast, owner);
            ordered.extend(refusals.into_iter().map(|error| (span.clone(), error)));
        }
        let earlier: Vec<_> = (reported.iter())
            .chain(ordered.iter().map(|(_, error)| error))
            .cloned()
            .collect();
        ordered.extend(crate::_project::project_total_order::project_totalled_keys(
            ast,
            &semantic_result,
            &effective_outputs,
            &earlier,
        ));
        // Reporting these during name normalization would skip checking the
        // relations that implement the total, including the original WHERE.
        for input in semantic_result
            .modules
            .iter()
            .filter_map(|m| m.parsed_input.as_ref())
        {
            for query in &input.model_reads.totals {
                ordered.extend(
                    query
                        .diagnostics(&reported)
                        .map(|error| (query.span.clone(), error)),
                );
            }
        }
        // A fallback without a cause adds nothing beside an order proof's error inside its
        // relation (a `let:` order key), as beside an earlier stage's (`_final_diagnostics`).
        let kept: Vec<_> = reported
            .iter()
            .filter(|diagnostic| !_bare_fallback_beside(ast, diagnostic, &ordered))
            .cloned()
            .collect();
        let mut diagnostics = _in_source_order(ast, &kept, &ordered);
        let stages: Vec<WrittenStage> = (effective_outputs.entries.iter())
            .filter_map(|entry| {
                let owner = entry.owner();
                let private = owner.identity.declared_name.as_str();
                let definition = crate::_project::module_catalog::occ_def_raw(&owner.definition);
                Some(WrittenStage::new(
                    ast,
                    definition,
                    private,
                    stage_key(private)?,
                    owner.identity.module_path.as_str().map(str::to_owned),
                    pietto_semantic::py::span(ast, definition),
                ))
            })
            .collect();
        settle_stage_diagnostics(ast, &stages, &mut diagnostics);
        pietto_semantic::semantic::member_reads::show_let_names(&mut diagnostics);
        // The author wrote each query as one SELECT: what is said of the others that a measure plan
        // makes of it is no more than an error.
        let modules = &semantic_result.modules;
        let mut parsed = modules
            .iter()
            .filter_map(|module| module.parsed_input.as_ref());
        if let Some(reported) = parsed.find_map(|input| input.model_reads.reported.clone()) {
            diagnostics.retain(|item| {
                item.severity == Severity::Error && !reported.iter().any(|known| known == item)
            });
            diagnostics.splice(0..0, reported.iter().cloned());
        }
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
            order_proofs,
            verification,
            completion,
            effective_outputs,
            join_conditions,
            declarations,
            diagnostics,
        }))
    }
}

/// `semantic_result` with the rows of `effective_outputs` that its `collect`, `scalar` and `in`
/// reads wait for, added to `rows`; None where no read waits for a row that is known now.
fn _with_completed_rows(
    ast: &mut Ast,
    semantic_result: &crate::_project::model::ProjectSemanticResult,
    effective_outputs: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
    rows: &mut CompletedRows,
) -> Result<Option<Arc<crate::_project::model::ProjectSemanticResult>>, pyvalue::PyError> {
    use crate::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry as Entry;
    let (Some(facts), Some(attribution)) = (
        &semantic_result.module_semantic_facts,
        &semantic_result.module_attribution_facts,
    ) else {
        return Ok(None);
    };
    let awaited: HashSet<&Arc<_>> = awaited_rows(ast, facts).collect();
    if awaited.is_empty() {
        return Ok(None);
    }
    let known = rows.len();
    rows.extend(effective_outputs.entries.iter().filter_map(|entry| {
        let owner = entry.owner();
        let row = awaited
            .contains(&owner)
            .then(|| entry.concrete())
            .flatten()?;
        let row = CompletedRow {
            schema: crate::_project::project_final_outputs::_entry_schema(&row),
            ordering: match row {
                Entry::ProjectCompletedEffectiveOutput(output) => output.ordering.clone(),
                _ => None,
            },
        };
        Some((owner, row))
    }));
    if rows.len() == known {
        return Ok(None);
    }
    let parse_result = Arc::clone(&attribution._authority.parse_result);
    crate::_project::model::with_module_facts(ast, &parse_result, semantic_result.clone(), rows)
        .map(Some)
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
        let mut diagnostics = _without_latest_rows(ast, &semantic_result, &unique);
        // The roots have those of the project whose queries were one SELECT each.
        let mut parsed = semantic_result.modules.iter();
        let warned = parsed.any(|module| {
            (module.parsed_input.as_ref()).is_some_and(|input| input.model_reads.reported.is_some())
        });
        if !warned {
            let warnings = pietto_semantic::semantic::typed_places::keeping_none(|| {
                crate::_project::project_warnings::project_warnings(
                    ast,
                    &semantic_result,
                    &effective_outputs,
                    &roots.declarations,
                    &diagnostics,
                )
            });
            diagnostics = _with_warnings(&modules, &diagnostics, warnings);
        }
        let single_matches = crate::_project::project_single_match::ProjectSingleMatchSet::new(
            ast,
            &effective_outputs,
            single_match_requests.clone(),
        );
        let fresh: Vec<_> = single_matches
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                let known = |kept| Arc::ptr_eq(kept, diagnostic) || warned && kept == *diagnostic;
                !diagnostics.iter().any(known)
            })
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

/// `diagnostics` with each of `warnings` before the first later diagnostic of its module or,
/// where its module has none, before the first diagnostic of a later module in `module_paths`.
fn _with_warnings(
    module_paths: &[pyvalue::PyStr],
    diagnostics: &[Arc<Diagnostic>],
    warnings: Vec<Arc<Diagnostic>>,
) -> Vec<Arc<Diagnostic>> {
    if warnings.is_empty() {
        return diagnostics.to_vec();
    }
    let order: indexmap::IndexSet<_> = module_paths.iter().collect();
    let rank =
        |item: &Diagnostic| (item.location.path.as_ref()).and_then(|path| order.get_index_of(path));
    let start = |item: &Diagnostic| (item.location.line, item.location.column);
    let mut own: IndexMap<Option<&pyvalue::PyStr>, Vec<usize>> = IndexMap::new();
    // Where the first diagnostic of a module after each rank stands.
    let mut later: Vec<usize> = Vec::new();
    for (index, item) in diagnostics.iter().enumerate() {
        own.entry(item.location.path.as_ref())
            .or_default()
            .push(index);
        if let Some(rank) = rank(item) {
            later.resize(later.len().max(rank), index);
        }
    }
    let mut placed: Vec<(usize, Arc<Diagnostic>)> = Vec::with_capacity(warnings.len());
    let mut warnings: Vec<_> = (warnings.into_iter())
        .map(|item| (rank(&item).unwrap_or(module_paths.len()), item))
        .collect();
    warnings.sort_by_key(|(rank, item)| (*rank, start(item)));
    // Both lists of one module go forward together: a later warning stands no earlier.
    let mut module = None;
    let mut seen = 0;
    for (rank, warning) in warnings {
        let path = warning.location.path.clone();
        if module.as_ref() != Some(&path) {
            seen = 0;
        }
        let position = match own.get(&path.as_ref()) {
            Some(own) => {
                while own
                    .get(seen)
                    .is_some_and(|index| start(&diagnostics[*index]) <= start(&warning))
                {
                    seen += 1;
                }
                match own.get(seen) {
                    Some(index) => *index,
                    None => own.last().map_or(0, |index| index + 1),
                }
            }
            None => later.get(rank).copied().unwrap_or(diagnostics.len()),
        };
        module = Some(path);
        placed.push((position, warning));
    }
    placed.sort_by_key(|(position, _)| *position);
    let mut placed = placed.into_iter().peekable();
    let mut result = Vec::with_capacity(diagnostics.len() + placed.len());
    for index in 0..=diagnostics.len() {
        while let Some((_, warning)) = placed.next_if(|(position, _)| *position == index) {
            result.push(warning);
        }
        result.extend(diagnostics.get(index).cloned());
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

/// The fallback of an aggregated relation with such a `let`, which no conditional of an output reads.
const _NONE_LET: &str = "A `let` that is None in every row has no type here: remove it, and write \
     `None` where it is read";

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
/// fallback without a proven cause and one of `ordered`, each with its relation's span, is an
/// error of that relation.
pub fn _bare_fallback_beside(
    ast: &Ast,
    diagnostic: &std::sync::Arc<pietto_diag::errors::Diagnostic>,
    ordered: &[(
        pietto_ast::ast_nodes::Span,
        std::sync::Arc<pietto_diag::errors::Diagnostic>,
    )],
) -> bool {
    diagnostic.code == "PIE-S2333"
        && (diagnostic.message.starts_with(_BARE_FALLBACK)
            || diagnostic.message.ends_with(TYPED_NONE)
            || diagnostic.message == _NONE_LET
            || diagnostic.message == _sentence(ALWAYS_NONE))
        && ordered.iter().any(|(relation, _)| {
            pietto_semantic::semantic::analyzer::_within(
                ast,
                &diagnostic.location,
                relation.clone(),
            )
        })
}

/// py: `_project/project_completed_semantics.py:1064`. Also whether the fallback names no cause
/// of its own (it may still name an output a project leaves without a type, `_none_read` and
/// `_untyped_form`). A cause stands alone and at the place it concerns; only a fallback without one
/// says that the relation is unavailable.
pub fn _fallback_diagnostic(
    ast: &Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    outputs: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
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
        Occ::Definition(Definition::SourceDef(id)) if ast.get(*id).shape_name.is_none() => {
            Some(_unavailable_at(
                &span,
                format!(
                    "Source {name} has no shape, which a project needs to type its rows: write `source {name}: <shape> = ...`"
                ),
            ))
        }
        _ => _fanout_cause(ast, entry)?,
    };
    let bare = cause.is_none();
    let definition = match &owner.definition {
        Occ::Definition(Definition::TableDef(id)) => Some(TableDefOrQueryDef::TableDef(*id)),
        Occ::Definition(Definition::QueryDef(id)) => Some(TableDefOrQueryDef::QueryDef(*id)),
        _ => None,
    };
    let form = definition.filter(|_| bare).and_then(|definition| {
        let (items, lets) = match definition {
            TableDefOrQueryDef::TableDef(id) => (&ast.get(id).select_items, ast.get(id).let_clause),
            TableDefOrQueryDef::QueryDef(id) => (&ast.get(id).select_items, ast.get(id).let_clause),
        };
        _none_read(ast, &owner, &definition, outputs)
            .or_else(|| _untyped_form(ast, items, lets))
            .or_else(|| _one_row_order(ast, &definition))
    });
    let cause = cause.unwrap_or_else(|| {
        let (span, message) = form.unwrap_or_else(|| (span, format!("{_BARE_FALLBACK}{name}")));
        _unavailable_at(&span, message)
    });
    Ok((cause, bare))
}

/// PIE-S2333 at `span`.
fn _unavailable_at(
    span: &pietto_ast::ast_nodes::Span,
    message: String,
) -> std::sync::Arc<pietto_diag::errors::Diagnostic> {
    Arc::new(Diagnostic::new(
        "PIE-S2333",
        Severity::Error,
        message,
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

/// `cause` as a sentence of its own.
fn _sentence(cause: &str) -> String {
    let mut chars = cause.chars();
    chars
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(chars)
        .collect()
}

/// The way past a refusal that only a project makes, in every message that names it: a single
/// file refuses the forms that only a project has (docs/language.md, Single files and projects),
/// so the way is there only for a source without them.
pub const SINGLE_FILE: &str = "emit from a single file, unless the source uses a form that it \
     refuses, such as an imported name, a header parameter or `in` a relation";

/// What a relation says at its first read of an input's output that is only None, outside the
/// WHERE clause, which may test one, and but for an output that only passes one on, which completes
/// without a JOIN and a DISTINCT. A sort key that is another output of that name reads none.
fn _none_read(
    ast: &Ast,
    owner: &Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    definition: &TableDefOrQueryDef,
    outputs: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletion,
) -> Option<(pietto_ast::ast_nodes::Span, String)> {
    use crate::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
    let reads = (outputs.dependencies.iter()).filter(|read| Arc::ptr_eq(&read.consumer, owner));
    let inputs: Vec<_> = reads
        .filter_map(|read| {
            let name = match &read.evidence {
                Evidence::ProjectResolvedModuleRelationReference(from) => {
                    let from = ast.get(from.reference.from_clause);
                    from.binding_name.as_ref().unwrap_or(&from.source_name)
                }
                Evidence::ProjectRelationBindingOccurrence(binding) => &binding.name,
                _ => return None,
            };
            let entry = (outputs.entries.iter())
                .find(|entry| Arc::ptr_eq(&entry.owner(), &read.target))?
                .concrete()?;
            let schema = crate::_project::project_final_outputs::_entry_schema(&entry);
            Some((name.clone(), schema))
        })
        .collect();
    let (test, items, order, joined) = match *definition {
        TableDefOrQueryDef::TableDef(id) => {
            let node = ast.get(id);
            let joined = !node.join_clauses.is_empty() || node.distinct_clause.is_some();
            (
                node.where_clause,
                &node.select_items,
                node.order_by_clause,
                joined,
            )
        }
        TableDefOrQueryDef::QueryDef(id) => {
            let node = ast.get(id);
            let joined = !node.join_clauses.is_empty() || node.distinct_clause.is_some();
            (
                node.where_clause,
                &node.select_items,
                node.order_by_clause,
                joined,
            )
        }
    };
    let test: Vec<_> = test.map(Id::raw).into_iter().collect();
    let mut tests: HashSet<_> = _nodes(ast, &test).into_iter().collect();
    if !joined {
        tests.extend(items.iter().map(|item| ast.get(*item).expression.raw()));
    }
    for key in order.into_iter().flat_map(|clause| &ast.get(clause).items) {
        let key = ast.get(*key).expression;
        if let pietto_ast::ast_nodes::Expr::NameExpr(name) = key
            && items.iter().any(|item| {
                let item = ast.get(*item);
                item.alias.as_ref() == Some(&ast.get(name).name)
            })
        {
            tests.insert(key.raw());
        }
    }
    let definition = crate::_project::module_catalog::occ_def_raw(&owner.definition);
    (_nodes(ast, &[definition]).into_iter())
        .filter(|node| !tests.contains(node))
        .find_map(|node| {
            let (input, column) = match ast.node(node) {
                Node::NameExpr(read) => (None, &read.name),
                Node::DottedNameExpr(read) => match &read.parts[..] {
                    [input, column] => (Some(input), column),
                    _ => return None,
                },
                _ => return None,
            };
            (inputs.iter())
                .filter(|(name, _)| input.is_none_or(|input| input == name))
                .find_map(|(name, schema)| schema.fields.get(column)?.none_read(name))
                .map(|message| (pietto_semantic::py::span(ast, node).clone(), message))
        })
}

/// What a relation says at its first `None` output, which a project leaves without a type, so that
/// its completion fails without an error of its own; with an aggregate also at the first value of
/// a conditional or of a `let` that is None in every row.
fn _untyped_form(
    ast: &Ast,
    select_items: &[pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>],
    let_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetClause>>,
) -> Option<(pietto_ast::ast_nodes::Span, String)> {
    let bindings = let_clause.map_or(&[][..], |clause| &ast.get(clause).bindings);
    let lets: IndexMap<String, pietto_ast::ast_nodes::Expr> = (bindings.iter())
        .map(|binding| (ast.get(*binding).name.clone(), ast.get(*binding).expression))
        .collect();
    let grouped = (select_items.iter())
        .any(|item| contains_semantic_aggregate(ast, ast.get(*item).expression));
    let found = select_items.iter().find_map(|item| {
        let output = ast.get(*item).expression;
        let (at, message) = if _reads_only_null(ast, output, &lets) {
            let message = format!("A None output has no type in a project: {TYPED_NONE}");
            (output, message)
        } else {
            let value = always_none_branch(ast, output, Some(&lets)).filter(|_| grouped)?;
            (value, _sentence(ALWAYS_NONE))
        };
        Some((at, message))
    });
    let none = || {
        let binding = *(bindings.iter().filter(|_| grouped))
            .find(|item| _reads_only_null(ast, ast.get(**item).expression, &lets))?;
        let message = if is_argument_let(ast, binding) {
            _sentence(ALWAYS_NONE)
        } else {
            _NONE_LET.to_owned()
        };
        Some((ast.get(binding).expression, message))
    };
    let (at, message) = found.or_else(none)?;
    Some((pietto_semantic::py::span(ast, at.raw()).clone(), message))
}

/// What a relation says at the ORDER BY of its one aggregated row, which a project refuses.
fn _one_row_order(
    ast: &Ast,
    definition: &crate::py::TableDefOrQueryDef,
) -> Option<(pietto_ast::ast_nodes::Span, String)> {
    use crate::_project::project_joined_aggregation::{_mode, ProjectJoinedAggregationMode};
    let clause = match *definition {
        crate::py::TableDefOrQueryDef::TableDef(id) => ast.get(id).order_by_clause,
        crate::py::TableDefOrQueryDef::QueryDef(id) => ast.get(id).order_by_clause,
    }?;
    (_mode(ast, definition) == ProjectJoinedAggregationMode::Global).then(|| {
        (
            ast.get(clause).span.clone(),
            "An aggregate without `group by` gives one row, which a project does not order: \
             remove the `order by`"
                .to_owned(),
        )
    })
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
/// relation's own aggregate rows, at the first aggregate that reads them.
pub fn _fanout_cause(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
) -> Result<Option<Arc<Diagnostic>>, pyvalue::PyError> {
    use crate::_project::project_joined_aggregation::ProjectJoinedAggregationNonConcreteReason as Reason;
    // Fan-out is the refusal's root only when no other issue precedes it in the reason
    // ladder; a mixed projection (PIE-S2312) reports its fan-out at each aggregate instead.
    let aggregation = match _refused_aggregation(entry) {
        Some(aggregation) if aggregation.reason == Reason::AggregateAlgebraRequired => aggregation,
        Some(aggregation) if aggregation.reason == Reason::IntrinsicGrainNonConcrete => {
            return Ok(_unnamed_rows_cause(ast, &aggregation));
        }
        _ => return Ok(None),
    };
    let risky = _fanout_linkages(&aggregation);
    let Some(first) = risky.first() else {
        return Ok(None);
    };
    if let Some(cause) = _listed_texts_cause(ast, first, "PIE-S2333") {
        return Ok(Some(cause));
    }
    let clause = _fanout_clause(ast, &risky)?;
    // PIE-S2333 names a cause only when it names a JOIN or a remedy, then the route that a
    // single file's PIE-S2381 gives.
    Ok((clause != _REPEATED_ROWS).then(|| {
        _unavailable_at(
            &ast.get(first.aggregate.call).span,
            format!(
                "{}{}",
                _sentence(&clause),
                pietto_semantic::semantic::join_fanout::TWO_LEVEL_ROUTE
            ),
        )
    }))
}

/// The refusal of an aggregate that lists the texts of rows which a JOIN repeats, with ways for a
/// text, as a single file's.
fn _listed_texts_cause(
    ast: &pietto_ast::ast_nodes::Ast,
    linkage: &crate::_project::project_joined_aggregation::ProjectJoinedAggregateGrainLinkage,
    code: &str,
) -> Option<Arc<Diagnostic>> {
    use crate::_project::project_once::Reader;
    let filter = &linkage.aggregate.input_filter;
    let site = pietto_ast::ast_nodes::Expr::CallExpr(linkage.aggregate.call);
    if !pietto_semantic::semantic::total_order::once::lists_texts(ast, site) {
        return None;
    }
    let mut reads = filter.completion.reads();
    let reader = Reader::Joined(filter);
    let own = |asked: &pietto_ast::ast_nodes::Expr| *asked == site;
    let answers = reads.answers(ast, &filter.completion, reader, &own, &|_, _| None);
    let repeats = answers.first()?.1.as_ref().err()?;
    let owner = &filter.joined_semantics.row_source().region.ledger.owner;
    let owner = crate::_project::module_catalog::occ_def_raw(&owner.definition);
    let refused = reads.refused(ast, owner, site, repeats)?;
    Some(refused.diagnostic(ast, site, code))
}

/// Name what repeats the rows of an aggregate whose JOINs have an input without a key, as VALUES:
/// one of these JOINs, or a table behind them.
fn _unnamed_rows_cause(
    ast: &pietto_ast::ast_nodes::Ast,
    aggregation: &crate::_project::project_joined_aggregation::ProjectNonConcreteJoinedAggregation,
) -> Option<Arc<Diagnostic>> {
    use crate::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as Filter;
    use crate::_project::project_once::Reader;
    use pietto_semantic::semantic::total_order::once::{Cause, Side};
    let Filter::ProjectConcreteJoinedRowFilter(filter) = &aggregation.input_filter else {
        return None;
    };
    let completion = &filter.completion;
    let calls = |site: &pietto_ast::ast_nodes::Expr| {
        matches!(site, pietto_ast::ast_nodes::Expr::CallExpr(_))
    };
    let reader = Reader::Joined(filter);
    let mut reads = completion.reads();
    let answers = reads.answers(ast, completion, reader, &calls, &|_, _| None);
    let ledger = &filter.joined_semantics.row_source().region.ledger;
    let bindings = &ledger.bindings;
    let names = |sides: &[Side], or: bool| {
        let names: Vec<String> = (sides.iter())
            .filter_map(|side| Some(bindings.get(side.place)?.name.clone()))
            .collect();
        if or {
            _or_list(&names)
        } else {
            names.join(" and ")
        }
    };
    let (site, repeats) =
        (answers.iter()).find_map(|(site, answer)| Some((*site, answer.as_ref().err()?)))?;
    match &repeats.cause {
        Cause::Joins {
            repeated,
            repeating,
        } if !repeated.is_empty() && !repeating.is_empty() => Some(_unavailable_at(
            pietto_semantic::py::span(ast, site.raw()),
            format!(
                "The JOIN may show a row of {} once for each row of {}, and no key says that one \
                 alone matches: aggregate each side in a query of its own before the JOIN, or \
                 compare a whole key of {}",
                names(repeated, true),
                names(repeating, false),
                names(repeating, false),
            ),
        )),
        _ => {
            let owner = crate::_project::module_catalog::occ_def_raw(&ledger.owner.definition);
            let refused = reads.refused(ast, owner, site, repeats)?;
            Some(refused.diagnostic(ast, site, "PIE-S2333"))
        }
    }
}

/// py: `_project/project_completed_semantics.py:1260`. The aggregates that may read rows a
/// JOIN repeats, in SELECT order.
pub fn _fanout_linkages(
    aggregation: &std::sync::Arc<
        crate::_project::project_joined_aggregation::ProjectNonConcreteJoinedAggregation,
    >,
) -> Vec<
    std::sync::Arc<crate::_project::project_joined_aggregation::ProjectJoinedAggregateGrainLinkage>,
> {
    aggregation
        .grain_linkages
        .iter()
        .filter(|linkage| !linkage.multiplicity_exposures.is_empty())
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
        _fanout_linkages(&aggregation)
    };
    let mut reported: Vec<Arc<Diagnostic>> = linkages
        .iter()
        .map(|linkage| {
            if let Some(cause) = _listed_texts_cause(ast, linkage, "PIE-S2381") {
                return Ok(cause);
            }
            // A cause that names no JOIN and no remedy is the bare one, as a single file's
            // PIE-S2381 states it, with its two-level route.
            let cause = _fanout_clause(ast, std::slice::from_ref(linkage))?;
            let span = &ast.get(linkage.aggregate.call).span;
            Ok(Arc::new(Diagnostic::new(
                "PIE-S2381",
                Severity::Error,
                format!(
                    "{}{}",
                    _sentence(&cause),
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
                // Of a conditional the value that a JOIN may repeat, as it is judged alone.
                let (factors, own) = match aggregation::refused_value(ast, linkage, unmatched_only)?
                {
                    Some((_, factors, own)) => (factors, own),
                    None => (
                        linkage.combined_seed.factors.to_vec(),
                        aggregation::own_dependencies(ast, aggregate, unmatched_only)?,
                    ),
                };
                let own = own
                    .iter()
                    .map(|fact| {
                        (
                            fact.determinants.iter().cloned().collect(),
                            fact.dependents.iter().cloned().collect(),
                        )
                    })
                    .collect();
                let unmatched = aggregation::unmatched_only_joins(ast, aggregate)?;
                Ok((factors.into_iter().collect(), own, unmatched))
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
                // An INNER or LEFT JOIN whose `on` matches a unique key of its target, or keeps
                // the latest row by one (asof), joins each row it reads at most once: it repeats
                // none of the rows the aggregate reads on its earlier side. A RIGHT or FULL JOIN
                // also keeps target rows without a match.
                let at_most_one =
                    matches!(join.kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Left)
                        && (join.condition.latest_one(ast)
                            || crate::_project::project_current_joins::current_forward_at_most_one(
                                &join.condition,
                            ));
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
    let read = crate::_project::project_joined_aggregation::refused_value(ast, first, true)?
        .map(|(fields, ..)| fields)
        .unwrap_or_default();
    let read = pietto_semantic::semantic::join_fanout::_read_from(&read);
    let cause = if repeated.is_empty() {
        format!("an aggregate may read {read}rows that a JOIN repeats")
    } else {
        let mut unique: Vec<String> = Vec::new();
        for name in repeated {
            if !unique.contains(&name) {
                unique.push(name);
            }
        }
        format!(
            "an aggregate may read {read}rows repeated by {}",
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
pub fn _checked_declarations(
    ast: &mut Ast,
    shadows: &pietto_semantic::_builtin_shadows::ShadowScope,
    semantic_result: &std::sync::Arc<crate::_project::model::ProjectSemanticResult>,
) -> pietto_semantic::semantic::analyzer::CheckedDeclarations {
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

/// py: `_project/project_completed_semantics.py:1733` (`declarations`: the diagnostics of
/// `_checked_declarations`).
#[allow(clippy::mutable_key_type)] // diagnostics hash by value; no lock is read
pub fn _final_diagnostics(
    ast: &mut Ast,
    declarations: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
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
        ProjectEffectiveOutputCompletionEntry as E, ProjectRelationOrderingNonConcreteReason,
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
    let refused_orders: HashMap<usize, Vec<Arc<Diagnostic>>> = orders
        .iter()
        .filter_map(|facts| match &facts.ordering {
            ProjectRelationOrderingResult::ProjectNonConcreteRelationOrdering(ordering)
                if ordering.reason == ProjectRelationOrderingNonConcreteReason::KeyUnresolved =>
            {
                let entry = match &facts.entry {
                    OrderEntry::ProjectExistingEffectiveOutput(entry) => {
                        Arc::as_ptr(entry) as usize
                    }
                    OrderEntry::ProjectCompletedEffectiveOutput(entry) => {
                        Arc::as_ptr(entry) as usize
                    }
                };
                let mut found = ordering.diagnostics.clone();
                found.sort_by_key(pietto_semantic::semantic::analyzer::_diagnostic_order);
                Some((entry, found))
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
    retained.extend(declarations.iter().cloned());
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
    // A scalar or Collect read of a relation that fails, and a captured field of one, say only
    // that its columns are not known; that relation reports its own failure.
    let mut unknown_columns: HashSet<Arc<Diagnostic>> = HashSet::new();
    let mut captured_owners: HashSet<usize> = HashSet::new();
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
                    unknown_columns.insert(Arc::clone(diagnostic));
                }
            }
            for (field, input) in &facts.awaited_captures {
                if terminals.contains_key(&at(input))
                    && let Some(crate::py::ValueTypeOrDiagnostic::Diagnostic(diagnostic)) =
                        facts.captured_value_types.get(field)
                {
                    unknown_columns.insert(Arc::clone(diagnostic));
                    captured_owners.insert(at(&entry.owner()));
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
                let orders = refused_orders.get(&(Arc::as_ptr(existing) as usize));
                let stops = joined_stops.get(&at(&existing.owner));
                for diagnostic in own
                    .iter()
                    .chain(orders.into_iter().flatten())
                    .chain(stops.into_iter().flatten())
                {
                    if !unknown_columns.contains(diagnostic) && retained_ids.insert(id(diagnostic))
                    {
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
                    && !unknown_columns.contains(diagnostic)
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
                errors.push(_unavailable_at(&ast.get(clause).span, _sentence(&cause)));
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
            && !captured_owners.contains(&at(&owner))
            // An Unnest whose field is untyped has its producer's error.
            && owner.unnest.is_none()
            && !unnest_owners.contains(&at(&owner))
        {
            let (fallback, bare) = _fallback_diagnostic(ast, entry, effective_outputs)?;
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
pub type _CompiledRecords = pietto_project_base::_project::project_compiled_schema::Records;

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

/// The one type of `arguments`: their own where they agree, and Decimal for Decimals and Ints.
fn _common_type(
    arguments: &[Arc<pietto_semantic::semantic::model::ValueType>],
) -> Option<&Arc<pietto_semantic::semantic::model::ResolvedType>> {
    let first = &arguments.first()?.resolved_type;
    if arguments.iter().all(|item| item.resolved_type == *first) {
        return Some(first);
    }
    let numbers = (arguments.iter())
        .all(|item| ["Decimal", "Int"].contains(&item.resolved_type.name.as_str()));
    (arguments.iter().map(|item| &item.resolved_type))
        .find(|item| numbers && item.name == "Decimal")
}

/// The type and value of each Int, Text or Timestamp literal among the operands of a call or a
/// branch: for a conditional, `coalesce` or `nullif`, whose Decimal type counts its digits, of one
/// that is written there; for any other function also of a `let`.
fn _static_values(
    records: &_CompiledRecords,
    operands: &[impl std::borrow::Borrow<Address>],
    facts: &[impl AsRef<CompiledScalarFact>],
    token: &str,
) -> _Compiled<Vec<Option<(String, crate::ports::PyValue)>>> {
    use crate::ports::PyValue;
    let named = !matches!(token, "if_else" | "coalesce" | "nullif");
    (operands.iter().zip(facts))
        .map(|(operand, fact)| {
            let fact = fact.as_ref();
            let literal = fact.origin == "literal"
                && matches!(
                    fact.value,
                    PyValue::Int(_) | PyValue::Str(_) | PyValue::Datetime(_)
                );
            let read = literal && (named || _compiled_written_literal(records, operand.borrow())?);
            Ok(read.then(|| {
                let tag = fact.value_type.resolved_type.name.clone();
                (tag, fact.value.clone())
            }))
        })
        .collect()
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
/// The type a written text takes beside a Date, Timestamp, UUID or enum in this test.
pub fn civil_literals(
    role: &str,
    token: &str,
    operands: &[&Arc<CompiledScalarFact>],
) -> Vec<Option<&'static str>> {
    // The Timestamp that `instant` reads and the origin of `date_bin`.
    let read = match (role, token) {
        ("scalar_call", "instant") => Some(0),
        ("scalar_call", "date_bin") => Some(2),
        _ => None,
    };
    if !(matches!(role, "comparison" | "between" | "membership")
        || role == "scalar_call" && token == "same_value"
        || read.is_some())
    {
        return vec![None; operands.len()];
    }
    if let Some(read) = read {
        return (operands.iter().enumerate())
            .map(|(index, fact)| {
                (index == read && fact.value_type.resolved_type.name == "Text")
                    .then_some("Timestamp")
            })
            .collect();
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
/// The value that `civil_literals` reads as a Date, Timestamp, UUID or enum label.
fn _civil_type(
    tag: &str,
    nullability: pietto_semantic::semantic::model::EffectiveNullability,
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    use pietto_semantic::semantic::model::TypeKind;
    let kind = if tag == ENUM {
        TypeKind::Enum
    } else {
        TypeKind::Builtin
    };
    _value_type(tag, kind, nullability)
}
/// The realization of the operand that `civil_literals` reads as `tag`. A label is held as the first
/// `enum` beside it that is not a bare None.
fn _civil_realization(
    port: &dyn crate::ports::CompletionPort,
    family: &str,
    tag: &str,
    literal: &CompiledScalarFact,
    operands: &[&Arc<CompiledScalarFact>],
) -> _Compiled<Arc<crate::ports::Realization>> {
    use pyvalue::json::Value as Json;
    if tag != ENUM {
        let none = &crate::ports::PyValue::None;
        return port.parameter_realization(family, tag, false, false, none, None);
    }
    let of = (operands.iter())
        .filter_map(|fact| fact.realization.as_ref())
        .find(|of| of.tag == ENUM && of.domain.contains_key("labels"));
    let Some(of) = of else {
        return _compiled_fail("COMPILED_LOGICAL_ONLY_FACT");
    };
    // Source checking saw the written label. A Text slot can now hold another value.
    let (crate::ports::PyValue::Str(text), Some(Json::Array(labels))) =
        (&literal.value, of.domain.get("labels"))
    else {
        return _compiled_fail("COMPILED_LOGICAL_ONLY_FACT");
    };
    let mut member = false;
    for label in labels {
        let Json::Str(name) = label else {
            return _compiled_fail("COMPILED_LOGICAL_ONLY_FACT");
        };
        member |= name == text;
    }
    if !member {
        return _compiled_fail("COMPILED_OPERATOR_TYPE");
    }
    Ok(Arc::new(crate::ports::Realization::new(
        ENUM,
        of.storage.clone(),
        crate::py::BoolOrStr::Bool(false),
        of.domain.clone(),
        None,
    )))
}
/// The name of the type of each `enum` in the compiled records, whichever it is: the domain of a
/// value has its labels.
const ENUM: &str = "Enum";

/// A NULL bound takes the tested value's type after the literal is read in context.
fn null_bound_type(
    value: &Arc<CompiledScalarFact>,
    other: &Arc<CompiledScalarFact>,
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    let source = match civil_literals("between", "", &[value, other]).as_slice() {
        [Some(_), _] => other,
        _ => value,
    };
    Arc::clone(&source.value_type)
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
/// nullable or unknown by the capture rule.
pub fn _captured(
    records: &_CompiledRecords,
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
            records,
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
            digits: typed.digits,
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
    let uses = records.with("expression_block_use", "operation", operation)?;
    let [r#use] = uses[..] else {
        return Err(SchemaError::Compiled(
            pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                "COMPILED_BLOCK_READ",
            ),
        ));
    };
    pietto_project_base::_project::project_compiled_schema::owned_ports(
        records,
        r#use.get("producer")?,
    )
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
        digits: Default::default(),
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
    let uses = records.with("expression_block_use", "operation", operation)?;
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
            digits: child.value_type.column_digits(),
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
        unique_order: None,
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

/// The declared digits of a window's value: those of the argument that `function` gives back; a
/// sum, an average and a count declare none.
fn _window_digits(
    function: &str,
    argument: Option<&std::sync::Arc<CompiledScalarFact>>,
) -> Option<(i64, i64)> {
    argument
        .filter(|_| !matches!(function, "sum" | "avg" | "count"))?
        .parameters
}

/// Whether `digits`, those of an Unnest field's column, are the digits of the collected `child`
/// that it reads: the declared ones or, of a computed Decimal, which declares none, the ones of
/// its value, where the statement writes it.
fn _forwards_digits(
    port: &dyn crate::ports::CompletionPort,
    family: &str,
    child: &CompiledScalarFact,
    digits: Option<(i64, i64)>,
) -> bool {
    match (child.parameters, &child.realization) {
        _ if child.value_type.resolved_type.name != "Decimal" => digits.is_none(),
        (None, None) => true,
        (None, Some(realization)) => port._decimal_parameters(family, realization) == digits,
        (declared, _) => declared == digits,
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
            digits: typed.digits,
        });
    }
    Arc::clone(typed)
}

/// py: `_project/project_completed_semantics.py:2663`. The operand a static Float fold reads, and
/// one that has the digits it writes beside a Decimal, as emission and plain verification read
/// them: a direct, possibly signed, literal, never a let or port read, whose fact carries its
/// literal's origin and value.
pub fn _compiled_written_literal(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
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

/// Whether the operation `record` has a type that is never None and the divisor `address` is a
/// number other than 0 in the query, whatever value its slot holds. A constant is such a literal
/// here too, but the type over it says `| None`, which holds as well.
fn _written_nonzero(
    records: &_CompiledRecords,
    record: &Record,
    token: &str,
    address: &Address,
) -> _Compiled<bool> {
    use pietto_semantic::semantic::model::EffectiveNullability;
    if !matches!(token, "/" | "%")
        || !_compiled_written_literal(records, address)?
        || _declared(record.get("logical")?)?.nullability != EffectiveNullability::NonNull
    {
        return Ok(false);
    }
    let mut literal = _compiled_at(records, address)?;
    while literal.address.kind == "operation" {
        let operands = _compiled_tuple(literal.get("operands")?)?;
        let first = operands.first().ok_or(SchemaError::Python("IndexError"))?;
        literal = _compiled_at(records, _compiled_address(first)?)?;
    }
    let Value::Scalar(written) = literal.get("value")? else {
        return _compiled_fail("COMPILED_LITERAL");
    };
    let written = _literal_value(&_scalar_value(written)).typed("Float");
    Ok(written.binary64().is_some_and(|number| number != 0.0))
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
    if children.iter().all(|child| {
        matches!(
            child.borrow().kind.as_str(),
            "read" | "literal" | "parameter_read"
        )
    }) {
        return Ok(true);
    }
    match children {
        [child] if token == "round" && tag == "Float" => {
            compiled_repeatable(records, child.borrow(), 0)
        }
        _ => Ok(false),
    }
}

/// The exact fraction that a Decimal `round` rounds (rule R of the decision Q2), with the
/// realization and the literal of each of its values.
fn compiled_fraction<'a>(
    records: &_CompiledRecords,
    value: &Address,
    fact: impl Fn(&Address) -> Option<&'a Arc<CompiledScalarFact>>,
) -> _Compiled<Fraction<crate::ports::DecimalLeaf>> {
    let failure = std::cell::RefCell::new(None);
    let part = |address: &Address| {
        compiled_decimal_part(records, address).unwrap_or_else(|error| {
            *failure.borrow_mut() = Some(error);
            Part::Whole
        })
    };
    let fraction = decimal_quotients::fraction(value.clone(), &part);
    if let Some(error) = failure.into_inner() {
        return Err(error);
    }
    fraction.read(|address| {
        let fact = fact(address).ok_or(SchemaError::Python("KeyError"))?;
        let realization = fact.realization.clone();
        let realization = realization.ok_or(SchemaError::Python("AttributeError"))?;
        // A name, of a `let` too, is an `Int` of any value.
        let mut literal = _static_values(records, &[address], &[fact], "coalesce")?;
        Ok((realization, literal.pop().flatten()))
    })
}

/// What one compiled value is to the search for the quotient that a `round` takes.
fn compiled_decimal_part(
    records: &_CompiledRecords,
    address: &Address,
) -> _Compiled<Part<Address>> {
    let mut source = address;
    while source.kind == "read" {
        let port = _compiled_address(_compiled_at(records, source)?.get("port")?)?;
        if port.kind != "port" {
            return Ok(Part::Whole);
        }
        source = _compiled_address(_compiled_at(records, port)?.get("source")?)?;
    }
    if source != address && source.kind == "aggregate_value" {
        let aggregate = _compiled_at(records, source)?;
        let carried = matches!(aggregate.get("function")?,
            Value::Str(function) if aggregate_function(function).1);
        return Ok(match _compiled_tuple(aggregate.get("arguments")?)? {
            [averaged] if carried => Part::Average(_compiled_address(averaged)?.clone()),
            _ => Part::Whole,
        });
    }
    if address.kind != "operation" {
        return Ok(Part::Whole);
    }
    let record = _compiled_at(records, address)?;
    let [Value::Str(role), Value::Str(token)] = _compiled_tuple(record.get("operator")?)? else {
        return _compiled_fail("COMPILED_OPERATOR");
    };
    if _declared(record.get("logical")?)?.resolved_type.name != "Decimal" {
        return Ok(Part::Whole);
    }
    let operands = (_compiled_tuple(record.get("operands")?)?.iter())
        .map(|operand| _compiled_address(operand).cloned())
        .collect::<_Compiled<Vec<_>>>()?;
    Ok(match (role.as_str(), token.as_str(), operands.as_slice()) {
        ("exists" | "scalar" | "relation_membership", ..) | ("scalar_call", "round", _) => {
            Part::Whole
        }
        ("binary", "/", [left, right]) => Part::Quotient(left.clone(), right.clone()),
        ("binary", "*", [left, right]) => Part::Times(left.clone(), right.clone()),
        ("binary", "+", [left, right]) => Part::Plus(left.clone(), right.clone()),
        ("binary", "-", [left, right]) => Part::Minus(left.clone(), right.clone()),
        ("unary", "-", [value]) => Part::Negated(value.clone()),
        ("unary", _, [value]) => Part::Signed(value.clone()),
        ("conditional", _, [yes, _, no]) => Part::Of(vec![yes.clone(), no.clone()]),
        _ => Part::Of(operands),
    })
}

/// Whether MySQL's Float `round` may write this value again: it reads no
/// header parameter and no other relation, and `copies`, the computed Float
/// `round` calls and the Decimal operations that repeat an operand above it,
/// stays below two.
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
        [operand] => operand.kind == "operation" && !_compiled_written_literal(records, operand)?,
        _ => false,
    };
    let round = role == "scalar_call" && token == "round";
    let copying = matches!(token.as_str(), "/" | "%") || round;
    let copying = copying
        && match _declared(record.get("logical")?)?
            .resolved_type
            .name
            .as_str()
        {
            "Float" => round && computed,
            "Decimal" if round => operands.len() == 3,
            "Decimal" => match operands[..] {
                [_, divisor] => !_compiled_written_literal(records, divisor)?,
                _ => false,
            },
            _ => false,
        };
    let copies = copies + usize::from(copying);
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

/// Whether `record` is a conversion to `target`.
fn _converts(record: &Record, target: &str) -> _Compiled<bool> {
    if record.address.kind != "operation" {
        return Ok(false);
    }
    Ok(match _compiled_tuple(record.get("operator")?)? {
        [role, Value::Str(token)] if _is_str(role, "cast") => {
            Conversion::read(token).is_some_and(|found| found.target == target)
        }
        _ => false,
    })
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
    let mut found = Vec::new();
    let forms = [unary, binary, calls];
    let taken = _leaves_below(records, address, forms, &mut found, &mut HashMap::new())?;
    Ok(taken.map(|_| found))
}

/// Adds the leaves below `address` to `found`: whether a read is among them, None for another form.
/// `known` holds the answers, since a chain of `let` values that each read the last twice has a path
/// to the first for each of 2^n readings: an operation adds its leaves once.
fn _leaves_below<'a>(
    records: &'a _CompiledRecords,
    address: &Address,
    forms: [&[&str]; 3],
    found: &mut Vec<&'a Arc<Record>>,
    known: &mut HashMap<Address, Option<bool>>,
) -> _Compiled<Option<bool>> {
    let record = _compiled_at(records, address)?;
    if address.kind != "operation" {
        found.push(record);
        return Ok(Some(address.kind == "read"));
    }
    if let Some(answer) = known.get(address) {
        return Ok(*answer);
    }
    let [unary, binary, calls] = forms;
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
    // In a number argument `Float(...)` holds what its value holds, and `Decimal(...)` of a constant
    // is one, as the semantic law reads them.
    let number = !binary.is_empty();
    let constant = number && _converts(record, "Decimal")?;
    if !admitted && !constant && !(number && _converts(record, "Float")?) {
        return Ok(None);
    }
    let (mut reads, mut missing) = (false, false);
    for operand in &operands {
        match _leaves_below(records, operand, forms, found, known)? {
            Some(read) => reads |= read,
            None => missing = true,
        }
    }
    let answer = (!missing && !(constant && reads)).then_some(reads);
    known.insert(address.clone(), answer);
    Ok(answer)
}

/// Whether each of these leaves of a numeric argument is a read or a numeric constant.
fn _numeric_leaves(records: &_CompiledRecords, leaves: &[&Arc<Record>]) -> _Compiled<bool> {
    use pietto_project_base::_project::project_compiled_schema::ScalarValue;
    for record in leaves {
        let admitted = match record.address.kind.as_str() {
            "read" => true,
            "literal" => match record.get("value")? {
                Value::Scalar(scalar) => {
                    use ScalarValue::{Decimal, Float, Int};
                    matches!(scalar.value, Int(_) | Float(_) | Decimal(_))
                }
                _ => return Err(SchemaError::Python("AttributeError")),
            },
            "parameter_read" => {
                let parameter = _compiled_address(record.get("parameter")?)?;
                let tag = _compiled_at(records, parameter)?.get("tag")?;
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

/// The leaves of a value that `count` takes, a field or not among them; None for another form.
fn _counted_leaves<'a>(
    records: &'a _CompiledRecords,
    address: &Address,
) -> _Compiled<Option<Vec<&'a Arc<Record>>>> {
    let found = _argument_leaves(
        records,
        address,
        &["+", "-"],
        &["+", "-", "*", "%", "and", "or"],
        &["lower", "trim", "len"],
    )?;
    let kinds = ["read", "literal", "null_literal", "parameter_read"];
    Ok(found
        .filter(|found| (found.iter()).all(|record| kinds.contains(&record.address.kind.as_str()))))
}

/// The type of a set column, what a conditional over its inputs has, and its declared precision
/// and scale, None beside a computed input; no answer where the inputs have no common type.
fn _set_parameters(
    inputs: &[&Arc<CompiledScalarFact>],
) -> Option<(
    Arc<pietto_semantic::semantic::model::ResolvedType>,
    Option<(i64, i64)>,
)> {
    use pietto_semantic::semantic::decimal_types::{self, DecimalType};
    use pietto_semantic::semantic::model::EffectiveNullability;
    let named = |item: &&&Arc<CompiledScalarFact>, name: &str| {
        let own = &item.value_type.resolved_type;
        own.kind == pietto_semantic::semantic::model::TypeKind::Builtin && own.name == name
    };
    // An operand that is only None has the type of the others.
    let inputs: Vec<_> = (inputs.iter().copied())
        .filter(|item| {
            item.origin != "literal"
                || item.value_type.nullability != EffectiveNullability::Nullable
        })
        .collect();
    let decimal = inputs.iter().find(|item| named(item, "Decimal"));
    let common = &decimal.or(inputs.first())?.value_type.resolved_type;
    let same = (inputs.iter()).all(|item| {
        item.value_type.resolved_type == *common || decimal.is_some() && named(&item, "Int")
    });
    let digits: Option<Vec<_>> = (inputs.iter())
        .map(|item| match item.parameters {
            Some((precision, scale)) => Some(DecimalType { precision, scale }),
            None => named(&item, "Int").then_some(decimal_types::INT),
        })
        .collect();
    let digits = digits.filter(|_| decimal.is_some());
    let digits = digits.map(|digits| decimal_types::branches(&digits).digits);
    same.then(|| {
        (
            Arc::clone(common),
            digits.map(|digits| (digits.precision, digits.scale)),
        )
    })
}

/// The values that a conditional at `address` can be: each branch of it, of one in a branch
/// too, but for None, each `let:` value followed; None for another record.
fn _conditional_values(
    records: &_CompiledRecords,
    address: &Address,
) -> _Compiled<Option<Vec<Address>>> {
    let (mut conditional, mut values) = (false, Vec::new());
    let (mut pending, mut seen) = (vec![address.clone()], HashSet::new());
    while let Some(value) = pending.pop() {
        if !seen.insert(value.clone()) {
            continue;
        }
        if value.kind == "operation" {
            let record = _compiled_at(records, &value)?;
            let [role, _] = _compiled_tuple(record.get("operator")?)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if _is_str(role, "conditional") {
                let [when_true, _, when_false] = _compiled_tuple(record.get("operands")?)? else {
                    return Err(SchemaError::Python("ValueError"));
                };
                for branch in [when_true, when_false] {
                    pending.push(_let_value(records, _compiled_address(branch)?)?);
                }
                conditional = true;
                continue;
            }
        }
        if value.kind != "null_literal" {
            values.push(value);
        }
    }
    Ok(conditional.then_some(values))
}

/// Whether aggregate `function` takes this value of a conditional: a field, a constant or an
/// expression that it takes itself.
fn _conditional_value(
    records: &_CompiledRecords,
    function: &str,
    value: &Address,
) -> _Compiled<bool> {
    if matches!(value.kind.as_str(), "read" | "literal" | "parameter_read") {
        return Ok(true);
    }
    if function == "count" {
        return Ok(_counted_leaves(records, value)?.is_some());
    }
    if function == "count_distinct" {
        let texts = _argument_leaves(records, value, &[], &[], &["lower", "trim"])?;
        if texts.is_some_and(|found| found.iter().all(|record| record.address.kind == "read")) {
            return Ok(true);
        }
    }
    let Some(found) = _argument_leaves(records, value, &["+", "-"], &["+", "-", "*"], &[])? else {
        return Ok(false);
    };
    Ok(_numeric_leaves(records, &found)?
        && (function != "count_distinct"
            || found.iter().all(|record| record.address.kind != "read")))
}

/// Whether the value at `address` reads an input or an `any(...)`, in a part of it or in its tests.
fn _reads_an_input(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
    let (mut pending, mut seen) = (vec![address.clone()], HashSet::new());
    while let Some(value) = pending.pop() {
        if value.kind == "read" {
            return Ok(true);
        }
        if !seen.insert(value.clone()) {
            continue;
        }
        if value.kind == "operation" {
            let record = _compiled_at(records, &value)?;
            let [role, _] = _compiled_tuple(record.get("operator")?)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if _is_str(role, "exists") {
                return Ok(true);
            }
            for operand in _compiled_tuple(record.get("operands")?)? {
                pending.push(_let_value(records, _compiled_address(operand)?)?);
            }
        }
    }
    Ok(false)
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
    use pietto_semantic::semantic::aggregates::{
        CONDITIONAL_AGGREGATE_NAMES, FLOAT_STATISTIC_AGGREGATE_NAMES, is_supported_count_argument,
        is_supported_extrema_argument, is_supported_semantic_aggregate_argument,
        is_supported_sum_argument,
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
    if CONDITIONAL_AGGREGATE_NAMES.contains(&function)
        && let Some(values) = _conditional_values(records, &address)?
    {
        for value in &values {
            if !_conditional_value(records, function, value)? {
                return Ok(false);
            }
        }
        return Ok(_reads_an_input(records, &address)?
            && is_supported_semantic_aggregate_argument(function, &argument.value_type));
    }
    let statistic = FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function);
    match function {
        "min" | "max" if !single_input || address.kind != "operation" => Ok(false),
        // A statistic computes no number argument but `Float(...)`.
        _ if statistic && !_converts(_compiled_at(records, &address)?, "Float")? => Ok(false),
        _ if statistic || matches!(function, "sum" | "avg" | "min" | "max") => {
            let found = _argument_leaves(records, &address, &["+", "-"], &["+", "-", "*"], &[])?;
            let Some(found) = found.filter(|found| found.iter().any(reads)) else {
                return Ok(false);
            };
            let supported = match function {
                "min" | "max" => is_supported_extrema_argument,
                _ => is_supported_sum_argument,
            };
            if !supported(&argument.value_type) {
                return Ok(false);
            }
            _numeric_leaves(records, &found)
        }
        "count" => {
            let found = _counted_leaves(records, &address)?;
            Ok(found.is_some_and(|found| found.iter().any(reads))
                && is_supported_count_argument(&argument.value_type))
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
    let mut total = false;
    for parent in records.of("aggregate") {
        if _compiled_tuple(parent.get("values")?)?
            .iter()
            .any(|value| value.address() == Some(&record.address))
        {
            let mode = parent.get("mode")?;
            if !modes.contains(&mode) {
                modes.push(mode);
            }
            // The set of no key has its row also without a row of the input.
            let sets = compiled_grouping_sets(records, &parent.address)?;
            total |= sets.iter().any(Vec::is_empty);
        }
    }
    let grouped = match modes[..] {
        [mode] if _is_str(mode, "grouped") => !total,
        [mode] if _is_str(mode, "global") => false,
        _ => return Ok(None),
    };
    Ok(Some(
        pietto_semantic::semantic::aggregates::ordered_value_result(&typed, grouped),
    ))
}

/// The role of a LIMIT's or a frame offset's parameter: a signed 64-bit count from 0.
const SIGNED64: &str = "signed64";

/// The parameter reads that are a LIMIT or a frame offset.
fn _signed64_reads(records: &_CompiledRecords) -> _Compiled<Vec<Address>> {
    let mut found = Vec::new();
    let mut keep = |value: &Value| {
        found.extend(
            value
                .address()
                .filter(|a| a.kind == "parameter_read")
                .cloned(),
        );
    };
    for record in records.values() {
        match record.address.kind.as_str() {
            "result" => keep(record.get("limit_literal")?),
            "window_spec" => {
                let frame = record.get("frame")?.tuple().unwrap_or_default();
                for bound in frame.iter().filter_map(Value::tuple) {
                    bound.iter().for_each(&mut keep);
                }
            }
            _ => {}
        }
    }
    Ok(found)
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

/// Whether a port shows a key of GROUP BY or of DISTINCT.
fn _shows_key(records: &_CompiledRecords, port: &Record) -> _Compiled<bool> {
    let owner = _compiled_at_value(records, port.get("owner")?)?;
    Ok(match owner.address.kind.as_str() {
        "aggregate" => port.get("source")?.kind()? == "read",
        "result" => matches!(owner.get("distinct")?, Value::Bool(true)),
        _ => false,
    })
}

/// Whether a port shows a key of GROUP BY that a grouping set of its aggregation leaves out.
fn _totals_key(records: &_CompiledRecords, port: &Record) -> _Compiled<bool> {
    let owner = _compiled_address(port.get("owner")?)?;
    if owner.kind != "aggregate" || port.get("source")?.kind()? != "read" {
        return Ok(false);
    }
    let sets = compiled_grouping_sets(records, owner)?;
    let place = port.get("ordinal")?;
    let of =
        |key: &usize| matches!(place, Value::Int(place) if usize::try_from(*place) == Ok(*key));
    Ok(sets.iter().any(|set| !set.iter().any(of)))
}

/// The type of a key that a grouping set totals: None in the rows that total it, whatever its input
/// holds.
fn _or_none(
    typed: &pietto_semantic::semantic::model::ValueType,
    realized: Option<Arc<crate::ports::Realization>>,
) -> (
    Arc<pietto_semantic::semantic::model::ValueType>,
    Option<Arc<crate::ports::Realization>>,
) {
    let typed = pietto_semantic::semantic::model::ValueType {
        nullability: pietto_semantic::semantic::model::EffectiveNullability::Nullable,
        ..typed.clone()
    };
    let realized = realized.map(|key| {
        let mut key = (*key).clone();
        key.nullable = crate::py::BoolOrStr::Bool(true);
        Arc::new(key)
    });
    (Arc::new(typed), realized)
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

/// `ValueType(ResolvedType(name, kind), nullability)`.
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
        digits: Default::default(),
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
        digits: Default::default(),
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
    use pietto_semantic::semantic::model::EffectiveNullability;
    const TAGS: &[&str] = &[
        "Int",
        "Bool",
        "Float",
        "Text",
        "Decimal",
        "Date",
        "Timestamp",
        "Duration",
        "Instant",
        "UUID",
        "Bytes",
        "Json",
    ];
    if let Some([Value::Str(tag), Value::Str(nullability)]) = value.tuple()
        && (TAGS.contains(&tag.as_str()) || tag == ENUM)
        && let Some(nullability) = EffectiveNullability::ALL
            .iter()
            .find(|item| item.value() == nullability)
    {
        return Ok(_civil_type(tag, *nullability));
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

/// The value of a field that no other value of the records gives. A Text of VALUES comes from no
/// column, as a literal elsewhere.
fn _source_value(
    port: &dyn crate::ports::CompletionPort,
    field: &Record,
    name: &str,
    described: &pyvalue::json::Value,
) -> _Compiled<Option<Arc<crate::ports::Realization>>> {
    let described = Arc::new(_described_realization(name, described, None)?);
    let mut value = port.source_realization(&described);
    if field.get("source")?.kind()? != "source"
        && let Some(value) = &mut value
    {
        Arc::make_mut(value).origins.clear();
    }
    Ok(value)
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

/// Whether a field of a collected list, which the compiled records describe, is `value`. The field
/// has the range and the width of the template, a value that `varies` those of its binding.
pub fn is_described(value: &crate::ports::Realization, described: &Value) -> _Compiled<bool> {
    let described = _json_loads(described)?;
    let mut held = value.clone();
    if value.varies {
        let mut domain = _realization_dict(_json_item(&described, "domain")?)?;
        for key in ["min", "max", "max_characters"] {
            if let (Some(own), Some(range)) = (held.domain.get_mut(key), domain.swap_remove(key)) {
                *own = range;
            }
        }
    }
    Ok(_canonical(&described)? == _canonical(&_realization_json(&held))?)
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
        ScalarValue::Decimal(number) => {
            PyValue::Decimal(crate::ports::DecimalValue::Finite(number.clone()))
        }
        ScalarValue::Str(text) => PyValue::Str(pyvalue::PyStr::from(text.as_str())),
    }
}

/// A literal value as the AST's literal (`resolved_literal_value_type` reads its type); a
/// compiled literal holds only a `Scalar`'s bool, int, float, Decimal, str, date or naive
/// datetime (`value_valid` admits no other), so any other value reads as unknown, as Python's
/// does.
fn _literal_value(value: &crate::ports::PyValue) -> pietto_ast::ast_nodes::LiteralValue {
    use crate::ports::PyValue;
    use pietto_ast::ast_nodes::LiteralValue;
    match value {
        PyValue::Bool(flag) => LiteralValue::Bool(*flag),
        PyValue::Int(number) => LiteralValue::Int(number.clone()),
        PyValue::Float(number) => LiteralValue::Float(*number),
        PyValue::Decimal(crate::ports::DecimalValue::Finite(number)) => {
            LiteralValue::Decimal(number.clone().into())
        }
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

/// The class of one operand of a Decimal operation or of `Decimal(...)`, from its fact.
fn _operand_origin(
    port: &dyn crate::ports::CompletionPort,
    family: &str,
    records: &_CompiledRecords,
    address: &Address,
    item: &CompiledScalarFact,
) -> _Compiled<Option<&'static str>> {
    let sql = matches!(family, "postgres" | "mysql");
    let kind = item.address.kind.as_str();
    let computed = sql && ["read", "port", "operation"].contains(&kind);
    let realized = |test: &dyn Fn(&Arc<crate::ports::Realization>) -> bool| {
        item.realization.as_ref().is_some_and(test)
    };
    Ok(
        match (item.value_type.resolved_type.name.as_str(), &*item.origin) {
            ("Decimal", "field") => Some("decimal_column"),
            ("Decimal", _)
                if (computed || sql && kind == "literal")
                    && realized(&|found| port._decimal_parameters(family, found).is_some()) =>
            {
                Some("decimal")
            }
            ("Decimal", "parameter") => Some("decimal_parameter"),
            ("Int", "literal")
                if matches!(item.value, crate::ports::PyValue::Int(_))
                    && _compiled_written_literal(records, address)? =>
            {
                Some("int_literal")
            }
            ("Int", "field") => Some("int"),
            ("Int", _)
                if computed && realized(&|found| port.proven_int_bounds(found).is_some()) =>
            {
                Some("int")
            }
            ("Int", "parameter") => Some("int_parameter"),
            _ => None,
        },
    )
}

/// An int value within i64, or None.
fn _int64(value: &crate::ports::PyValue) -> Option<i64> {
    match value {
        crate::ports::PyValue::Int(number) => number.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// The type of the literal of `record`, `value` in place of `original`: one that the plan notes as a
/// read of an `Int` constant in a Decimal operation counts as any `Int`, and a Decimal has the digits
/// that its source writes, whatever value is bound to it.
fn _literal_type(
    records: &_CompiledRecords,
    record: &Record,
    original: &pietto_project_base::_project::project_compiled_schema::Scalar,
    value: &crate::ports::PyValue,
) -> _Compiled<Arc<pietto_semantic::semantic::model::ValueType>> {
    use pietto_semantic::semantic::decimal_types::{Digits, INT};
    use pietto_semantic::semantic::expressions::{_with_digits, resolved_literal_value_type};
    let typed = if original.tag == "Decimal" {
        resolved_literal_value_type(&_literal_value(&_scalar_value(original)))
    } else {
        resolved_literal_value_type(&_literal_value(value))
    };
    let site = _compiled_at_value(records, record.get("site")?)?;
    if *site.get("reason")? != Value::str("declared_constant_type") {
        return Ok(typed);
    }
    if typed.resolved_type.name != "Int" {
        return _compiled_fail("COMPILED_LITERAL");
    }
    Ok(_with_digits(typed, Digits(Some(INT), false)))
}

/// The type (precision, scale) of a Decimal slot that is part of a value, from the digits that its
/// source writes; None for one that a comparison reads and for another tag.
pub fn compiled_slot_digits(
    records: &_CompiledRecords,
    slot: &Record,
) -> _Compiled<Option<(i64, i64)>> {
    if *slot.get("tag")? != Value::str("Decimal") {
        return Ok(None);
    }
    let site = _compiled_at_value(records, slot.get("site")?)?;
    let ancestry = match site.get("ancestry")? {
        Value::Tuple(ancestry) => ancestry.as_slice(),
        _ => &[],
    };
    let reader = (ancestry.iter().rev())
        .filter_map(|around| match around {
            Value::Tuple(around) => around.first(),
            _ => None,
        })
        .find(|kind| !_is_str(kind, "unary"));
    let comparisons = ["comparison", "between", "membership"];
    if reader.is_some_and(|kind| comparisons.iter().any(|name| _is_str(kind, name))) {
        return Ok(None);
    }
    let literal = _compiled_at_value(records, slot.get("literal")?)?;
    let Value::Scalar(original) = literal.get("value")? else {
        return _compiled_fail("COMPILED_LITERAL");
    };
    let typed = pietto_semantic::semantic::expressions::resolved_literal_value_type(
        &_literal_value(&_scalar_value(original)),
    );
    match typed.digits.0 {
        Some(digits) => Ok(Some((digits.precision, digits.scale))),
        None => _compiled_fail("COMPILED_LITERAL"),
    }
}

/// The type (precision, scale) of each Decimal slot of `slots`, by its literal.
fn _slot_digits(
    records: &_CompiledRecords,
    slots: &[&Arc<Record>],
) -> _Compiled<IndexMap<Value, (i64, i64)>> {
    use pietto_semantic::semantic::decimal_types::COMPARED;
    let mut digits = IndexMap::new();
    for slot in slots {
        if *slot.get("tag")? == Value::str("Decimal") {
            let typed = compiled_slot_digits(records, slot)?;
            let held = typed.unwrap_or((COMPARED.precision, COMPARED.scale));
            digits.insert(slot.get("literal")?.clone(), held);
        }
    }
    Ok(digits)
}

/// The type (precision, scale) of a literal that is a Decimal: its slot's, else that of its digits.
fn _literal_digits(
    slots: &IndexMap<Value, (i64, i64)>,
    literal: &Address,
    typed: &pietto_semantic::semantic::model::ValueType,
) -> Option<(i64, i64)> {
    let digits = typed
        .digits
        .0
        .map(|digits| (digits.precision, digits.scale));
    slots
        .get(&Value::Address(literal.clone()))
        .copied()
        .or(digits)
}

/// The proven range of a literal of the type `typed`: its value, or any `Int`.
fn _literal_range(
    tag: &str,
    typed: &pietto_semantic::semantic::model::ValueType,
    value: &crate::ports::PyValue,
) -> Option<(i64, i64)> {
    let value = _int64(value).filter(|_| tag == "Int")?;
    let any = pietto_semantic::semantic::expressions::counts_as_any_int(typed, &value.to_string());
    Some(if any {
        (i64::MIN, i64::MAX)
    } else {
        (value, value)
    })
}

/// `-value` (`token == "-"`) or `+value` of an int, float or Decimal; None for another value.
fn _signed(value: &crate::ports::PyValue, token: &str) -> Option<crate::ports::PyValue> {
    use crate::ports::{DecimalValue, PyValue};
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
        PyValue::Decimal(DecimalValue::Finite(number)) if token == "-" => {
            Some(PyValue::Decimal(DecimalValue::Finite(number.negated())))
        }
        PyValue::Int(_) | PyValue::Float(_) | PyValue::Decimal(DecimalValue::Finite(_)) => {
            Some(value.clone())
        }
        _ => None,
    }
}

/// The dependencies of one scalar record (py 3705): the raw tuple (None: not a tuple).
fn _value_dependencies(
    records: &_CompiledRecords,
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
            unnest_field_source(records, record)?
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
        let port = scalar_read_port(records, &Value::Address(record.address.clone()))?;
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
            children.push(read.clone());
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

/// What each NULL literal takes its type from: the operations that hold it, with its place in each,
/// and the windows whose default it is, with the place of the value that the window reads.
type _NullParents<'a> = std::collections::HashMap<Address, Vec<(&'a Arc<Record>, usize)>>;

fn _null_parents(records: &_CompiledRecords) -> _Compiled<_NullParents<'_>> {
    let mut parents = _NullParents::new();
    for record in records.values() {
        let mut add = |null: &Value, position| -> _Compiled<()> {
            let null = _compiled_address(null)?.clone();
            parents.entry(null).or_default().push((record, position));
            Ok(())
        };
        if record.address.kind == "operation" {
            for (position, operand) in _compiled_tuple(record.get("operands")?)?.iter().enumerate()
            {
                if operand.kind()? == "null_literal" {
                    add(operand, position)?;
                }
            }
        } else if record.address.kind == "window_value" {
            let arguments = _compiled_tuple(record.get("arguments")?)?;
            let place = |wanted: &str| {
                arguments.iter().position(
                    |argument| matches!(argument.tuple(), Some([role, _]) if _is_str(role, wanted)),
                )
            };
            if let (Some(value), Some(default)) = (place("value"), place("default"))
                && let [_, default] = _compiled_tuple(&arguments[default])?
                && default.kind()? == "null_literal"
            {
                add(default, value)?;
            }
        }
    }
    Ok(parents)
}

/// The NULL literals that no value reads. A HAVING over an output has a site of its own for each
/// literal of that output, beside the one that the output's value holds.
fn _unread_nulls(
    records: &_CompiledRecords,
    parents: &_NullParents<'_>,
) -> _Compiled<std::collections::HashSet<Address>> {
    let mut unread = std::collections::HashSet::new();
    for address in records.keys() {
        if address.kind == "null_literal"
            && !parents.contains_key(address)
            && (records.with("port", "source", &Value::Address((**address).clone()))?).is_empty()
        {
            unread.insert((**address).clone());
        }
    }
    Ok(unread)
}

/// Why the literal of a NULL with these parents stays in the text: a window's argument is no slot.
fn _null_reason(parents: &[(&Arc<Record>, usize)]) -> &'static str {
    if (parents.iter()).any(|(parent, _)| parent.address.kind == "window_value") {
        "specialized_or_structural_context"
    } else {
        "contextual_typed_null"
    }
}

/// `_value_dependencies` checked (py 3790): each a scalar record's address; None when not.
fn _value_children(
    records: &_CompiledRecords,
    record: &Record,
) -> _Compiled<Option<Vec<Arc<Address>>>> {
    let Some(children) = _value_dependencies(records, record)? else {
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

/// The characters of each MySQL `concat` and `replace` in the query itself, whose CASTs are those of
/// each binding of it; None for the query itself and for another target.
fn _written_texts<'a>(
    port: &dyn crate::ports::CompletionPort,
    root: &'a Arc<crate::_project::model::CompiledProjectInput>,
    family: &str,
    slots: &[&Arc<Record>],
    values: &[crate::ports::PyValue],
    parameters: Option<&[crate::ports::PyValue]>,
) -> _Compiled<Option<&'a HashMap<Address, i128>>> {
    if family != "mysql" {
        return Ok(None);
    }
    let mut own = Vec::with_capacity(slots.len());
    let mut binding = parameters.is_some();
    for (slot, value) in slots.iter().zip(values) {
        let literal = _compiled_at_value(&root.records, slot.get("literal")?)?;
        let Value::Scalar(original) = literal.get("value")? else {
            return _compiled_fail("COMPILED_LITERAL");
        };
        let original = _scalar_value(original);
        binding |= !port.same_value(&original, value)?;
        own.push(original);
    }
    if binding && root.texts.get().is_none() {
        derive_compiled_semantics(port, root, &own, None)?;
    }
    Ok(root.texts.get().filter(|_| binding))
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
        resolved_binary_value_type, resolved_like_value_type, resolved_unary_value_type,
    };
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
    use std::collections::{HashMap, HashSet};

    root.verify()?;
    let records = &root.records;
    let query = _compiled_at(records, &root.description.query)?;
    let executable = selected_records(records, query)?;
    let slots: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "slot")
        .collect();
    // shortcut: a non-str family (the description check admits none) reads as "".
    let family = match _compiled_at(records, &Address::new("target", 0))?.get("family")? {
        Value::Str(family) => family.as_str(),
        _ => "",
    };
    let (unique_operations, unique_reads) = mysql_unique_expression_sites(family, records)?;
    if family == "mysql" && !unique_operations {
        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
    }
    let ranked = _ranked_values(port, records, query, family)?;
    let single_inputs = single_input_values(records)?;
    let (mysql_checked, mysql_remainders) = if family == "mysql" {
        port.mysql_compiled_cells(records, query)?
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
    let slot_digits = _slot_digits(records, &slots)?;
    let (_declared_parameters, bound) =
        _compiled_parameter_values(port, records, parameters, family)?;
    let texts = _written_texts(port, root, family, &slots, values, parameters)?;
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
    for address in _signed64_reads(records)? {
        counts.insert(address, SIGNED64.to_owned());
    }
    let mut facts: HashMap<Address, Arc<CompiledScalarFact>> = HashMap::new();
    let mut active: HashSet<Address> = HashSet::new();
    let null_parents = _null_parents(records)?;
    let unread_nulls = _unread_nulls(records, &null_parents)?;

    for address in records.keys() {
        if !_SCALAR_KINDS.contains(&address.kind.as_str())
            || address.kind == "null_literal" && !unread_nulls.contains(&**address)
        {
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
                let Some(mut children) = _value_children(records, record)? else {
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
            let operands = _value_children(records, record)?.unwrap_or_default();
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
                        || !_forwards_digits(port, family, child, type_parameters)
                    {
                        return _compiled_fail("COMPILED_UNNEST_FIELD");
                    }
                    type_parameters = child.parameters;
                    realized = if physical_required {
                        child.realization.clone()
                    } else {
                        None
                    };
                    if physical_required {
                        let same = match &realized {
                            None => false,
                            Some(realized) => is_described(realized, get("physical")?)?,
                        };
                        if !same {
                            return _compiled_fail("COMPILED_UNNEST_FIELD");
                        }
                    }
                } else if physical_required {
                    let described = _json_loads(get("physical")?)?;
                    realized = _source_value(port, record, &typed.resolved_type.name, &described)?;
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
                typed = _literal_type(records, record, original, &value)?;
                realized = if physical_required {
                    let digits = _literal_digits(&slot_digits, &r, &typed);
                    let described =
                        port.literal_representation(&original.tag, &value, family, digits)?;
                    let proven = _literal_range(&original.tag, &typed, &value);
                    let mut held = _described_realization(&original.tag, &described, proven)?;
                    held.varies = replacements.contains_key(&Value::Address((*r).clone()));
                    Some(Arc::new(held))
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
                let parents = null_parents.get(&*r).map(Vec::as_slice).unwrap_or_default();
                let unread = unread_nulls.contains(&*r);
                if !unread && !_is_str(site.get("reason")?, _null_reason(parents)) {
                    return _compiled_fail("COMPILED_NULL_CONTEXT");
                }
                // A candidate: a builtin type name or a sibling's value type.
                let mut candidates: Vec<
                    Result<String, Arc<pietto_semantic::semantic::model::ValueType>>,
                > = Vec::new();
                if parents.is_empty() {
                    // No value reads it, or it is an output that is only None, which a set
                    // operation alone reads and writes as a NULL of its own: any type does.
                    candidates.push(Ok("Bool".to_owned()));
                }
                let sibling_type = |sibling: &Value| {
                    sibling
                        .address()
                        .and_then(|address| facts.get(address))
                        .map(|fact| Arc::clone(&fact.value_type))
                };
                for (parent, position) in parents {
                    let position = *position;
                    if parent.address.kind == "window_value" {
                        let arguments = _compiled_tuple(parent.get("arguments")?)?;
                        if let [_, value] = _compiled_tuple(&arguments[position])? {
                            candidates.extend(sibling_type(value).map(Err));
                        }
                        continue;
                    }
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
                        let fact = |i| _fact(&facts, _compiled_address(&parent_operands[i])?);
                        candidates.push(Err(null_bound_type(fact(0)?, fact(3 - position)?)));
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
                        let here = Value::Address(parent.address.clone());
                        for r#use in records.with("expression_block_use", "operation", &here)? {
                            for column in records.with("port", "owner", r#use.get("producer")?)? {
                                candidates.push(Err(_declared(column.get("logical")?)?));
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
                        Ok(name) => _civil_type(&name, EffectiveNullability::Nullable),
                        Err(value_type) => value_type,
                    };
                    if candidate.kind == ValueTypeKind::Known {
                        resolved.push(candidate);
                    }
                }
                let Some(common) = _common_type(&resolved) else {
                    return _compiled_fail("COMPILED_NULL_CONTEXT");
                };
                typed = _retyped(common, EffectiveNullability::Nullable);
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
                    Value::Str(function) => aggregate_function(function).0,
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
                let raw: Vec<Value> = operands
                    .iter()
                    .map(|o| Value::Address((**o).clone()))
                    .collect();
                let mut lets: Vec<Value> = _field_operands(port, function, &raw).to_vec();
                // `string_agg` takes a computed `let:` value as an order key.
                if function != "string_agg" {
                    for item in _compiled_tuple(get("order_by")?)? {
                        lets.push(_compiled_at_value(records, item)?.get("value")?.clone());
                    }
                }
                for item in &lets {
                    if _reads_a_let_value(records, _compiled_address(item)?)? {
                        return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                    }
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
                    && delimiter.as_ref().is_none_or(|d| {
                        !matches!(d.address.kind.as_str(), "literal" | "parameter_read")
                    })
                {
                    // Its fraction is a literal or a header parameter, never a field.
                    return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                }
                if function == "quantile"
                    && let (Some(fraction), Some(bound)) = (&delimiter, &bound)
                    && fraction.address.kind == "parameter_read"
                {
                    let read = _compiled_at(records, &fraction.address)?;
                    let value = bound.get(_compiled_address(read.get("parameter")?)?);
                    if !matches!(value, Some(PyValue::Float(q)) if (0.0..=1.0).contains(q)) {
                        return _compiled_fail("COMPILED_BINDING_VALUE");
                    }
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
                                    ranked.contains(&Value::Address(record.address.clone())),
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
                        (delimiter.as_ref().filter(|_| function == "quantile"))
                            .and_then(|fraction| fraction.realization.as_deref()),
                        &retained,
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
                let Some((common, parameters)) = _set_parameters(&inputs) else {
                    return _compiled_fail("COMPILED_SET_TYPE");
                };
                type_parameters = parameters;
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
                typed = _retyped(&common, nullable);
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
                type_parameters = _window_digits(function, argument.as_ref());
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
                                _default_parameter(records, arguments)?
                                    .and_then(|parameter| bound.as_ref()?.get(parameter)),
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
                if kind == "port" && _shows_key(records, record)? {
                    realized = realized.map(|key| port.binary_realization(&key));
                }
                if kind == "port" && _totals_key(records, record)? {
                    value = PyValue::None;
                    (read_type, realized) = _or_none(&read_type, realized);
                }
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
                    (read_type, realized) = _captured(records, &r, read_type, realized)?;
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
                        Some(tag) => _civil_type(tag, fact.value_type.nullability),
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
                    let nonzero = _written_nonzero(records, record, token, &operands[1])?;
                    let (binary, problem) = resolved_binary_value_type(
                        token,
                        &arguments[0],
                        &arguments[1],
                        true,
                        nonzero,
                    );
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
                    result = bool_type(_widest(arguments.iter().map(|item| item.nullability))?);
                } else if role == "conditional" && n == 3 {
                    let branches = [arguments[0].clone(), arguments[2].clone()];
                    let common = _common_type(&branches);
                    if arguments[1].resolved_type.name != "Bool" || common.is_none() {
                        error = Some("conditional operands".to_owned());
                    }
                    result = _retyped(
                        common.unwrap_or(&branches[0].resolved_type),
                        _widest([branches[0].nullability, branches[1].nullability])?,
                    );
                } else if role == "membership" && n > 0 {
                    if _common_type(&arguments).is_none() {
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
                    && n == 1
                    && let Some(conversion) = Conversion::read(token)
                {
                    if arguments[0].resolved_type.name != conversion.source {
                        error = Some("cast operand".to_owned());
                    }
                    result = _value_type(
                        conversion.target,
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
                    let beside: Vec<_> = input_facts.iter().collect();
                    let inputs = (input_facts.iter().zip(&civil))
                        .map(|(item, civil)| match civil {
                            Some(tag) => _civil_realization(port, family, tag, item, &beside),
                            None => item.require_realization(),
                        })
                        .collect::<_Compiled<Vec<_>>>()?;
                    let nullable = port.nullability(typed.nullability);
                    let tag = typed.resolved_type.name.as_str();
                    let static_values = _static_values(records, &operands, &input_facts, token)?;
                    let resolved: crate::ports::RowResolved = if role == "scalar_call" {
                        if token == "round" && tag == "Decimal" {
                            let fraction = compiled_fraction(records, &operands[0], |address| {
                                facts.get(address)
                            })?;
                            let arguments = &static_values[1..];
                            port.resolved_decimal_rounding(family, &nullable, &fraction, arguments)
                        } else {
                            port.resolved_scalar_call_realization(
                                family,
                                token,
                                tag,
                                &nullable,
                                &inputs,
                                Some(static_values.as_slice()),
                                compiled_repeatable_operands(records, token, tag, &operands)?,
                                mysql_checked.contains(&*r),
                            )
                        }
                    } else if role == "conditional" {
                        port.resolved_conditional_realization(
                            family,
                            tag,
                            &nullable,
                            &inputs,
                            &static_values,
                        )
                    } else if role == "membership" {
                        port.resolved_membership_realization(family, tag, &nullable, &inputs)
                    } else if role == "cast" {
                        port.resolved_cast_realization(
                            family,
                            tag,
                            Conversion::read(token).and_then(|conversion| conversion.decimal),
                            &nullable,
                            &inputs[0],
                            _operand_origin(port, family, records, &operands[0], &input_facts[0])?,
                        )
                    } else if role == "between" {
                        port.resolved_between_realization(family, tag, &nullable, &inputs)
                    } else if (role == "unary" || role == "not") && token == "not" {
                        Ok(port._bool(family, &nullable))
                    } else if role == "binary" {
                        let origins = (operands.iter().zip(&input_facts))
                            .map(|(operand, item)| {
                                _operand_origin(port, family, records, operand, item)
                                    .map(|origin| origin.map(str::to_owned))
                            })
                            .collect::<_Compiled<Vec<_>>>()?;
                        let mut floats = Vec::new();
                        for (child, item) in operands.iter().zip(&input_facts) {
                            match item.value {
                                _ if !_compiled_written_literal(records, child)? => break,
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
                        )
                    } else if role == "comparison" {
                        if token == "like" || token == "not like" {
                            port.resolved_like_realization(
                                family, tag, &nullable, &inputs[0], &inputs[1],
                            )
                        } else {
                            port.resolved_comparison_realization(
                                family,
                                tag,
                                &nullable,
                                &inputs[0],
                                &inputs[1],
                                Some(token),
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
                        let digits = port._decimal_parameters(family, &inputs[0]);
                        let described = port.literal_representation(tag, &value, family, digits)?;
                        let proven = _literal_range(tag, &arguments[0], &value);
                        let signed = Arc::new(_described_realization(tag, &described, proven)?);
                        Ok(signed.varying(&inputs))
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
                        port.float_sign(family, &inputs[0], &nullable)
                            .ok_or(("", ""))
                    } else if tag == "Duration" {
                        port.duration_sign(token, &inputs[0], &nullable)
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
                    let written = texts.and_then(|texts| texts.get(&*r));
                    let realized = match (resolved, written) {
                        (Ok(text), Some(written)) => port.cast_text(&text, *written),
                        (resolved, _) => resolved.ok(),
                    };
                    let Some(realized) = realized else {
                        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
                    };
                    Some(realized)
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
        for r in records.with("port", "owner", record.get("producer")?)? {
            columns.push(r.get("source")?);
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
            );
            if resolved.is_err() {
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
    if family == "mysql" && texts.is_none() {
        let cast = |fact: &CompiledScalarFact| {
            let (role, token) = fact.operator.as_ref()?;
            (role == "scalar_call" && matches!(token.as_str(), "concat" | "replace"))
                .then(|| port.written_most(fact.realization.as_ref()?))?
        };
        root.texts.get_or_init(|| {
            (facts.iter())
                .filter_map(|(address, fact)| Some((address.clone(), cast(fact)?)))
                .collect()
        });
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
        let common = _common_type(arguments);
        if !arity || common.is_none() {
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
        result = _retyped(common.unwrap_or(&first.resolved_type), nullability);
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
            && ((1..=2).contains(&n) && ["Decimal", "Float"].contains(&name(0))
                || n == 3 && name(0) == "Decimal" && name(2) == "Text")
            && (n == 1 || name(1) == "Int")
            || token == "date_trunc"
                && n == 2
                && name(0) == "Text"
                && ["Date", "Timestamp"].contains(&name(1));
        // `abs` keeps an Int or Float argument's type.
        let kept = token == "abs" && n == 1 && ["Int", "Float", "Duration"].contains(&name(0));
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

/// The header parameter that a window's `default` argument reads.
fn _default_parameter<'a>(
    records: &'a _CompiledRecords,
    arguments: &'a Value,
) -> _Compiled<Option<&'a Address>> {
    for argument in _compiled_tuple(arguments)? {
        if let [role, read] = _compiled_tuple(argument)?
            && _is_str(role, "default")
            && read.kind()? == "parameter_read"
        {
            let read = _compiled_at(records, _compiled_address(read)?)?;
            return Ok(Some(_compiled_address(read.get("parameter")?)?));
        }
    }
    Ok(None)
}

/// The rendered `default` of a window value function's static arguments (None: no default).
fn _window_default(
    port: &dyn crate::ports::CompletionPort,
    r#static: &[(String, crate::ports::WindowStatic)],
    typed: &str,
    family: &str,
    bound: Option<&crate::ports::PyValue>,
) -> _Compiled<Option<String>> {
    use crate::ports::{PyValue, WindowStatic};
    use pietto_ast::ast_nodes::LiteralValue;
    Ok(match r#static.iter().find(|(role, _)| role == "default") {
        None => None,
        Some((_, WindowStatic::Literal(LiteralValue::None))) => Some("NULL".to_owned()),
        Some((_, WindowStatic::Parameter { .. })) => {
            let binding = port.window_binding_default();
            // A bound Text gives its characters, as its realization does.
            Some(match bound.filter(|_| typed == "Text") {
                None => binding.to_owned(),
                Some(PyValue::Str(text)) => {
                    let text = text.as_str().ok_or(SchemaError::Python("ValueError"))?;
                    format!("{binding} {}", text.chars().count())
                }
                Some(_) => format!("{binding} 0"),
            })
        }
        Some((_, WindowStatic::Literal(LiteralValue::Str(text)))) if typed == "Text" => {
            port._text_literal(text, family)
        }
        Some((_, WindowStatic::Literal(literal))) => Some(match literal {
            LiteralValue::Str(text) => text.to_string(),
            LiteralValue::Int(number) => number.decimal_unlimited(),
            LiteralValue::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
            LiteralValue::Float(number) => pyvalue::float::repr(*number),
            LiteralValue::Decimal(number) => number.format_f(),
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
        resolved_binary_value_type, resolved_like_value_type, resolved_unary_value_type,
    };
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
    use std::collections::{HashMap, HashSet};

    let root = &value.root;
    root.verify()?;
    let records = &root.records;
    let query = _compiled_at(records, &root.description.query)?;
    let executable = selected_records(records, query)?;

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
    let (unique_operations, unique_reads) = mysql_unique_expression_sites(family, records)?;
    need(family != "mysql" || unique_operations, "SEMANTIC_DOMAIN")?;
    let ranked = _ranked_values(port, records, query, family)?;
    let single_inputs = single_input_values(records)?;
    let (mysql_checked, mysql_remainders) = if family == "mysql" {
        port.mysql_compiled_cells(records, query)?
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
    let slot_digits = _slot_digits(records, &slots)?;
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
    let parameters = value.parameters.as_deref();
    let texts = _written_texts(port, root, family, &slots, &value.values, parameters)?;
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
    let signed64: HashSet<Address> = _signed64_reads(records)?.into_iter().collect();
    let null_parents = _null_parents(records)?;
    let unread_nulls = _unread_nulls(records, &null_parents)?;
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
    let mut checked: HashSet<Address> = HashSet::new();
    let mut active: HashSet<Address> = HashSet::new();
    for address in by_address.keys() {
        if address.kind == "null_literal" && !unread_nulls.contains(address) {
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
                        scalar_read_port(records, &at_current)?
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
                    _value_dependencies(records, record)?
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
                typed = _civil_type(name, nullability);
                if let Some(child) = inputs.first() {
                    if *child.value_type != *typed
                        || child.nested.is_some()
                        || !_forwards_digits(port, family, child, type_parameters)
                    {
                        return Err(SchemaError::Python("ValueError"));
                    }
                    type_parameters = child.parameters;
                    realization = if physical_required {
                        child.realization.clone()
                    } else {
                        None
                    };
                    if physical_required {
                        let same = match &realization {
                            None => false,
                            Some(realization) => is_described(realization, get("physical")?)?,
                        };
                        if !same {
                            return Err(SchemaError::Python("ValueError"));
                        }
                    }
                } else if physical_required {
                    let expected = _json_loads(get("physical")?)?;
                    realization = _source_value(port, record, name, &expected)?;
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
                typed = _literal_type(records, record, original, &expected_value)?;
                realization = if physical_required {
                    let tag = _compiled_str(get("tag")?)?;
                    let digits = _literal_digits(&slot_digits, &record.address, &typed);
                    let expected =
                        port.literal_representation(tag, &expected_value, family, digits)?;
                    let proven = _literal_range(tag, &typed, &expected_value);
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
                } else if let role = count_roles.get(&current)
                    && let signed64 = signed64.contains(&current)
                    && (signed64 || role.is_some())
                {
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
                    let (mut low, mut high) = match role {
                        Some(role) if !signed64 => (
                            entry(port.count_lower(), role)?,
                            entry(port.count_upper(), family)?,
                        ),
                        _ => (0, i64::MAX),
                    };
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
                    let storage = match family {
                        "postgres" if signed64 => "pg_int8",
                        _ => storage,
                    };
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
                        varies: false,
                        absent: false,
                        obligation: bound_parameters
                            .is_none()
                            .then(|| "structural_count_interval".to_owned()),
                        proven_most: None,
                        origins: std::collections::BTreeSet::new(),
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
                let parents = null_parents
                    .get(&current)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let unread = unread_nulls.contains(&current);
                need(
                    unread || _is_str(site.get("reason")?, _null_reason(parents)),
                    "SEMANTIC_NULL",
                )?;
                // A candidate: a builtin type name or a fact's value type.
                let mut candidates: Vec<
                    Result<String, Arc<pietto_semantic::semantic::model::ValueType>>,
                > = Vec::new();
                if parents.is_empty() {
                    // No value reads it, or it is an output that is only None, which a set
                    // operation alone reads and writes as a NULL of its own: any type does.
                    candidates.push(Ok("Bool".to_owned()));
                }
                let sibling_type = |sibling: &Value| {
                    sibling
                        .address()
                        .and_then(|address| by_address.get(address))
                        .map(|fact| Arc::clone(&fact.value_type))
                };
                for (parent, position) in parents {
                    let position = *position;
                    if parent.address.kind == "window_value" {
                        let arguments = _compiled_tuple(parent.get("arguments")?)?;
                        if let [_, value] = _compiled_tuple(&arguments[position])? {
                            candidates.extend(sibling_type(value).map(Err));
                        }
                        continue;
                    }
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
                        candidates.push(Err(null_bound_type(
                            fact_of(&parent_operands[0])?,
                            fact_of(&parent_operands[3 - position])?,
                        )));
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
                        let here = Value::Address(parent.address.clone());
                        for r#use in records.with("expression_block_use", "operation", &here)? {
                            for column in records.with("port", "owner", r#use.get("producer")?)? {
                                let fact = by_address
                                    .get(&column.address)
                                    .ok_or(SchemaError::Python("KeyError"))?;
                                candidates.push(Err(Arc::clone(&fact.value_type)));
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
                        Ok(name) => _civil_type(&name, EffectiveNullability::Nullable),
                        Err(value_type) => value_type,
                    };
                    if candidate.kind == ValueTypeKind::Known {
                        resolved.push(candidate);
                    }
                }
                let Some(common) = _common_type(&resolved) else {
                    return _compiled_fail("COMPILED_SEMANTIC_NULL");
                };
                typed = _retyped(common, EffectiveNullability::Nullable);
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
                    Value::Str(function) => aggregate_function(function).0,
                    _ => "",
                };
                need(
                    port.aggregate_spelling()
                        .iter()
                        .any(|(name, _)| *name == function)
                        && port.signature_arity(function, inputs.len() as i64),
                    "SEMANTIC_AGGREGATE_SIGNATURE",
                )?;
                let mut lets: Vec<Value> =
                    _field_operands(port, function, _compiled_tuple(get("arguments")?)?).to_vec();
                // `string_agg` takes a computed `let:` value as an order key.
                if function != "string_agg" {
                    for item in _compiled_tuple(get("order_by")?)? {
                        lets.push(_compiled_at_value(records, item)?.get("value")?.clone());
                    }
                }
                for item in &lets {
                    need(
                        !_reads_a_let_value(records, _compiled_address(item)?)?,
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )?;
                }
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
                                    ranked.contains(&Value::Address(record.address.clone())),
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
                            (delimiter.filter(|_| function == "quantile"))
                                .and_then(|fraction| fraction.realization.as_deref()),
                            &retained,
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
                let common = _set_parameters(&inputs);
                need(common.is_some(), "SEMANTIC_SET_TYPE")?;
                let (common, parameters) = common.ok_or(SchemaError::Python("ValueError"))?;
                type_parameters = parameters;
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
                typed = _retyped(&common, nullable);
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
                type_parameters = _window_digits(function, argument);
                let retained = (
                    typed.resolved_type.name.clone(),
                    port.nullability(typed.nullability),
                );
                realization = match argument {
                    _ if !physical_required => None,
                    Some(argument) if !port.window_aggregate_functions().contains(&function) => {
                        let default = _window_default(
                            port,
                            &r#static,
                            &typed.resolved_type.name,
                            family,
                            _default_parameter(records, arguments)?.and_then(|parameter| {
                                bound_parameters.as_ref()?.get(parameter).copied()
                            }),
                        )?;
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
                if kind == "port" && _shows_key(records, record)? {
                    realization = realization.map(|key| port.binary_realization(&key));
                }
                if kind == "port" && _totals_key(records, record)? {
                    expected_value = PyValue::None;
                    (read_type, realization) = _or_none(&read_type, realization);
                }
                nested = first.nested.clone();
                if kind == "port" && nested.is_some() {
                    need(
                        get("logical")?.is_pair("collection", read_type.nullability.value()),
                        "SEMANTIC_COLLECT",
                    )?;
                }
                if kind == "read" && _is_str(get("role")?, "capture") {
                    (read_type, realization) =
                        _captured(records, &current, read_type, realization)?;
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
                let arguments: Vec<Arc<pietto_semantic::semantic::model::ValueType>> =
                    (inputs.iter().zip(&civil))
                        .map(|(item, civil)| match civil {
                            Some(tag) => _civil_type(tag, item.value_type.nullability),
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
                    let nonzero = _written_nonzero(records, record, token, &input(1)?.address)?;
                    let (binary, error) =
                        resolved_binary_value_type(token, left, right, true, nonzero);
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
                    result = bool_type(_widest(arguments.iter().map(|item| item.nullability))?);
                } else if role == "conditional" && n == 3 {
                    let branches = [arguments[0].clone(), arguments[2].clone()];
                    let common = _common_type(&branches);
                    if arguments[1].resolved_type.name != "Bool" || common.is_none() {
                        problem = Some("conditional operands".to_owned());
                    }
                    result = _retyped(
                        common.unwrap_or(&branches[0].resolved_type),
                        _widest([branches[0].nullability, branches[1].nullability])?,
                    );
                } else if role == "membership" && n > 0 {
                    if _common_type(&arguments).is_none() {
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
                    && n == 1
                    && let Some(conversion) = Conversion::read(token)
                {
                    if arguments[0].resolved_type.name != conversion.source {
                        problem = Some("cast operand".to_owned());
                    }
                    result = _value_type(
                        conversion.target,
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
                            Some(tag) => {
                                _civil_realization(port, family, tag, item, &inputs).map(Some)
                            }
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
                        let static_values = _static_values(records, &children, &inputs, token)?;
                        let resolved = domain(if token == "round" && tag == "Decimal" {
                            let value = &children[0];
                            let fraction = compiled_fraction(records, value, |address| {
                                by_address.get(address).copied()
                            })?;
                            let arguments = &static_values[1..];
                            port.resolved_decimal_rounding(family, &nullable, &fraction, arguments)
                        } else {
                            port.resolved_scalar_call_realization(
                                family,
                                token,
                                tag,
                                &nullable,
                                &required()?,
                                Some(static_values.as_slice()),
                                compiled_repeatable_operands(records, token, tag, &children)?,
                                mysql_checked.contains(&current),
                            )
                        })?;
                        match texts.and_then(|texts| texts.get(&current)) {
                            None => Some(resolved),
                            Some(written) => {
                                let cast = port.cast_text(&resolved, *written);
                                need(cast.is_some(), "SEMANTIC_DOMAIN")?;
                                cast
                            }
                        }
                    } else if role == "conditional" {
                        let static_values = _static_values(records, &children, &inputs, token)?;
                        Some(domain(port.resolved_conditional_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?,
                            &static_values,
                        ))?)
                    } else if role == "membership" {
                        Some(domain(port.resolved_membership_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?,
                        ))?)
                    } else if role == "cast" {
                        Some(domain(port.resolved_cast_realization(
                            family,
                            tag,
                            Conversion::read(token).and_then(|conversion| conversion.decimal),
                            &nullable,
                            &required()?[0],
                            _operand_origin(port, family, records, &children[0], input(0)?)?,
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
                        Some(Arc::new(
                            Realization::new(
                                &read.tag,
                                read.storage.clone(),
                                BoolOrStr::Bool(true),
                                read.domain.clone(),
                                read.proven_int_range,
                            )
                            .from_texts([&*read]),
                        ))
                    } else if role == "unary"
                        && let Some(signed) = _signed(&input(0)?.value, token)
                    {
                        expected_value = signed;
                        let digits =
                            port._decimal_parameters(family, &input(0)?.require_realization()?);
                        let expected =
                            port.literal_representation(tag, &expected_value, family, digits)?;
                        let proven = _literal_range(tag, &arguments[0], &expected_value);
                        Some(Arc::new(_described_realization(tag, &expected, proven)?))
                    } else {
                        let origins = (children.iter().zip(&inputs))
                            .map(|(operand, item)| {
                                _operand_origin(port, family, records, operand, item)
                                    .map(|origin| origin.map(str::to_owned))
                            })
                            .collect::<_Compiled<Vec<_>>>()?;
                        let mut floats = Some(Vec::new());
                        for (child, item) in children.iter().zip(&inputs) {
                            match item.value {
                                _ if !_compiled_written_literal(records, child)? => {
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
                                mysql_checked.contains(&current),
                                mysql_remainders.contains(&current),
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
        for r in records.with("port", "owner", record.get("producer")?)? {
            columns.push(fact_of(r.get("source")?)?);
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
            let resolved =
                port.resolved_membership_realization(family, "Bool", &BoolOrStr::Bool(true), &pair);
            need(resolved.is_ok(), "SEMANTIC_DOMAIN")?;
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
    fn compiled_signed_literals() {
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
        let mut records = _CompiledRecords::new();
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
        assert!(_compiled_written_literal(&records, &address("operation", 1)).unwrap());
        assert!(!_compiled_written_literal(&records, &address("operation", 2)).unwrap());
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
        // A quotient stands without its guard in the later copies, so it is no level of its own.
        assert!(rounds(0) && rounds(3) && rounds(5) && rounds(6) && rounds(8));
        // A header parameter, a third level of copies and another relation.
        assert!(!rounds(2) && !rounds(7) && !rounds(10));
        assert!(!repeatable("lpad", "Float", 0) && !repeatable("round", "Decimal", 0));
    }

    #[test]
    fn compiled_ordered_values() {
        use pietto_semantic::semantic::model::EffectiveNullability;
        let address = |kind: &str, position| Address::new(kind, position);
        let a = |kind: &str, position| Value::Address(address(kind, position));
        let mut records = _CompiledRecords::new();
        let mut put = |kind: &str, position, values: Vec<Value>| {
            let record = Record {
                address: address(kind, position),
                values,
            };
            records.insert(Arc::new(record.address.clone()), Arc::new(record));
        };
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
