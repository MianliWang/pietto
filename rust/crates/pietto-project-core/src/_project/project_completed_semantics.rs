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
pyvalue::identity_eq!(ProjectCompletedOrderFacts);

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
pyvalue::identity_eq!(ProjectCompletedRowReferenceFacts);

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

crate::project_str_enum! {
    /// py: `_project/project_completed_semantics.py:312`
    ProjectCompletedSemanticNonConcreteReason {
        /// `LEGACY_FLAT_MODE`
        LegacyFlatMode = "legacy_flat_mode",
        /// `PACKAGE_ROOT_MODE`
        PackageRootMode = "package_root_mode",
        /// `MODULE_IMPORT_CYCLE`
        ModuleImportCycle = "module_import_cycle",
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
pyvalue::identity_eq!(ProjectNonConcreteCompletedSemanticResult);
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
pyvalue::identity_eq!(_ProjectCompletedSemanticRoots);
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
#[derive(Clone)]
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
    /// Native only: whether `diagnostics` are those that the document of its one statement lists.
    pub listed: bool,
    pub ok: bool,
}
pyvalue::identity_eq!(ProjectConcreteCompletedSemanticResult);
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
            listed: false,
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
    use crate::_project::row_expression_type_facts::project_row_schema_to_semantic_row_schema;
    use pietto_ast::ast_nodes::Expr;
    use pietto_semantic::semantic::expressions::_unknown_field_near_diagnostic;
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
    let schema = project_row_schema_to_semantic_row_schema(input, false);
    for item in &ast.get(order).items {
        let expression = ast.get(*item).expression;
        if let Expr::NameExpr(id) = expression {
            let name = &ast.get(id).name;
            if !input.fields.contains_key(name) && !outputs.contains(name) {
                errors.push(_unknown_field_near_diagnostic(ast, expression, &schema, ""));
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
            let own: Vec<usize> = (unknown.iter())
                .filter(|diagnostic| {
                    (diagnostic.message == message || diagnostic.message.starts_with(&hinted))
                        && _within(ast, &diagnostic.location, key_span.clone())
                })
                .map(|diagnostic| Arc::as_ptr(diagnostic) as usize)
                .collect();
            let selected: Vec<usize> = (unknown.iter())
                .filter(|diagnostic| {
                    (diagnostic.message == message
                        || pietto_semantic::semantic::expressions::without_near_name_hint(
                            diagnostic,
                        )
                        .is_some_and(|bare| bare.as_str() == Some(message.as_str())))
                        && _within(ast, &diagnostic.location, name.span.clone())
                })
                .map(|diagnostic| Arc::as_ptr(diagnostic) as usize)
                .collect();
            // An added item, as the copy of a key that a check reads, has the place of the key: one
            // error stays there.
            let kept = own.iter().find(|key| !selected.contains(key));
            if let Some(kept) = kept.or(own.first()) {
                found.extend(selected.into_iter().filter(|item| item != kept));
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

mod compiled;
pub use compiled::{
    _Compiled, _CompiledRecords, _captured, _compiled_declared_null, _compiled_nested_type,
    _compiled_parameter_values, _compiled_written_literal, _field_operands, _let_value,
    _null_arithmetic_type, _ordered_value_type, _ranked_values, _reads_a_let_value, _scalar_value,
    _source_argument, CompiledCompletedSemanticResult, CompiledScalarFact, civil_literals,
    compiled_collected_ports, compiled_literals, compiled_nested_value, compiled_slot_digits,
    derive_compiled_semantics, is_described, verify_compiled_semantics,
};
#[cfg(test)]
use compiled::{_raised, compiled_repeatable_operands};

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
