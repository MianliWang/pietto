//! Mirror of `pietto._project.check` (`src/pietto/_project/check.py`, 2033 lines; Pietto 191f0eed).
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

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, Definition, FunctionDef, Id, ImportItem, ModuleDeclarationKind, ModuleStatement, Script,
    Span,
};
use pietto_ast::syntax_admission::{source_order, unadmitted_syntax_diagnostics};
use pietto_diag::errors::{
    Diagnostic, PIPE_HINT, Severity, SourceLocation, StrOrPath as DiagStrOrPath,
    with_unjoined_pipe_hints,
};
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_compilation::load_package_compilation;
use pietto_package::py::StrOrPath as PackageStrOrPath;
use pietto_project_base::_project::path_trust::{
    _fstat_state, _open_pinned_directory, _supports_directory_relative_open,
    ProjectFilesystemState, ProjectPhysicalIdentity, ProjectPinnedRoot, S_IFREG,
};
use pietto_project_core::_project::model::{
    ProjectConfigLoadResult, ProjectConfigPath, ProjectDiscoveryError, ProjectDiscoveryErrorKind,
    ProjectDiscoveryResult, ProjectInput, ProjectParseCheckResult, ProjectParsedInput, ProjectRoot,
};
use pietto_project_core::_project::model::{
    ProjectSemanticResult, build_empty_project_semantic_result_at,
};
use pietto_project_core::_project::module_bindings::_import_target_path;
use pietto_project_core::_project::module_bindings::{
    _build_project_module_binding_environment_set, ProjectModuleBindingEnvironmentSet,
};
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode, ProjectLogicalModule,
    ProjectModuleIdentity,
};
use pietto_project_core::_project::module_catalog::_build_project_module_catalog_set;
use pietto_project_core::_project::module_exports::{
    _build_project_module_export_surface_set, ProjectModuleExportSurfaceSet,
};
use pietto_project_core::_project::module_graph::{
    _build_project_module_diagnostic_set, _build_project_module_graph, ProjectModuleDiagnosticSet,
    ProjectModuleGraph, import_hints,
};
use pietto_project_core::_project::module_package_compilation::ProjectPackageCompilation;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result_at,
};
use pietto_project_core::_project::project_relationship_predicates::normalize_project_query_names;
use pietto_project_core::_project::query_parameters::{
    query_parameter_diagnostics, query_parameter_unbound_naming_diagnostics,
};
use pietto_project_core::_project::relation_captures::capture_diagnostics;
use pietto_project_core::_project::selected_input_index::{
    ProjectSelectedInputEntry, ProjectSelectedInputIndex,
};
use pietto_project_core::_project::trusted_source::{
    _load_trusted_source, ProjectOverlaySource, ProjectSource, ProjectTrustedSourceFailure,
    ProjectTrustedSourceSnapshot, TrustedSourceLoadError,
};
use pietto_project_core::py::ProjectTrustedSourceSnapshotOrDiagnostic;
use pietto_semantic::_asof_join::lower_latest_rows;
use pietto_semantic::_builtin_shadows::{builtin_shadows, imported_nodes};
use pietto_semantic::_flat_relational_admission::legacy_flat_refused;
use pietto_semantic::ports::SemanticHooksImpl;
use pietto_semantic::py::JoinClauseOrAnyExprOrCallExpr;
use pietto_semantic::semantic::analyzer::name_uncallable_calls;
use pietto_semantic::semantic::analyzer::{
    analyze_project_namespace, module_statement_diagnostics, recursion_limit_diagnostic,
};
use pietto_semantic::semantic::constants::substitute_constants;
use pietto_semantic::semantic::data_rules::{
    CheckSite, check_diagnostics, hidden_queries, relation_names, without_checks,
};
use pietto_semantic::semantic::existence_generators::without_any;
use pietto_semantic::semantic::existence_generators::{
    AnyUseInfo, AnyValueTrace, collect_any_values, normalize_existence_generators,
    rebind_existence_generators,
};
use pietto_semantic::semantic::generators::{group_any_calls, normalize_group_generators};
use pietto_semantic::semantic::inline_functions::{
    DefTemplate, drop_repeated_operand_diagnostics, inline_functions, reserved_import_name,
};
use pietto_semantic::semantic::modern_inputs::normalize_query_names;
use pietto_semantic::semantic::type_aliases::{DepthExceeded, caller_frames, with_caller_frames};
use pietto_syntax::parser_api::{
    MAX_CHAIN_EXPRESSIONS, parse_project_source, source_declares_concat,
};
use pyvalue::hashlib::sha256_hexdigest;
use pyvalue::{PyErrorKind, PyStr};

use crate::_editor_facts::{
    EditorDeclaration, EditorFacts, EditorLink, EditorUse, authored_declarations, editor_binding,
    editor_declaration, editor_link, editor_use,
};
use crate::_project::json_v2::{RelatedLocations, module_related_locations};
use crate::py::ProjectParseCheckResultOrProjectSemanticResult;
use pietto_ast::ast_nodes::NodeKind;
use pietto_project_core::_project::model::{ProjectResolvedTypeKind, ProjectSymbolNamespace};
use pietto_project_core::_project::module_catalog::occ_def_raw;
use pietto_project_core::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, ProjectModuleSemanticFactEnvironment,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_project_core::py::NameExprOrDottedNameExpr;

use crate::_project::constants::{
    ConstantModules, ConstantSetting, Declaration, ImportedConstants, imported_constants,
    module_constant_diagnostics, set_constants, with_imported_constants,
};
use crate::_project::source_selection::{_SELECTED_STATUS, select_project_sources};
use crate::py::ProjectOverlaySourceOrDiagnostic;

/// py: `_project/check.py:116`
pub const _PROJECT_ROOT_PATH: &str = ".";

/// py: `_project/check.py:117`
pub const _PROJECT_CONFIG_PATH: &str = "pietto.toml";

/// py: `_project/check.py:118`
pub const _PROJECT_SOURCE_UTF8_BYTES: i64 = 1048576;

/// py: `_project/check.py:119`
pub const _PARSED_STATUS: &str = "parsed";

/// py: `_project/check.py:120`
pub const _ERROR_STATUS: &str = "error";

/// py: `_project/check.py:126`
pub const _PARTIAL_PASSES: i64 = 5;

/// py: `_project/check.py:130`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDiagnosticsReport {
    pub errors: Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectDiscoveryError>>,
    pub paths: Vec<PyStr>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub related_locations: crate::_project::json_v2::RelatedLocations,
    pub texts: indexmap::IndexMap<PyStr, String>,
    pub not_checked: Vec<(std::sync::Arc<pietto_diag::errors::SourceLocation>, PyStr)>,
}

/// py: `_project/check.py:147`: the editor's one-pass check: diagnostics plus facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectEditorDiagnostics {
    pub report: Arc<ProjectDiagnosticsReport>,
    pub facts: IndexMap<PyStr, Arc<EditorFacts>>,
}

/// One import statement of a module as the editor check reads it: its target and spans.
#[derive(Debug, Clone)]
pub struct _Import {
    /// The target module's path: the authored text, or its K in a package tree.
    pub target: String,
    pub span: Span,
    pub target_span: Span,
}

fn _imports(
    ast: &Ast,
    script: Id<Script>,
    compilation: Option<&ProjectPackageCompilation>,
    importer: &PyStr,
) -> Vec<_Import> {
    ast.get(script)
        .module_statements
        .iter()
        .filter_map(|statement| match *statement {
            ModuleStatement::ImportStatement(id) => {
                let statement = ast.get(id);
                Some(_Import {
                    target: _import_target_path(compilation, importer, &statement.target),
                    span: statement.span.clone(),
                    target_span: statement.target_span.clone(),
                })
            }
            ModuleStatement::ExportStatement(_) => None,
        })
        .collect()
}

/// py: `_project/check.py:157`: check a project for an editor, past the modules that stop the
/// check, in at most `_PARTIAL_PASSES` passes; each selected path in `overlays` is read from the
/// overlay instead of the disk.
pub fn check_project_editor_diagnostics(
    root: &crate::py::StrOrPath,
    overlays: &IndexMap<PyStr, String>,
) -> Arc<ProjectEditorDiagnostics> {
    let mut passes = vec![_check_pass(root, &BTreeSet::new(), overlays)];
    let paths: Vec<PyStr> = passes[0]
        .parse
        .inputs
        .iter()
        .map(|item| item.path.clone())
        .collect();
    let mut imports: IndexMap<PyStr, Vec<_Import>> = IndexMap::new();
    let mut failed: BTreeSet<PyStr> = BTreeSet::new();
    let mut blocked: BTreeSet<PyStr> = BTreeSet::new();
    loop {
        let last = passes.last().expect("one pass");
        let compilation = last.parse.package_compilation.as_deref();
        for parsed in &last.parse.parsed_inputs {
            let found = _imports(&last.ast, parsed.script, compilation, &parsed.path);
            imports.insert(parsed.path.clone(), found);
        }
        if last.stopped.is_empty() || passes.len() == _PARTIAL_PASSES as usize {
            break;
        }
        failed.extend(last.stopped.iter().cloned());
        blocked = paths
            .iter()
            .filter(|path| {
                !failed.contains(*path) && !_imported(&imports, path).is_disjoint(&failed)
            })
            .cloned()
            .collect();
        let left_out: BTreeSet<PyStr> = failed.union(&blocked).cloned().collect();
        if paths.iter().all(|path| left_out.contains(path)) {
            break;
        }
        passes.push(_check_pass(root, &left_out, overlays));
    }
    let left_out: BTreeSet<PyStr> = failed.union(&blocked).cloned().collect();
    let checked: HashMap<&PyStr, usize> = passes
        .iter()
        .enumerate()
        .flat_map(|(position, pass)| {
            pass.parse
                .inputs
                .iter()
                .map(move |item| (&item.path, position))
        })
        .collect();
    let own_errors: HashMap<&PyStr, Vec<Arc<ProjectDiscoveryError>>> = paths
        .iter()
        .map(|path| {
            let errors = passes[checked[path]]
                .parse
                .errors
                .iter()
                .filter(|error| error.path.as_ref() == Some(path))
                .cloned()
                .collect();
            (path, errors)
        })
        .collect();
    let own: HashMap<&PyStr, Vec<Arc<Diagnostic>>> = paths
        .iter()
        .map(|path| {
            let found = passes[checked[path]]
                .diagnostics
                .iter()
                .filter(|item| item.location.path.as_ref() == Some(path))
                .cloned()
                .collect();
            (path, found)
        })
        .collect();
    // Every import cycle has a member with the cycle error, so each module not checked reaches
    // at least one failed module with an error.
    let erring: BTreeSet<PyStr> = failed
        .iter()
        .filter(|path| !own_errors[path].is_empty() || _has_errors(&own[path]))
        .cloned()
        .collect();
    let mut errors: Vec<Arc<ProjectDiscoveryError>> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut related = RelatedLocations::new();
    let mut texts: IndexMap<PyStr, String> = IndexMap::new();
    let mut not_checked: Vec<(Arc<SourceLocation>, PyStr)> = Vec::new();
    let mut facts_by_path: IndexMap<PyStr, Arc<EditorFacts>> = IndexMap::new();
    for path in &paths {
        let pass = &passes[checked[path]];
        for source in &pass.parse.trusted_source_snapshots {
            if source_path(source) == path {
                texts.insert(path.clone(), source_text(source).to_owned());
            }
        }
        if blocked.contains(path) || (failed.contains(path) && !erring.contains(path)) {
            let reached: Vec<PyStr> = _imported(&imports, path)
                .intersection(&erring)
                .cloned()
                .collect();
            not_checked.push(_not_checked(path, &imports[path], &left_out, &reached));
        }
        let (own_errors, own) = (&own_errors[path], &own[path]);
        if !blocked.contains(path) {
            errors.extend(own_errors.iter().cloned());
            diagnostics.extend(own.iter().cloned());
            for item in own {
                if let Some(locations) = pass.related.get(item) {
                    related.insert(Arc::clone(item), locations.clone());
                }
            }
        }
        if !failed.contains(path)
            && !blocked.contains(path)
            && own_errors.is_empty()
            && !_has_errors(own)
            && let Some(facts) = pass.facts.get(path)
        {
            facts_by_path.insert(path.clone(), Arc::clone(facts));
        }
    }
    let last = passes.last().expect("one pass");
    let named = |path: Option<&PyStr>| path.is_some_and(|path| paths.contains(path));
    errors.extend(
        last.parse
            .errors
            .iter()
            .filter(|error| !named(error.path.as_ref()))
            .cloned(),
    );
    for item in last
        .diagnostics
        .iter()
        .filter(|item| !named(item.location.path.as_ref()))
    {
        diagnostics.push(Arc::clone(item));
        if let Some(locations) = last.related.get(item) {
            related.insert(Arc::clone(item), locations.clone());
        }
    }
    Arc::new(ProjectEditorDiagnostics {
        report: Arc::new(ProjectDiagnosticsReport {
            errors,
            paths,
            diagnostics,
            related_locations: related,
            texts,
            not_checked,
        }),
        facts: facts_by_path,
    })
}

fn source_path(source: &ProjectSource) -> &PyStr {
    match source {
        ProjectSource::ProjectTrustedSourceSnapshot(snapshot) => {
            &snapshot.selected_input.identity.path
        }
        ProjectSource::ProjectOverlaySource(overlay) => &overlay.selected_input.identity.path,
    }
}

/// One editor pass (`_check_pass`'s tuple) with the arena its results name.
pub struct _Pass {
    pub ast: Ast,
    pub parse: Arc<ProjectParseCheckResult>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub related: RelatedLocations,
    pub stopped: BTreeSet<PyStr>,
    pub facts: IndexMap<PyStr, Arc<EditorFacts>>,
}

/// py: `_project/check.py:285`: one project check without the modules in `excluded`: its parse
/// check, the diagnostics and related locations the CLI reports for it, the modules it fails when
/// it stops, none when it completes, and the editor facts of a pass that completes. Native only:
/// a schema-4 root is checked as `check --project` checks it, as its package tree.
pub fn _check_pass(
    root: &crate::py::StrOrPath,
    excluded: &BTreeSet<PyStr>,
    overlays: &IndexMap<PyStr, String>,
) -> _Pass {
    let mut ast = Ast::new();
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::PASSES.with_borrow_mut(|passes| passes.push(excluded.clone()));
    let mut changes = Vec::new();
    let mut checks = None;
    let parse = read_project(
        &mut ast,
        root,
        overlays,
        excluded,
        _PASS_FRAMES,
        ProjectAdmission::PackageRoot,
        &[],
        Some(&mut changes),
        None,
        Some(&mut checks),
    );
    let parse = with_import_hints(&ast, parse);
    let mut related = module_related_locations(
        &ProjectParseCheckResultOrProjectSemanticResult::ProjectParseCheckResult(Arc::clone(
            &parse,
        )),
    );
    let explicit = parse.compilation_mode == ProjectCompilationMode::ExplicitModules;
    if parse.ok() {
        // `check --project` reaches it through `check_project_semantics`, 3 frames shallower.
        let (diagnostics, _, semantic_related, stopped, mut facts) = with_caller_frames(3, || {
            _check_project_semantics_with_facts(&mut ast, &parse, true)
        });
        for (path, extra) in changes {
            if let Some(kept) = facts.get_mut(&path) {
                EditorFacts::add_changes(kept, extra);
            }
        }
        related.extend(semantic_related);
        let checked = checks.map(|checks| checks.diagnostics(&mut ast, &diagnostics));
        let diagnostics = parse
            .diagnostics
            .iter()
            .cloned()
            .chain(diagnostics)
            .chain(checked.into_iter().flatten())
            .collect();
        return _Pass {
            ast,
            parse,
            diagnostics,
            related,
            stopped,
            facts,
        };
    }
    let paths: HashSet<&PyStr> = parse.inputs.iter().map(|item| &item.path).collect();
    let stopped = if !explicit
        || parse
            .errors
            .iter()
            .any(|error| !error.path.as_ref().is_some_and(|path| paths.contains(path)))
    {
        BTreeSet::new()
    } else {
        _failed_modules(
            &ast,
            parse.module_diagnostic_facts.as_ref(),
            &parse.errors,
            &parse.diagnostics,
        )
        .into_iter()
        .filter(|path| paths.contains(path))
        .collect()
    };
    _Pass {
        diagnostics: parse.diagnostics.clone(),
        ast,
        parse,
        related,
        stopped,
        facts: IndexMap::new(),
    }
}

/// py: `_project/check.py:330`: the modules a stopped explicit-module check fails: each member of
/// an import cycle, and each module with a discovery error or an error diagnostic other than a
/// module import or export error (unless one of a def, relationship or constant item).
pub fn _failed_modules(
    ast: &Ast,
    facts: Option<&Arc<ProjectModuleDiagnosticSet>>,
    errors: &[Arc<ProjectDiscoveryError>],
    diagnostics: &[Arc<Diagnostic>],
) -> BTreeSet<PyStr> {
    let mut found: BTreeSet<PyStr> = BTreeSet::new();
    let mut kept: HashSet<&Diagnostic> = HashSet::new();
    for fact in facts.into_iter().flat_map(|facts| &facts.facts) {
        let cycles: Vec<_> = fact
            .graph_issues
            .iter()
            .filter_map(|issue| issue.cycle.as_ref())
            .collect();
        found.extend(cycles.iter().flat_map(|cycle| {
            cycle
                .component
                .members
                .iter()
                .map(|member| member.identity.path.clone())
        }));
        let callable = fact
            .export_issues
            .iter()
            .any(|issue| _callable_kind(ast.get(issue.request.source_item).declaration_kind))
            || fact
                .binding_issues
                .iter()
                .map(|issue| &issue.request)
                .chain(fact.graph_issues.iter().flat_map(|issue| &issue.requests))
                .any(|request| _callable_kind(ast.get(request.source_item).declaration_kind));
        if cycles.is_empty() && !callable {
            kept.insert(&fact.diagnostic);
        }
    }
    found.extend(errors.iter().filter_map(|error| error.path.clone()));
    found.extend(
        diagnostics
            .iter()
            .filter(|item| item.severity == Severity::Error && !kept.contains(&***item))
            .filter_map(|item| item.location.path.clone()),
    );
    found
}

/// py: `_project/check.py:374`: the modules `path` imports, directly or through other modules.
pub fn _imported(imports: &IndexMap<PyStr, Vec<_Import>>, path: &PyStr) -> BTreeSet<PyStr> {
    let mut found = BTreeSet::new();
    let mut pending = vec![path.clone()];
    while let Some(next) = pending.pop() {
        for statement in imports.get(&next).into_iter().flatten() {
            let target = PyStr::from(&statement.target);
            if found.insert(target.clone()) {
                pending.push(target);
            }
        }
    }
    found
}

/// py: `_project/check.py:389`: why a module was not checked: the failed modules with errors that
/// it imports, at the target of its first import of a module that was left out.
pub fn _not_checked(
    path: &PyStr,
    statements: &[_Import],
    left_out: &BTreeSet<PyStr>,
    reached: &[PyStr],
) -> (Arc<SourceLocation>, PyStr) {
    let span = &statements
        .iter()
        .filter(|statement| left_out.contains(&PyStr::from(&statement.target)))
        .min_by_key(|statement| (statement.span.line, statement.span.column))
        .expect("ValueError: a left-out module is imported")
        .target_span;
    let listed = match reached {
        [one] => one.clone(),
        [rest @ .., last] => pyvalue::pycat!(PyStr::join(", ", rest), " and ", last),
        [] => panic!("IndexError: a module not checked reaches a failed module"),
    };
    (
        Arc::new(SourceLocation {
            path: Some(path.clone()),
            line: span.line.into(),
            column: span.column.into(),
            end_line: Some(span.end_line.into()),
            end_column: Some(span.end_column.into()),
        }),
        pyvalue::pycat!(
            "Not checked: this module imports ",
            listed,
            ", which ",
            if reached.len() == 1 { "has" } else { "have" },
            " errors."
        ),
    )
}

/// py: `_project/check.py:421`: the project-relative paths that `check --project` selects at
/// `root`, in input order, without reading them. `frames` is `load_project_config`'s. Native only:
/// a schema-4 root selects every module K of its package tree, root and dependency, which the
/// front half reads and verifies; none when it refuses the tree.
pub fn selected_project_paths(root: &PackageStrOrPath, frames: u32) -> Vec<PyStr> {
    let config_result = load_project_config(root, frames);
    if _package_tree(&config_result) {
        // shortcut: each call verifies the tree (reads and hashes every package); share one
        // verification with the check that follows if an editor session shows the cost.
        return load_package_compilation(&config_result, frames).map_or_else(
            |_| Vec::new(),
            |(_, snapshots)| {
                let paths = snapshots
                    .iter()
                    .map(|s| s.selected_input.identity.path.clone());
                paths.collect()
            },
        );
    }
    let selection = select_project_sources(&config_result, &BTreeSet::new());
    selection
        .inputs
        .iter()
        .map(|item| item.path.clone())
        .collect()
}

/// Native only: whether `config_result` activates a schema-4 package root, which a check admitted
/// as `PackageRoot` compiles as its package tree.
fn _package_tree(config_result: &ProjectConfigLoadResult) -> bool {
    config_result.config.as_ref().is_some_and(|config| {
        config.compilation_mode == ProjectCompilationMode::PackageRoot && config.schema_version == 4
    })
}

/// py: `_project/check.py:429`: check project semantics; every diagnostic a project check reports
/// after the parse check's own comes from here, with the related locations its module owner
/// computed.
pub fn check_project_semantics(
    ast: &mut Ast,
    parse_result: &Arc<ProjectParseCheckResult>,
) -> (Vec<Arc<Diagnostic>>, bool, RelatedLocations) {
    let (diagnostics, ok, related, _, _) =
        _check_project_semantics_with_facts(ast, parse_result, false);
    (diagnostics, ok, related)
}

/// py: `_project/check.py:447`: run one semantic pass. With `editor_facts`, also return the
/// modules it fails when it stops, and the editor facts of its modules only when it neither stops
/// nor exceeds the recursion limit; without it, both are empty.
pub fn _check_project_semantics_with_facts(
    ast: &mut Ast,
    parse_result: &Arc<ProjectParseCheckResult>,
    editor_facts: bool,
) -> (
    Vec<Arc<Diagnostic>>,
    bool,
    RelatedLocations,
    BTreeSet<PyStr>,
    IndexMap<PyStr, Arc<EditorFacts>>,
) {
    let mut related = RelatedLocations::new();
    let mut stopped = BTreeSet::new();
    let mut facts = IndexMap::new();
    // Python's try: what it set before a RecursionError (`related`) stays.
    // Python's frame depth at `build_empty_project_semantic_result` here: a frame above the
    // completion's (the LSP root adds its caller frames).
    let depth = i64::try_from(_COMPLETION_DEPTH - 1 + caller_frames()).expect("a frame depth");
    let checked =
        build_empty_project_semantic_result_at(ast, parse_result, depth).and_then(|semantic| {
            related = module_related_locations(
                &ProjectParseCheckResultOrProjectSemanticResult::ProjectSemanticResult(Arc::clone(
                    &semantic,
                )),
            );
            project_semantic_boundary(ast, &semantic).map(|found| (semantic, found))
        });
    let (mut diagnostics, ok) = match checked {
        Ok((semantic_result, (diagnostics, ok))) => {
            if editor_facts {
                stopped = _stopped_modules(ast, parse_result, ok);
                if stopped.is_empty() {
                    facts = _project_editor_facts(ast, &semantic_result);
                    #[cfg(feature = "forge-counters")]
                    crate::forge_counters::PROJECTED.with_borrow_mut(|projected| {
                        projected.push(facts.keys().cloned().collect())
                    });
                }
            }
            (diagnostics, ok)
        }
        Err(error) if error.kind == PyErrorKind::RecursionError => {
            if editor_facts {
                stopped = _stopped_modules(ast, parse_result, false);
            }
            (
                vec![project_recursion_limit_diagnostic(ast, parse_result)],
                false,
            )
        }
        Err(error) => panic!("{error}"),
    };
    if parse_result.compilation_mode == ProjectCompilationMode::ExplicitModules {
        let earlier: HashSet<&Diagnostic> = parse_result
            .diagnostics
            .iter()
            .map(|item| &**item)
            .collect();
        let unique: IndexSet<Arc<Diagnostic>> = diagnostics.into_iter().collect();
        diagnostics = unique
            .into_iter()
            .filter(|item| !earlier.contains(&**item))
            .collect();
    }
    (diagnostics, ok, related, stopped, facts)
}

/// py: `_project/check.py:489`: the modules a semantic pass of `parse` fails when it stops, none
/// when it completes: semantic analysis stops only at an import cycle.
pub fn _stopped_modules(
    ast: &mut Ast,
    parse: &ProjectParseCheckResult,
    ok: bool,
) -> BTreeSet<PyStr> {
    if ok || parse.compilation_mode != ProjectCompilationMode::ExplicitModules {
        return BTreeSet::new();
    }
    let facts = _module_diagnostics(ast, parse);
    _failed_modules(ast, Some(&facts), &[], &[])
}

/// py: `_project/check.py:498`: detach exact schema-v2 declaration, type and FROM resolution
/// facts, and each import path that the module graph resolved to one module.
pub fn _project_editor_facts(
    ast: &mut Ast,
    semantic_result: &ProjectSemanticResult,
) -> IndexMap<PyStr, Arc<EditorFacts>> {
    if semantic_result.compilation_mode != ProjectCompilationMode::ExplicitModules {
        return IndexMap::new();
    }
    let (Some(type_roots), Some(relation_roots), Some(graph)) = (
        &semantic_result.module_type_source_resolutions,
        &semantic_result.module_relation_resolutions,
        &semantic_result.module_graph,
    ) else {
        return IndexMap::new();
    };
    // The graph has one evidence edge for each import item whose module path names a selected
    // module, so the items of one import statement share its one path occurrence.
    let mut links: HashMap<&PyStr, BTreeMap<i64, Arc<EditorLink>>> = HashMap::new();
    for edge in &graph.evidence_edges {
        let request = &edge.request;
        let origin = &edge.origin.identity.path;
        links
            .entry(origin)
            .or_default()
            .entry(request.module_statement_position)
            .or_insert_with(|| {
                editor_link(
                    ast,
                    request.source_statement,
                    &edge.target.identity.path,
                    origin,
                )
            });
    }
    let types: HashMap<&PyStr, _> = type_roots
        .environments
        .iter()
        .map(|environment| (&environment.module.path, environment))
        .collect();
    let relations: HashMap<&PyStr, _> = relation_roots
        .environments
        .iter()
        .map(|environment| (&environment.module.path, environment))
        .collect();
    let semantic_environments: HashMap<&PyStr, _> = semantic_result
        .module_semantic_facts
        .iter()
        .flat_map(|facts| &facts.environments)
        .map(|environment| (&environment.module.path, environment))
        .collect();
    let mut facts = IndexMap::new();
    for module in &semantic_result.modules {
        let Some(parsed) = &module.parsed_input else {
            continue;
        };
        let path = &module.path;
        // The checked script has its def calls inlined and its constants read; the module's
        // authored defs are its scalar callables.
        let mut authored = ast.get(parsed.script).clone();
        authored
            .definitions
            .retain(|item| !matches!(item, Definition::FunctionDef(_)));
        authored.definitions.extend(
            parsed
                .scalar_callables
                .iter()
                .map(|&item| Definition::FunctionDef(item)),
        );
        authored.constants = parsed.constants.iter().map(|(item, _)| *item).collect();
        let authored = ast.push(authored);
        let ast: &Ast = ast;
        let declarations: Vec<Arc<EditorDeclaration>> = authored_declarations(ast, authored)
            .into_iter()
            .filter_map(|definition| editor_declaration(ast, definition, Some(path)))
            .collect();
        let mut uses = Vec::new();
        for resolution in relations
            .get(path)
            .into_iter()
            .flat_map(|environment| &environment.resolutions)
        {
            let target = &resolution.target_symbol.target_occurrence;
            let from_clause = resolution.reference.from_clause.raw();
            let written = target.authored();
            if ast.kind(written) == NodeKind::LetRelationDef {
                // A generated layer of a recursive let has no authored
                // binding. Its source range belongs to the anchor or step.
                if ast
                    .node(written)
                    .span()
                    .is_some_and(|span| span.occurrence != 0)
                {
                    continue;
                }
                let name = ast.node(written).text_field("name").unwrap_or_default();
                let binding =
                    editor_binding(ast, written, "let", Some(&target.identity.module_path));
                uses.push(editor_use(
                    ast,
                    from_clause,
                    &format!("let {name}"),
                    Some(&binding),
                    Some(path),
                ));
                continue;
            }
            // A table-function input or an Unnest let is no declaration that a use can name.
            if target.block_local() {
                continue;
            }
            let Some(declaration) = editor_declaration(
                ast,
                occ_def_raw(&target.definition),
                Some(&target.identity.module_path),
            ) else {
                continue;
            };
            uses.push(editor_use(
                ast,
                from_clause,
                &format!(
                    "{} {}",
                    target.identity.declaration_kind.value(),
                    target.identity.declared_name
                ),
                Some(&declaration),
                Some(path),
            ));
        }
        for resolution in types
            .get(path)
            .into_iter()
            .flat_map(|environment| &environment.type_resolutions)
        {
            if resolution.canonical_kind == ProjectResolvedTypeKind::Unknown {
                continue;
            }
            let declaration = resolution.direct_symbol.as_ref().and_then(|symbol| {
                editor_declaration(
                    ast,
                    occ_def_raw(&symbol.target_occurrence.definition),
                    Some(&symbol.target_occurrence.identity.module_path),
                )
            });
            uses.push(editor_use(
                ast,
                resolution.reference.type_expr.raw(),
                &format!(
                    "{} {}",
                    resolution.canonical_kind.value(),
                    resolution.canonical_name
                ),
                declaration.as_ref(),
                Some(path),
            ));
        }
        if let Some(environment) = semantic_environments.get(path) {
            uses.extend(_reference_uses(ast, environment, path));
        }
        facts.insert(
            module.path.clone(),
            Arc::new(EditorFacts {
                declarations,
                uses,
                links: links
                    .get(path)
                    .map(|found| found.values().cloned().collect())
                    .unwrap_or_default(),
            }),
        );
    }
    facts
}

/// py: `_project/check.py:636`: one use for each name that a `let` value, `select` item or
/// `where` of a relation without JOIN reads, when its retained candidate bucket is concrete and
/// holds one candidate. The occurrence that inlining a def adds again has no use.
pub fn _reference_uses(
    ast: &Ast,
    environment: &ProjectModuleSemanticFactEnvironment,
    path: &PyStr,
) -> Vec<Arc<EditorUse>> {
    let mut uses = Vec::new();
    for relation in &environment.relation_facts {
        let reads_source = relation.resolution.as_ref().is_some_and(|resolution| {
            matches!(
                resolution.target_symbol.target_occurrence.definition,
                OccDef::Definition(Definition::SourceDef(_))
            )
        });
        let references = relation
            .let_bindings
            .iter()
            .flat_map(|binding| &binding.references)
            .chain(
                relation
                    .select_facts
                    .iter()
                    .flat_map(|selection| &selection.references),
            )
            .chain(
                relation
                    .where_fact
                    .iter()
                    .flat_map(|found| &found.references),
            );
        for reference in references {
            let expression = match reference.expression {
                NameExprOrDottedNameExpr::NameExpr(id) => id.raw(),
                NameExprOrDottedNameExpr::DottedNameExpr(id) => id.raw(),
            };
            let field = &reference.input_field;
            let lets = &reference.let_candidates;
            if ast
                .node(expression)
                .span()
                .is_some_and(|span| span.occurrence != 0)
                || reference.status != ProjectModuleCandidateBucketStatus::Concrete
                || !reference.selected_output_candidates.is_empty()
                || usize::from(field.is_some()) + lets.len() != 1
            {
                continue;
            }
            let (target, detail) = match field {
                None => {
                    let target = editor_binding(ast, lets[0].raw(), "let", Some(path));
                    let detail = target.detail.clone();
                    (Some(target), detail)
                }
                Some(field) => (
                    field
                        .field_def
                        .filter(|_| reads_source)
                        .map(|field_def| editor_binding(ast, field_def.raw(), "field", None)),
                    format!("field {}", field.name),
                ),
            };
            uses.push(editor_use(
                ast,
                expression,
                &detail,
                target.as_ref(),
                Some(path),
            ));
        }
    }
    uses
}

/// Python's frame depth at `build_project_completed_semantic_result` on the `check --project`
/// path (CPython 3.13.13, `tools/capbound2/frames_probe.py`): `_check_project_semantics_with_facts`
/// is the 7th frame, then `project_semantic_boundary` and itself. The LSP's is 3 deeper
/// (`caller_frames`).
const _COMPLETION_DEPTH: usize = 9;

/// py: `_project/check.py:688`: the completed boundary for explicit-module project checks and the
/// legacy-flat semantic checks for legacy-flat ones.
///
/// # Errors
/// The completion's `RecursionError`.
pub fn project_semantic_boundary(
    ast: &mut Ast,
    semantic_result: &Arc<ProjectSemanticResult>,
) -> Result<(Vec<Arc<Diagnostic>>, bool), pyvalue::PyError> {
    Ok(match semantic_result.compilation_mode {
        ProjectCompilationMode::ExplicitModules => {
            match build_project_completed_semantic_result_at(
                ast,
                semantic_result,
                _COMPLETION_DEPTH + caller_frames(),
            )? {
                ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(found) => {
                    (found.diagnostics.clone(), found.ok)
                }
                ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(
                    found,
                ) => (found.diagnostics.clone(), found.ok),
            }
        }
        ProjectCompilationMode::LegacyFlat => check_legacy_flat_semantics(ast, semantic_result),
        _ => (semantic_result.diagnostics.clone(), semantic_result.ok()),
    })
}

/// Python's frames at `load_project_config` (and `_finish_selected_input`, its sibling) on the
/// `check --project` path: the console script, `main`, `_main`, `_run_check_command`,
/// `_run_project_check`, `check_project_parse_only` and `_check_project_parse_only`. A deeper
/// caller (`explain --project`, `emit-sql --project`) passes its own to [`_parse_only`].
const _CHECK_FRAMES: u32 = 1000 - 7;

/// Python's frames there on the LSP's path: the console script, `main`, `_main`, `serve`,
/// `_Server.run`, `_analyse`, `_check_root`, `check_project_editor_diagnostics`, `_check_pass`,
/// `check_project_parse_only` and `_check_project_parse_only` (CPython 3.13.13 refuses a
/// pietto.toml nested 492 levels here, 494 on `check --project`).
const _PASS_FRAMES: u32 = 1000 - 11;

/// Native only (package compilation): which roots a parse-only check admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectAdmission {
    /// Schema 1 and 2 roots; a package root (schema 3 or 4) is refused, as in Python.
    Default,
    /// Also a schema-4 package root, compiled as its package tree (PC4).
    PackageRoot,
    /// As `PackageRoot`, and a schema 1 root stops after its selection, before any source is
    /// read: `explain --project` refuses it whole (PC2.09).
    RelationColumns,
}

/// py: `_project/check.py:706`: load, select, read and parse the project's sources into `ast`
/// (the call's one arena) without semantic analysis, leaving out each project-relative path in
/// `exclude`. A selected path in `overlays` is read from that editor text instead of the disk.
pub fn check_project_parse_only(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    overlays: Option<&IndexMap<PyStr, String>>,
    exclude: &BTreeSet<PyStr>,
) -> Arc<ProjectParseCheckResult> {
    check_project_parse_only_admitted(ast, root, overlays, exclude, ProjectAdmission::Default)
}

/// Native only: [`check_project_parse_only`] under `admission`.
pub fn check_project_parse_only_admitted(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    overlays: Option<&IndexMap<PyStr, String>>,
    exclude: &BTreeSet<PyStr>,
    admission: ProjectAdmission,
) -> Arc<ProjectParseCheckResult> {
    let empty = IndexMap::new();
    _parse_only_admitted(
        ast,
        root,
        overlays.unwrap_or(&empty),
        exclude,
        _CHECK_FRAMES,
        admission,
    )
}

/// `check_project_parse_only` with `frames` at `load_project_config`: the Python frames it may
/// push, its own included (the recursion limit, 1000, less the frames above it).
pub fn _parse_only(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    overlays: &IndexMap<PyStr, String>,
    exclude: &BTreeSet<PyStr>,
    frames: u32,
) -> Arc<ProjectParseCheckResult> {
    _parse_only_admitted(
        ast,
        root,
        overlays,
        exclude,
        frames,
        ProjectAdmission::Default,
    )
}

/// Native only: [`_parse_only`] under `admission`.
pub fn _parse_only_admitted(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    overlays: &IndexMap<PyStr, String>,
    exclude: &BTreeSet<PyStr>,
    frames: u32,
    admission: ProjectAdmission,
) -> Arc<ProjectParseCheckResult> {
    let result = _check_project_parse_only(ast, root, overlays, exclude, frames, admission);
    with_import_hints(ast, result)
}

fn with_import_hints(
    ast: &Ast,
    result: Arc<ProjectParseCheckResult>,
) -> Arc<ProjectParseCheckResult> {
    if result.compilation_mode != ProjectCompilationMode::ExplicitModules {
        return result;
    }
    let exports = || {
        // The catalogs add views to their arena, so they are built in a copy: a hint reads only
        // the surfaces' names and kinds.
        let mut scratch = ast.clone();
        let index = result
            .selected_input_index
            .as_ref()
            .expect("AssertionError: selected_input_index is not None");
        let catalogs = _build_project_module_catalog_set(&mut scratch, &result.modules)
            .unwrap_or_else(|error| panic!("{error}"));
        let bindings = _build_project_module_binding_environment_set(
            &scratch,
            index,
            &result.modules,
            &catalogs,
            result.package_compilation.as_ref(),
        )
        .unwrap_or_else(|error| panic!("{error}"));
        _build_project_module_export_surface_set(
            &scratch,
            &catalogs,
            &bindings.imported_export_candidates,
        )
        .unwrap_or_else(|error| panic!("{error}"))
    };
    let hinted = import_hints(
        ast,
        &result.diagnostics,
        &result.parsed_inputs,
        &exports,
        result.package_compilation.as_deref(),
    );
    // As the project JSON v2 contract states, an explicit-module check reports a diagnostic equal
    // to an earlier one once, at its first position.
    let unique: IndexSet<Arc<Diagnostic>> = hinted.iter().cloned().collect();
    if unique.len() == hinted.len() && hinted == result.diagnostics {
        return result;
    }
    Arc::new(ProjectParseCheckResult {
        diagnostics: unique.into_iter().collect(),
        ..(*result).clone()
    })
}

fn package_root(root: &crate::py::StrOrPath) -> PackageStrOrPath {
    match root {
        crate::py::StrOrPath::Str(text) => PackageStrOrPath::Str(text.clone()),
        crate::py::StrOrPath::Path(path) => PackageStrOrPath::Path(path.clone()),
    }
}

/// py: `_project/check.py:753`; `frames` is `load_project_config`'s. Native only: under
/// `PackageRoot` admission a schema-4 root is checked as its package tree (PC.02 (3) (i)), its
/// modules at their project-relative paths and read from the bytes the front half verified.
pub fn _check_project_parse_only(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    overlays: &IndexMap<PyStr, String>,
    exclude: &BTreeSet<PyStr>,
    frames: u32,
    admission: ProjectAdmission,
) -> Arc<ProjectParseCheckResult> {
    read_project(
        ast,
        root,
        overlays,
        exclude,
        frames,
        admission,
        &[],
        None,
        None,
        None,
    )
}

/// [`check_project_parse_only_admitted`] of `root`'s files on disk and, when a module declares a
/// check block, the same opened sources with each check read as the queries that hold it.
pub fn check_project_parse_with_checks(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    admission: ProjectAdmission,
    settings: &[ConstantSetting],
) -> (Arc<ProjectParseCheckResult>, Option<CheckInputs>) {
    parse_with_checks(ast, root, _CHECK_FRAMES, admission, settings)
}

/// [`check_project_parse_with_checks`] with `frames` at `load_project_config` (`_parse_only`).
pub fn parse_with_checks(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    frames: u32,
    admission: ProjectAdmission,
    settings: &[ConstantSetting],
) -> (Arc<ProjectParseCheckResult>, Option<CheckInputs>) {
    let mut checks = None;
    let result = read_project(
        ast,
        root,
        &IndexMap::new(),
        &BTreeSet::new(),
        frames,
        admission,
        settings,
        None,
        None,
        Some(&mut checks),
    );
    (with_import_hints(ast, result), checks)
}

/// A target that casts literals before applying unary signs needs the
/// minimum as one signed Int. Keep the ordinary project for the first
/// check, including syntax and semantics of all unselected owners; and the
/// project's check blocks, which every command that checks it checks too.
pub fn parse_for_sql(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    frames: u32,
    admission: ProjectAdmission,
    settings: &[ConstantSetting],
    anchor_ints: bool,
) -> (
    Arc<ProjectParseCheckResult>,
    Option<SignedInputs>,
    Option<CheckInputs>,
) {
    let (mut signed, mut checks) = (None, None);
    let parsed = read_project(
        ast,
        root,
        &IndexMap::new(),
        &BTreeSet::new(),
        frames,
        admission,
        settings,
        None,
        anchor_ints.then_some(&mut signed),
        Some(&mut checks),
    );
    (with_import_hints(ast, parsed), signed, checks)
}

/// Native only (Q17): [`parse_for_sql`] of the `schema_version = 2` project whose selected sources
/// are exactly `modules`, each a module path and its text, in path order. It opens no root,
/// configuration or file.
///
/// # Errors
/// `ValueError` for a path that no selected source can have, or paths out of order.
pub fn read_memory_project(
    ast: &mut Ast,
    modules: &[(PyStr, String)],
    settings: &[ConstantSetting],
    frames: u32,
    anchor_ints: bool,
) -> Result<
    (
        Arc<ProjectParseCheckResult>,
        Option<SignedInputs>,
        Option<CheckInputs>,
    ),
    pyvalue::PyError,
> {
    if !modules.is_sorted_by(|left, right| left.0 < right.0) {
        return Err(pyvalue::PyError {
            kind: PyErrorKind::ValueError,
            message: "In-memory project modules must be in path order.".to_owned(),
        });
    }
    // No file has these states: they only keep the selection's facts distinct and consistent.
    let state = |inode: usize, size: usize| ProjectFilesystemState {
        physical_identity: ProjectPhysicalIdentity {
            device: 0,
            inode: inode as u128,
        },
        file_type: S_IFREG,
        size: size as i64,
        mtime_ns: 0,
        ctime_ns: 0,
    };
    let root = PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" });
    let mut snapshots = Vec::with_capacity(modules.len());
    for (position, (path, text)) in modules.iter().enumerate() {
        let identity = Arc::new(ProjectModuleIdentity::new(path)?);
        let state = Arc::new(state(position + 2, text.len()));
        let selected_input = Arc::new(ProjectSelectedInputEntry {
            identity,
            position: position as i64,
            project_input: Arc::new(ProjectInput {
                path: path.clone(),
                status: _SELECTED_STATUS.to_owned(),
            }),
            canonical_path: pyvalue::path::joinpath(&root, path)?,
            logical_leaf_state: Arc::clone(&state),
            final_target_state: Arc::clone(&state),
            final_leaf_is_symlink: false,
            symlink_target: None,
        });
        snapshots.push(Arc::new(ProjectTrustedSourceSnapshot {
            selected_input,
            byte_count: text.len() as i64,
            sha256: sha256_hexdigest(text.as_bytes()),
            source_text: text.clone(),
            constants: Vec::new(),
            opened_target_state: state,
        }));
    }
    let pinned_root = Arc::new(ProjectPinnedRoot {
        display_path: _PROJECT_ROOT_PATH.to_owned(),
        invocation_path: root.clone(),
        canonical_path: root,
        physical_identity: state(1, 0).physical_identity,
    });
    let selection = snapshot_selection(None, None, pinned_root, &snapshots)?;
    let (mut signed, mut checks) = (None, None);
    let parsed = read_selection(
        ast,
        &selection,
        None,
        Some(&snapshots),
        &IndexMap::new(),
        settings,
        frames,
        None,
        anchor_ints.then_some(&mut signed),
        Some(&mut checks),
    );
    Ok((with_import_hints(ast, parsed), signed, checks))
}

/// The same opened sources, with direct signs lowered before inlining.
/// A minus outside a call cannot rescue an out-of-range argument.
/// Also the sources whose check blocks stand as their queries ([`CheckInputs`]).
pub struct SignedInputs {
    selection: Arc<ProjectDiscoveryResult>,
    package: Option<Arc<ProjectPackageCompilation>>,
    frames: u32,
    read: Vec<_Read>,
    /// The nodes that the conditions of the check blocks added (`_MAX_EXPANDED_NODES`).
    expanded: Cell<i64>,
}

impl SignedInputs {
    pub fn finish(self, ast: &mut Ast) -> Arc<ProjectParseCheckResult> {
        let result = finish_project(
            ast,
            &self.selection,
            self.package,
            self.frames,
            self.read,
            &self.expanded,
        );
        with_import_hints(ast, result)
    }
}

/// The same opened sources with each check block read as the queries that hold it
/// (`data_rules::hidden_queries`), the checks so read, and what their names and selects refuse.
pub struct CheckInputs {
    inputs: SignedInputs,
    sites: Vec<CheckSite>,
    diagnostics: Vec<Arc<Diagnostic>>,
    /// What parsing the sources reported, which the project reports itself.
    parsed: IndexSet<Arc<Diagnostic>>,
}

impl CheckInputs {
    /// The diagnostics of the checks: their names and selects, and what checking the project
    /// with their queries reports inside them, but what parsing the sources reported, in source
    /// order. `own` is what checking the project without its checks reported.
    pub fn diagnostics(self, ast: &mut Ast, own: &[Arc<Diagnostic>]) -> Vec<Arc<Diagnostic>> {
        // shortcut: a project that declares a check is checked twice, about doubling
        // `check --project`'s time; check the checks' queries in the one pass if that cost shows.
        let project = self.inputs.finish(ast);
        let mut found: Vec<Arc<Diagnostic>> = project
            .diagnostics
            .iter()
            .filter(|diagnostic| !self.parsed.contains(*diagnostic))
            .cloned()
            .collect();
        if project.ok() {
            found.extend(check_project_semantics(ast, &project).0);
        }
        let mut diagnostics = self.diagnostics;
        diagnostics.extend(check_diagnostics(&self.sites, &found, own));
        diagnostics.sort_by(|left, right| source_order(left).cmp(&source_order(right)));
        diagnostics
    }
}

/// A project's semantic `diagnostics` and whether they are `ok`, with the diagnostics of its
/// check blocks (`checks`) after them.
pub fn with_check_diagnostics(
    ast: &mut Ast,
    checks: Option<CheckInputs>,
    mut diagnostics: Vec<Arc<Diagnostic>>,
    ok: bool,
) -> (Vec<Arc<Diagnostic>>, bool) {
    let found = checks.map_or_else(Vec::new, |checks| checks.diagnostics(ast, &diagnostics));
    let ok = ok && !_has_errors(&found);
    diagnostics.extend(found);
    (diagnostics, ok)
}

/// The read inputs with each check block read as the queries that hold it, the checks so read,
/// what their names and selects refuse, and what parsing the inputs reported.
type CheckInputParts = (
    Vec<_Read>,
    Vec<CheckSite>,
    Vec<Arc<Diagnostic>>,
    IndexSet<Arc<Diagnostic>>,
);

/// The read inputs again with each check block read as the queries that hold it, when a module
/// declares one and every input was read.
fn check_inputs(
    ast: &mut Ast,
    inputs: &[_Read],
    explicit_modules: bool,
    expanded: &Cell<i64>,
) -> Option<CheckInputParts> {
    if !inputs
        .iter()
        .any(|input| matches!(input, _Read::Input(item) if !pietto_semantic::semantic::data_rules::checks(ast, item.ast).is_empty()))
    {
        return None;
    }
    let mut read = Vec::with_capacity(inputs.len());
    let (mut sites, mut diagnostics, mut parsed) = (Vec::new(), Vec::new(), IndexSet::new());
    // A schema-1 project's modules share one namespace, so a check's name is taken by any
    // module's table, query or earlier check.
    let mut shared: HashSet<String> = inputs
        .iter()
        .filter(|_| !explicit_modules)
        .filter_map(|input| match input {
            _Read::Input(item) => Some(relation_names(ast, item.ast)),
            _ => None,
        })
        .flatten()
        .collect();
    for input in inputs {
        let _Read::Input(item) = input else {
            return None;
        };
        let mut own: HashSet<String>;
        let taken = if explicit_modules {
            own = relation_names(ast, item.ast);
            &mut own
        } else {
            &mut shared
        };
        let script = match hidden_queries(ast, item.ast, taken, expanded) {
            Some(hidden) => {
                sites.extend(hidden.sites);
                diagnostics.extend(hidden.diagnostics);
                hidden.script
            }
            None => item.ast,
        };
        parsed.extend(item.diagnostics.iter().cloned());
        read.push(admit_input(
            ast,
            &item.entry,
            item.trusted_source.clone(),
            item.diagnostics.clone(),
            item.ast,
            script,
            explicit_modules,
        ));
    }
    Some((read, sites, diagnostics, parsed))
}

fn signed_inputs(ast: &mut Ast, inputs: &[_Read]) -> Option<Vec<_Read>> {
    use pietto_ast::ast_nodes::{LiteralExpr, LiteralValue, Node, NodeId};
    use pietto_semantic::semantic::constants::minimum_magnitude;
    use pietto_semantic::semantic::inline_functions::_rebuild;

    fn minimum_span(ast: &Ast, node: NodeId) -> Option<&Span> {
        if let Node::UnaryExpr(sign) = ast.node(node)
            && sign.operator == "-"
            && minimum_magnitude(ast, sign.operand.raw())
        {
            return Some(&sign.span);
        }
        None
    }

    if !ast.ids().any(|id| minimum_span(ast, id).is_some()) {
        return None;
    }
    let mut read = Vec::with_capacity(inputs.len());
    let mut changed = false;
    for input in inputs {
        let _Read::Input(item) = input else {
            return None;
        };
        let raw = _rebuild(
            ast,
            item.ast.raw(),
            &mut |ast, _, node| {
                let Some(span) = minimum_span(ast, node) else {
                    return node;
                };
                ast.push(LiteralExpr {
                    span: span.clone(),
                    value: LiteralValue::Int(i64::MIN.into()),
                })
                .raw()
            },
            None,
        );
        changed |= raw != item.ast.raw();
        read.push(admit_input(
            ast,
            &item.entry,
            item.trusted_source.clone(),
            item.diagnostics.clone(),
            item.ast,
            ast.cast(raw)?,
            true,
        ));
    }
    changed.then_some(read)
}

// Local to one pass. A retry gets its own facts from its own opened inputs.
type EditorChanges = Vec<(PyStr, EditorFacts)>;

fn read_project(
    ast: &mut Ast,
    root: &crate::py::StrOrPath,
    overlays: &IndexMap<PyStr, String>,
    exclude: &BTreeSet<PyStr>,
    frames: u32,
    admission: ProjectAdmission,
    settings: &[ConstantSetting],
    changes: Option<&mut EditorChanges>,
    signed: Option<&mut Option<SignedInputs>>,
    checks: Option<&mut Option<CheckInputs>>,
) -> Arc<ProjectParseCheckResult> {
    let config_result = load_project_config(&package_root(root), frames);
    // The front half reads and verifies the disk bytes before any overlay is looked at, so an
    // overlay never reaches the compilation or a digest.
    let package = if admission != ProjectAdmission::Default && _package_tree(&config_result) {
        match load_package_compilation(&config_result, frames) {
            Ok(found) => Some(found),
            Err(errors) => return _package_front_half_error(&config_result, errors),
        }
    } else {
        None
    };
    let (selection, snapshots) = match &package {
        Some((_, snapshots)) => _package_selection(&config_result, snapshots, exclude),
        None => (select_project_sources(&config_result, exclude), Vec::new()),
    };
    if !selection.errors.is_empty() {
        return selection_error(&selection, selection.errors.clone());
    }
    if admission == ProjectAdmission::RelationColumns
        && selection.compilation_mode == ProjectCompilationMode::LegacyFlat
        && selection.selected_input_index.is_some()
    {
        return selection_error(&selection, Vec::new());
    }
    let compilation = (package.as_ref()).map(|(compilation, _)| Arc::clone(compilation));
    read_selection(
        ast,
        &selection,
        compilation,
        package.is_some().then_some(&snapshots),
        overlays,
        settings,
        frames,
        changes,
        signed,
        checks,
    )
}

/// Read and finish a selection's sources: an overlay's text, else the snapshot in `snapshots`
/// (one for each entry), else, without snapshots, the file.
fn read_selection(
    ast: &mut Ast,
    selection: &Arc<ProjectDiscoveryResult>,
    package: Option<Arc<ProjectPackageCompilation>>,
    snapshots: Option<&Vec<Arc<ProjectTrustedSourceSnapshot>>>,
    overlays: &IndexMap<PyStr, String>,
    settings: &[ConstantSetting],
    frames: u32,
    mut changes: Option<&mut EditorChanges>,
    signed: Option<&mut Option<SignedInputs>>,
    checks: Option<&mut Option<CheckInputs>>,
) -> Arc<ProjectParseCheckResult> {
    let (Some(pinned_root), Some(index)) =
        (&selection.pinned_root, &selection.selected_input_index)
    else {
        return _selection_resource_error(selection);
    };
    let explicit_modules = selection.compilation_mode == ProjectCompilationMode::ExplicitModules;
    // Every input is read and admitted first, so imports bind each def to its declaring module
    // before any def call is inlined; each input still reports in selected order.
    let mut read: Vec<_Read> = Vec::new();
    let mut chain_expressions_left = MAX_CHAIN_EXPRESSIONS;
    for (position, entry) in index.entries.iter().enumerate() {
        // D7: editor text stands in for a root package's module only; a dependency's module
        // is always read from its verified bytes, whatever the editor holds.
        let overlay = overlays.get(&entry.identity.path).filter(|_| {
            package.as_ref().is_none_or(|compilation| {
                (compilation.module_package.get(&entry.identity))
                    .is_some_and(|&owner| compilation.packages[owner].root)
            })
        });
        let source = match (overlay, snapshots) {
            (Some(text), _) => _InputSource::Overlay(text),
            (None, Some(snapshots)) => _InputSource::Verified(&snapshots[position]),
            (None, None) => _InputSource::Disk,
        };
        let outcome = read_input(
            ast,
            pinned_root,
            entry,
            source,
            explicit_modules,
            changes.as_deref_mut(),
            &mut chain_expressions_left,
        );
        let stop = matches!(&outcome, _Read::Outcome(found) if found.3.first().is_some_and(|error| error.path.is_none()));
        read.push(outcome);
        if stop {
            break;
        }
    }
    if let Err(error) = set_constants(
        ast,
        &mut read,
        settings,
        explicit_modules,
        package.as_deref(),
    ) {
        return selection_error(selection, vec![error]);
    }
    if explicit_modules
        && let Some(slot) = signed
        && let Some(alternate) = signed_inputs(ast, &read)
    {
        *slot = Some(SignedInputs {
            selection: selection.clone(),
            package: package.clone(),
            frames,
            read: alternate,
            expanded: Cell::new(0),
        });
    }
    let expanded = Cell::new(0);
    if let Some(slot) = checks
        && let Some((alternate, sites, diagnostics, parsed)) =
            check_inputs(ast, &read, explicit_modules, &expanded)
    {
        *slot = Some(CheckInputs {
            inputs: SignedInputs {
                selection: selection.clone(),
                package: package.clone(),
                frames,
                read: alternate,
                expanded,
            },
            sites,
            diagnostics,
            parsed,
        });
    }
    finish_project(ast, selection, package, frames, read, &Cell::new(0))
}

fn finish_project(
    ast: &mut Ast,
    selection: &ProjectDiscoveryResult,
    package_compilation: Option<Arc<ProjectPackageCompilation>>,
    frames: u32,
    mut read: Vec<_Read>,
    expanded: &Cell<i64>,
) -> Arc<ProjectParseCheckResult> {
    let index = selection
        .selected_input_index
        .as_ref()
        .expect("selected inputs");
    let pinned_root = selection.pinned_root.as_ref().expect("pinned root");
    let explicit_modules = selection.compilation_mode == ProjectCompilationMode::ExplicitModules;
    let def_imports = if explicit_modules {
        _def_imports(ast, index, &read, package_compilation.as_ref())
    } else {
        None
    };
    let mut finished: HashMap<usize, (_InputOutcome, Vec<Arc<Diagnostic>>, Vec<Arc<Diagnostic>>)> =
        HashMap::new();
    let mut templates: IndexMap<PyStr, IndexMap<String, Arc<DefTemplate>>> = IndexMap::new();
    let mut unadmitted_paths: BTreeSet<PyStr> = BTreeSet::new();
    let mut constant_modules = ConstantModules::new(ast, &read);
    for position in _inline_order(&read, def_imports.as_ref()) {
        let _Read::Input(item) = &mut read[position] else {
            unreachable!("AssertionError: an inlined input was read")
        };
        let any_trace = item.any_trace.take();
        let _Read::Input(item) = &read[position] else {
            unreachable!()
        };
        let (imported, failed, blocked) =
            _imported_templates(ast, item, def_imports.as_ref(), &templates, &read);
        let constants = imported_constants(ast, item, def_imports.as_ref(), &mut constant_modules);
        let path = item.entry.identity.path.clone();
        let relationships = def_imports
            .as_ref()
            .and_then(|found| found.relationships.get(&path))
            .cloned()
            .unwrap_or_default();
        let (mut own, mut captured, mut parameter_positions) =
            (IndexMap::new(), Vec::new(), Vec::new());
        let outcome = _finish_selected_input(
            ast,
            item,
            any_trace,
            explicit_modules,
            &imported,
            &failed,
            blocked,
            &constants,
            Some(&mut own),
            &relationships,
            Some(&mut captured),
            Some(&mut parameter_positions),
            Some(&mut unadmitted_paths),
            frames,
            expanded,
        );
        finished.insert(position, (outcome, captured, parameter_positions));
        templates.insert(path, own);
    }
    let mut inputs: Vec<Arc<ProjectInput>> = Vec::new();
    let mut parsed_inputs: Vec<Arc<ProjectParsedInput>> = Vec::new();
    let mut errors: Vec<Arc<ProjectDiscoveryError>> = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut raw_capture_diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut raw_parameter_positions: Vec<Arc<Diagnostic>> = Vec::new();
    let mut trusted_source_snapshots: Vec<ProjectSource> = Vec::new();
    for (position, item) in read.into_iter().enumerate() {
        let outcome = match item {
            _Read::Input(_) => {
                let (outcome, captured, parameter_positions) = finished
                    .remove(&position)
                    .expect("every read input is finished");
                raw_capture_diagnostics.extend(captured);
                raw_parameter_positions.extend(parameter_positions);
                outcome
            }
            _Read::Outcome(outcome) => outcome,
        };
        let (
            parsed_input,
            parsed_semantic_input,
            trusted_source_snapshot,
            input_errors,
            input_diagnostics,
        ) = outcome;
        let entry = &index.entries[position];
        inputs.push(parsed_input);
        parsed_inputs.extend(parsed_semantic_input);
        trusted_source_snapshots.extend(trusted_source_snapshot);
        let stop = input_errors
            .first()
            .is_some_and(|error| error.path.is_none());
        errors.extend(input_errors);
        diagnostics.extend(input_diagnostics);
        if stop {
            let next = usize::try_from(entry.position).expect("a position") + 1;
            inputs.extend(index.entries[next..].iter().map(|remaining| {
                Arc::new(ProjectInput {
                    path: remaining.identity.path.clone(),
                    status: _ERROR_STATUS.to_owned(),
                })
            }));
            break;
        }
    }
    if selection.compilation_mode == ProjectCompilationMode::LegacyFlat
        && diagnostics
            .iter()
            .any(|item| item.message.ends_with(PIPE_HINT))
        && trusted_source_snapshots
            .iter()
            .any(|item| source_declares_concat(source_text(item)))
    {
        // One namespace: a file's `concat` names another file's callable.
        diagnostics = with_unjoined_pipe_hints(&diagnostics);
    }
    let modules =
        _build_project_logical_modules(selection.compilation_mode, &inputs, &parsed_inputs)
            .unwrap_or_else(|error| panic!("{error}"));
    let result = Arc::new(ProjectParseCheckResult {
        root: Some(selection.root.clone().unwrap_or_else(|| {
            Arc::new(ProjectRoot {
                path: PyStr::from(_PROJECT_ROOT_PATH),
            })
        })),
        config_path: Some(selection.config_path.clone().unwrap_or_else(|| {
            Arc::new(ProjectConfigPath {
                path: _PROJECT_CONFIG_PATH.to_owned(),
            })
        })),
        inputs,
        errors,
        diagnostics,
        parsed_inputs,
        compilation_mode: selection.compilation_mode,
        modules,
        pinned_root: Some(Arc::clone(pinned_root)),
        selected_input_index: Some(Arc::clone(index)),
        trusted_source_snapshots,
        module_diagnostic_facts: None,
        package_compilation,
    });
    result
        .__post_init__()
        .unwrap_or_else(|error| panic!("{error}"));
    if result.compilation_mode == ProjectCompilationMode::ExplicitModules {
        // These occurrences need canonical aliases/LET dependencies. All other header errors stop
        // the check here, after the module errors once every module parsed and passed syntax
        // admission; parse and admission errors stop it before them.
        let deferred = |item: &Arc<Diagnostic>| {
            raw_capture_diagnostics
                .iter()
                .chain(&raw_parameter_positions)
                .any(|deferred| Arc::ptr_eq(deferred, item))
        };
        let naming_input = Arc::new(ProjectParseCheckResult {
            diagnostics: result
                .diagnostics
                .iter()
                .filter(|item| !deferred(item))
                .cloned()
                .collect(),
            ..(*result).clone()
        });
        if !naming_input.ok() || def_imports.as_ref().is_some_and(|found| found.stop) {
            if !result.errors.is_empty()
                || !unadmitted_paths.is_empty()
                || result
                    .inputs
                    .iter()
                    .any(|item| item.status != _PARSED_STATUS)
            {
                return result;
            }
            return _with_module_diagnostics(
                ast,
                &result,
                &result,
                &result.diagnostics,
                def_imports.as_ref(),
            );
        }
        let normalized = normalize_project_query_names(ast, &naming_input);
        let positions: HashMap<&PyStr, usize> = result
            .inputs
            .iter()
            .enumerate()
            .map(|(position, item)| (&item.path, position))
            .collect();
        let no_path = PyStr::new();
        let position_of =
            |item: &Diagnostic| positions[item.location.path.as_ref().unwrap_or(&no_path)];
        if normalized.ok() {
            let mut admission: Vec<Arc<Diagnostic>> = Vec::new();
            assert_eq!(
                normalized.parsed_inputs.len(),
                naming_input.parsed_inputs.len()
            );
            for (source, authored) in normalized
                .parsed_inputs
                .iter()
                .zip(&naming_input.parsed_inputs)
            {
                // One frame shallower than the first pass, which admitted the same script.
                let mut captured = capture_diagnostics(ast, source.script, frames)
                    .expect("the first capture pass admitted this script");
                captured.sort_by(|left, right| source_order(left).cmp(&source_order(right)));
                admission.extend(
                    captured
                        .iter()
                        .map(|item| _with_project_relative_path(item, &source.path)),
                );
                admission.extend(
                    query_parameter_unbound_naming_diagnostics(ast, authored.script, source.script)
                        .iter()
                        .map(|item| _with_project_relative_path(item, &source.path)),
                );
                // Python reuses each earlier equal occurrence here: identity only.
                admission.extend(
                    query_parameter_diagnostics(ast, source.script, None)
                        .iter()
                        .map(|item| _with_project_relative_path(item, &source.path)),
                );
            }
            let mut admitted: Vec<Arc<Diagnostic>> = normalized
                .diagnostics
                .iter()
                .cloned()
                .chain(admission)
                .collect();
            admitted.sort_by_key(|item| position_of(item));
            if !_has_errors(&admitted) {
                return Arc::new(ProjectParseCheckResult {
                    diagnostics: admitted,
                    ..(*normalized).clone()
                });
            }
            return _with_module_diagnostics(
                ast,
                &normalized,
                &naming_input,
                &admitted,
                def_imports.as_ref(),
            );
        }
        let mut deferred_order: Vec<Arc<Diagnostic>> = normalized
            .diagnostics
            .iter()
            .chain(&raw_capture_diagnostics)
            .chain(&raw_parameter_positions)
            .cloned()
            .collect();
        deferred_order.sort_by(|left, right| {
            let key = |item: &Diagnostic| {
                let (_, line, column, code, end_line, end_column) = source_order(item);
                (
                    position_of(item),
                    line,
                    column,
                    code.to_owned(),
                    end_line,
                    end_column,
                )
            };
            key(left).cmp(&key(right))
        });
        return _with_module_diagnostics(
            ast,
            &normalized,
            &naming_input,
            &deferred_order,
            def_imports.as_ref(),
        );
    }
    if result.compilation_mode == ProjectCompilationMode::LegacyFlat
        && result.ok()
        && !result.parsed_inputs.is_empty()
    {
        return _resolve_legacy_flat_query_names(ast, &result);
    }
    result
}

/// Native only: a schema-4 root whose package tree the front half refused: its errors, nothing
/// selected or read.
fn _package_front_half_error(
    config_result: &ProjectConfigLoadResult,
    errors: Vec<Arc<ProjectDiscoveryError>>,
) -> Arc<ProjectParseCheckResult> {
    Arc::new(ProjectParseCheckResult {
        root: config_result.root.clone(),
        config_path: config_result.config_path.clone(),
        inputs: Vec::new(),
        errors,
        diagnostics: Vec::new(),
        parsed_inputs: Vec::new(),
        compilation_mode: ProjectCompilationMode::PackageRoot,
        modules: Vec::new(),
        pinned_root: config_result.pinned_root.clone(),
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_diagnostic_facts: None,
        package_compilation: None,
    })
}

/// Native only: the selection of a mounted package tree, every module of every package at its
/// project-relative path in that order but those in `exclude`, compiled as explicit modules; and
/// the verified snapshots of the modules it keeps, parallel to its entries.
fn _package_selection(
    config_result: &ProjectConfigLoadResult,
    snapshots: &[Arc<ProjectTrustedSourceSnapshot>],
    exclude: &BTreeSet<PyStr>,
) -> (
    Arc<ProjectDiscoveryResult>,
    Vec<Arc<ProjectTrustedSourceSnapshot>>,
) {
    let pinned_root = config_result
        .pinned_root
        .clone()
        .expect("AssertionError: a mounted package tree has a pinned root");
    // Positions stay dense: a module after a left-out one moves up, its snapshot with it.
    let kept: Vec<Arc<ProjectTrustedSourceSnapshot>> = snapshots
        .iter()
        .filter(|snapshot| !exclude.contains(&snapshot.selected_input.identity.path))
        .enumerate()
        .map(|(position, snapshot)| {
            let position = i64::try_from(position).expect("a position");
            if snapshot.selected_input.position == position {
                return Arc::clone(snapshot);
            }
            let selected_input = Arc::new(ProjectSelectedInputEntry {
                position,
                ..(*snapshot.selected_input).clone()
            });
            Arc::new(ProjectTrustedSourceSnapshot {
                selected_input,
                ..(**snapshot).clone()
            })
        })
        .collect();
    let selection = snapshot_selection(
        config_result.root.clone(),
        config_result.config_path.clone(),
        pinned_root,
        &kept,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    (selection, kept)
}

/// The explicit-module selection whose entries are those of `snapshots`.
fn snapshot_selection(
    root: Option<Arc<ProjectRoot>>,
    config_path: Option<Arc<ProjectConfigPath>>,
    pinned_root: Arc<ProjectPinnedRoot>,
    snapshots: &[Arc<ProjectTrustedSourceSnapshot>],
) -> Result<Arc<ProjectDiscoveryResult>, pyvalue::PyError> {
    let entries: Vec<Arc<ProjectSelectedInputEntry>> = snapshots
        .iter()
        .map(|snapshot| Arc::clone(&snapshot.selected_input))
        .collect();
    let inputs: Vec<Arc<ProjectInput>> = entries
        .iter()
        .map(|entry| Arc::clone(&entry.project_input))
        .collect();
    let mode = ProjectCompilationMode::ExplicitModules;
    let modules = _build_project_logical_modules(mode, &inputs, &[])?;
    let index = ProjectSelectedInputIndex::new(Arc::clone(&pinned_root), entries)?;
    Ok(Arc::new(ProjectDiscoveryResult {
        root: Some(root.unwrap_or_else(|| {
            Arc::new(ProjectRoot {
                path: PyStr::from(_PROJECT_ROOT_PATH),
            })
        })),
        config_path: Some(config_path.unwrap_or_else(|| {
            Arc::new(ProjectConfigPath {
                path: _PROJECT_CONFIG_PATH.to_owned(),
            })
        })),
        inputs,
        errors: Vec::new(),
        compilation_mode: mode,
        modules,
        pinned_root: Some(pinned_root),
        selected_input_index: Some(Arc::new(index)),
    }))
}

fn source_text(source: &ProjectSource) -> &str {
    match source {
        ProjectSource::ProjectTrustedSourceSnapshot(snapshot) => &snapshot.source_text,
        ProjectSource::ProjectOverlaySource(overlay) => &overlay.source_text,
    }
}

/// py: `_project/check.py:988`: `result`, a parse check of an explicit-module project whose every
/// module parsed and passed syntax admission but which stops before semantic analysis, with
/// `diagnostics` after the module import and export errors of the `authored` modules. Passing
/// `&result.diagnostics` itself keeps a result without module errors as it is.
pub fn _with_module_diagnostics(
    ast: &mut Ast,
    result: &Arc<ProjectParseCheckResult>,
    authored: &Arc<ProjectParseCheckResult>,
    diagnostics: &[Arc<Diagnostic>],
    def_imports: Option<&_DefImports>,
) -> Arc<ProjectParseCheckResult> {
    if let Some(found) = def_imports.filter(|found| found.stop) {
        let module_diagnostics = Arc::clone(&found.facts);
        return Arc::new(ProjectParseCheckResult {
            diagnostics: module_diagnostics
                .diagnostics
                .iter()
                .chain(&found.diagnostics)
                .chain(diagnostics)
                .cloned()
                .collect(),
            module_diagnostic_facts: Some(module_diagnostics),
            ..(**result).clone()
        });
    }
    let mut parsed_inputs = Vec::with_capacity(authored.parsed_inputs.len());
    let mut changed = false;
    for parsed in &authored.parsed_inputs {
        let script = ast.get(parsed.script);
        if !script
            .definitions
            .iter()
            .any(|item| matches!(item, Definition::FunctionDef(_)))
        {
            parsed_inputs.push(Arc::clone(parsed));
            continue;
        }
        let mut script = script.clone();
        script
            .definitions
            .retain(|item| !matches!(item, Definition::FunctionDef(_)));
        changed = true;
        parsed_inputs.push(Arc::new(ProjectParsedInput {
            script: ast.push(script),
            ..(**parsed).clone()
        }));
    }
    let authored = if changed {
        Arc::new(ProjectParseCheckResult {
            modules: _build_project_logical_modules(
                authored.compilation_mode,
                &authored.inputs,
                &parsed_inputs,
            )
            .unwrap_or_else(|error| panic!("{error}")),
            parsed_inputs,
            ..(**authored).clone()
        })
    } else {
        Arc::clone(authored)
    };
    let module_diagnostics = _module_diagnostics(ast, &authored);
    if module_diagnostics.diagnostics.is_empty()
        && std::ptr::eq(diagnostics, result.diagnostics.as_slice())
    {
        return Arc::clone(result);
    }
    Arc::new(ProjectParseCheckResult {
        diagnostics: module_diagnostics
            .diagnostics
            .iter()
            .chain(diagnostics)
            .cloned()
            .collect(),
        module_diagnostic_facts: Some(module_diagnostics),
        ..(**result).clone()
    })
}

/// py: `_project/check.py:1053`
pub fn _module_diagnostics(
    ast: &mut Ast,
    result: &ProjectParseCheckResult,
) -> Arc<ProjectModuleDiagnosticSet> {
    let index = result
        .selected_input_index
        .as_ref()
        .expect("AssertionError: selected_input_index is not None");
    _module_facts(
        ast,
        index,
        &result.modules,
        result.package_compilation.as_ref(),
    )
    .3
}

/// py: `_project/check.py:1061`: the import bindings, export surfaces, import graph and module
/// errors of the parsed modules of an explicit-module project.
pub fn _module_facts(
    ast: &mut Ast,
    selected_input_index: &Arc<ProjectSelectedInputIndex>,
    modules: &[Arc<ProjectLogicalModule>],
    compilation: Option<&Arc<ProjectPackageCompilation>>,
) -> (
    Arc<ProjectModuleBindingEnvironmentSet>,
    Arc<ProjectModuleExportSurfaceSet>,
    Arc<ProjectModuleGraph>,
    Arc<ProjectModuleDiagnosticSet>,
) {
    let fail = |error: pyvalue::PyError| -> ! { panic!("{error}") };
    let catalogs = _build_project_module_catalog_set(ast, modules).unwrap_or_else(|e| fail(e));
    let bindings = _build_project_module_binding_environment_set(
        ast,
        selected_input_index,
        modules,
        &catalogs,
        compilation,
    )
    .unwrap_or_else(|e| fail(e));
    let exports = _build_project_module_export_surface_set(
        ast,
        &catalogs,
        &bindings.imported_export_candidates,
    )
    .unwrap_or_else(|e| fail(e));
    let graph = _build_project_module_graph(selected_input_index, modules, &bindings)
        .unwrap_or_else(|e| fail(e));
    let diagnostics = _build_project_module_diagnostic_set(ast, &graph, &exports, &bindings)
        .unwrap_or_else(|e| fail(e));
    (bindings, exports, graph, diagnostics)
}

/// py: `_project/check.py:1103`: the import and export items that only inlining, relationship
/// binding and constant reads need: a def's, a relationship's and a constant's.
fn _callable_kind(kind: ModuleDeclarationKind) -> bool {
    matches!(
        kind,
        ModuleDeclarationKind::Def
            | ModuleDeclarationKind::Relationship
            | ModuleDeclarationKind::Constant
    )
}

/// py: `_project/check.py:1109`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _DefImports {
    pub bound: IndexMap<PyStr, IndexMap<String, (PyStr, String)>>,
    pub relationships: IndexMap<PyStr, Vec<(String, PyStr, String)>>,
    /// The constants each module imports: the local name, the import item, and the module and
    /// name of the declaration.
    pub constants: IndexMap<PyStr, Vec<(String, Id<ImportItem>, PyStr, String)>>,
    /// The types and relations each module imports, by namespace and local name.
    pub declared: IndexMap<PyStr, IndexMap<(ProjectSymbolNamespace, String), Declaration>>,
    pub blocked: BTreeSet<PyStr>,
    pub facts: Arc<ProjectModuleDiagnosticSet>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub stop: bool,
}

/// py: `_project/check.py:1131`: bind the def, relationship and constant imports of an
/// explicit-module project whose every module parsed and passed syntax admission, each a
/// declaration of its module (the callable view). A project without an import or export item of
/// one, and without a constant, has none.
pub fn _def_imports(
    ast: &mut Ast,
    selected_input_index: &Arc<ProjectSelectedInputIndex>,
    read: &[_Read],
    compilation: Option<&Arc<ProjectPackageCompilation>>,
) -> Option<_DefImports> {
    let inputs: Vec<&_ReadInput> = read
        .iter()
        .filter_map(|item| match item {
            _Read::Input(input) => Some(input),
            _Read::Outcome(_) => None,
        })
        .collect();
    if inputs.len() != selected_input_index.entries.len()
        || inputs
            .iter()
            .any(|item| !item.gate.is_empty() || !item.existence_diagnostics.is_empty())
        || !inputs.iter().any(|item| {
            _callable_items(ast, item.script) || !ast.get(item.script).constants.is_empty()
        })
    {
        return None;
    }
    let parsed: Vec<Arc<ProjectParsedInput>> = inputs
        .iter()
        .map(|item| {
            Arc::new(_parsed_input(
                item.entry.identity.path.clone(),
                item.script,
                true,
            ))
        })
        .collect();
    let project_inputs: Vec<Arc<ProjectInput>> = parsed
        .iter()
        .map(|item| {
            Arc::new(ProjectInput {
                path: item.path.clone(),
                status: _PARSED_STATUS.to_owned(),
            })
        })
        .collect();
    let modules = _build_project_logical_modules(
        ProjectCompilationMode::ExplicitModules,
        &project_inputs,
        &parsed,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let (bindings, exports, graph, facts) =
        _module_facts(ast, selected_input_index, &modules, compilation);
    let cycle_of: HashMap<&PyStr, usize> = graph
        .components
        .iter()
        .enumerate()
        .filter(|(_, component)| component.is_cyclic())
        .flat_map(|(position, component)| {
            component
                .members
                .iter()
                .map(move |member| (&member.identity.path, position))
        })
        .collect();
    let mut stop = exports
        .surfaces
        .iter()
        .flat_map(|surface| &surface.issues)
        .any(|issue| _callable_kind(ast.get(issue.request.source_item).declaration_kind))
        || bindings
            .environments
            .iter()
            .flat_map(|environment| &environment.issues)
            .any(|issue| _callable_kind(ast.get(issue.request.source_item).declaration_kind));
    let mut bound: IndexMap<PyStr, IndexMap<String, (PyStr, String)>> = IndexMap::new();
    let mut relationships: IndexMap<PyStr, Vec<(String, PyStr, String)>> = IndexMap::new();
    let mut constants: IndexMap<PyStr, Vec<(String, Id<ImportItem>, PyStr, String)>> =
        IndexMap::new();
    let mut declared: IndexMap<PyStr, IndexMap<_, Declaration>> = IndexMap::new();
    let mut blocked: BTreeSet<PyStr> = BTreeSet::new();
    let mut found: Vec<Arc<Diagnostic>> = Vec::new();
    for environment in &bindings.environments {
        let path = &environment.module.path;
        for binding in &environment.bindings {
            let request = &binding.request;
            let item = ast.get(request.source_item);
            let kind = item.declaration_kind;
            let local = &binding.identity.local_binding_name;
            let target = &binding.target_identity;
            if !_callable_kind(kind) {
                declared.entry(path.clone()).or_default().insert(
                    (target.namespace, local.clone()),
                    (
                        target.module_path.clone(),
                        target.namespace,
                        target.declared_name.clone(),
                    ),
                );
                continue;
            }
            if let Some(cycle) = cycle_of.get(path)
                && Some(cycle) == cycle_of.get(&PyStr::from(&request.target_module_path))
            {
                stop = true;
                if kind == ModuleDeclarationKind::Def {
                    blocked.insert(path.clone());
                }
            } else if kind == ModuleDeclarationKind::Constant {
                // A name it cannot have is refused with the module's own constants.
                constants.entry(path.clone()).or_default().push((
                    local.clone(),
                    request.source_item,
                    target.module_path.clone(),
                    target.declared_name.clone(),
                ));
            } else if reserved_import_name(local) {
                found.push(_span_diagnostic(
                    "PIE-S2398",
                    &format!(
                        "Import binding {local} has the name of a built-in function; a {} cannot \
                         shadow one",
                        kind.value()
                    ),
                    &item.span,
                    path,
                ));
            } else if kind == ModuleDeclarationKind::Def {
                bound.entry(path.clone()).or_default().insert(
                    local.clone(),
                    (target.module_path.clone(), target.declared_name.clone()),
                );
            } else {
                relationships.entry(path.clone()).or_default().push((
                    local.clone(),
                    target.module_path.clone(),
                    target.declared_name.clone(),
                ));
            }
        }
    }
    let stop = stop || !found.is_empty();
    Some(_DefImports {
        bound,
        relationships,
        constants,
        declared,
        blocked,
        facts,
        diagnostics: found,
        stop,
    })
}

/// A parsed input with only its path and script (the dataclass defaults for the rest);
/// `callable_view` is `check._callable_view(script)`.
pub fn _parsed_input(path: PyStr, script: Id<Script>, callable_view: bool) -> ProjectParsedInput {
    ProjectParsedInput {
        path,
        script,
        scalar_callables: Vec::new(),
        exported_defs: Vec::new(),
        exported_relationships: Vec::new(),
        constants: Vec::new(),
        imported_relationships: Vec::new(),
        imported_nodes: BTreeSet::new(),
        existence_generators: Vec::new(),
        existence_values: Vec::new(),
        authored_script: None,
        callable_view,
    }
}

/// py: `_project/check.py:1246`: whether `script` imports or exports a def, a relationship
/// or a constant.
pub fn _callable_items(ast: &Ast, script: Id<Script>) -> bool {
    ast.get(script)
        .module_statements
        .iter()
        .any(|statement| match *statement {
            ModuleStatement::ImportStatement(id) => ast
                .get(id)
                .items
                .iter()
                .any(|item| _callable_kind(ast.get(*item).declaration_kind)),
            ModuleStatement::ExportStatement(id) => ast
                .get(id)
                .items
                .iter()
                .any(|item| _callable_kind(ast.get(*item).declaration_kind)),
        })
}

/// py: `_project/check.py:1256`: the positions of the read inputs, each after the modules that
/// declare a def it imports, otherwise in selected order.
pub fn _inline_order(read: &[_Read], def_imports: Option<&_DefImports>) -> Vec<usize> {
    let positions: IndexMap<&PyStr, usize> = read
        .iter()
        .enumerate()
        .filter_map(|(position, item)| match item {
            _Read::Input(input) => Some((&input.entry.identity.path, position)),
            _Read::Outcome(_) => None,
        })
        .collect();
    let mut ordered: IndexSet<usize> = IndexSet::new();
    for &root in positions.values() {
        let mut pending = vec![(root, false)];
        while let Some((position, ready)) = pending.pop() {
            if ordered.contains(&position) {
                continue;
            }
            if ready {
                ordered.insert(position);
                continue;
            }
            pending.push((position, true));
            let _Read::Input(item) = &read[position] else {
                unreachable!("AssertionError: an ordered input was read")
            };
            let path = &item.entry.identity.path;
            let Some(found) = def_imports.filter(|found| !found.blocked.contains(path)) else {
                continue;
            };
            for (declaring, _) in found
                .bound
                .get(path)
                .into_iter()
                .flat_map(|b| b.values())
                .rev()
            {
                let declaring = positions[declaring];
                if !ordered.contains(&declaring) {
                    pending.push((declaring, false));
                }
            }
        }
    }
    ordered.into_iter().collect()
}

/// py: `_project/check.py:1293`: the checked defs a module imports, by the names it binds, the
/// defs it imports whose own module did not inline them, and whether it is blocked.
pub fn _imported_templates(
    ast: &Ast,
    item: &_ReadInput,
    def_imports: Option<&_DefImports>,
    templates: &IndexMap<PyStr, IndexMap<String, Arc<DefTemplate>>>,
    read: &[_Read],
) -> (
    IndexMap<String, Arc<DefTemplate>>,
    IndexMap<String, Id<FunctionDef>>,
    bool,
) {
    let path = &item.entry.identity.path;
    let Some(def_imports) = def_imports else {
        let blocked =
            ast.get(item.script)
                .module_statements
                .iter()
                .any(|statement| match *statement {
                    ModuleStatement::ImportStatement(id) => {
                        ast.get(id).items.iter().any(|imported| {
                            ast.get(*imported).declaration_kind == ModuleDeclarationKind::Def
                        })
                    }
                    ModuleStatement::ExportStatement(_) => false,
                });
        return (IndexMap::new(), IndexMap::new(), blocked);
    };
    if def_imports.blocked.contains(path) {
        return (IndexMap::new(), IndexMap::new(), true);
    }
    let mut imported = IndexMap::new();
    let mut failed = IndexMap::new();
    for (local, (declaring, name)) in def_imports.bound.get(path).into_iter().flatten() {
        if let Some(template) = templates.get(declaring).and_then(|own| own.get(name)) {
            imported.insert(local.clone(), Arc::clone(template));
            continue;
        }
        let definition = read
            .iter()
            .filter_map(|other| match other {
                _Read::Input(other) if other.entry.identity.path == *declaring => Some(other),
                _ => None,
            })
            .flat_map(|other| &ast.get(other.script).definitions)
            .find_map(|definition| match *definition {
                Definition::FunctionDef(id) if ast.get(id).name == *name => Some(id),
                _ => None,
            })
            .expect("StopIteration: the declaring module holds the def");
        failed.insert(local.clone(), definition);
    }
    let blocked = !failed.is_empty();
    (imported, failed, blocked)
}

/// py: `_project/check.py:1335`: `script` without its def, relationship and constant import
/// and export items, which no later reader sees.
pub fn _without_callable_items(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    if !_callable_items(ast, script) {
        return script;
    }
    let mut node = ast.get(script).clone();
    retain_items(ast, &mut node, |kind| !_callable_kind(kind));
    ast.push(node)
}

/// Keep the import and export items of the kinds `keep` admits; each statement stays, so a module
/// still depends on every module it names.
pub(super) fn retain_items(
    ast: &mut Ast,
    script: &mut Script,
    keep: impl Fn(ModuleDeclarationKind) -> bool,
) {
    for statement in &mut script.module_statements {
        *statement = match *statement {
            ModuleStatement::ImportStatement(id) => {
                let mut kept = ast.get(id).clone();
                kept.items
                    .retain(|item| keep(ast.get(*item).declaration_kind));
                ModuleStatement::ImportStatement(ast.push(kept))
            }
            ModuleStatement::ExportStatement(id) => {
                let mut kept = ast.get(id).clone();
                kept.items
                    .retain(|item| keep(ast.get(*item).declaration_kind));
                ModuleStatement::ExportStatement(ast.push(kept))
            }
        };
    }
}

/// py: `_project/check.py:1357`: the names of the declarations of `kind` that `script` exports.
pub fn _exported(ast: &Ast, script: Id<Script>, kind: ModuleDeclarationKind) -> Vec<String> {
    ast.get(script)
        .module_statements
        .iter()
        .filter_map(|statement| match *statement {
            ModuleStatement::ExportStatement(id) => Some(id),
            ModuleStatement::ImportStatement(_) => None,
        })
        .flat_map(|id| &ast.get(id).items)
        .map(|item| ast.get(*item))
        .filter(|item| item.declaration_kind == kind)
        .map(|item| item.local_name.clone())
        .collect()
}

/// py: `_project/check.py:1369`
pub fn _span_diagnostic(code: &str, message: &str, span: &Span, path: &PyStr) -> Arc<Diagnostic> {
    Arc::new(Diagnostic {
        code: code.to_owned(),
        severity: Severity::Error,
        message: PyStr::from(message),
        location: Arc::new(SourceLocation {
            path: Some(
                span.path
                    .as_deref()
                    .filter(|written| !written.is_empty())
                    .unwrap_or(path)
                    .clone(),
            ),
            line: span.line.into(),
            column: span.column.into(),
            end_line: Some(span.end_line.into()),
            end_column: Some(span.end_column.into()),
        }),
        suggestion: None,
    })
}

/// py: `_project/check.py:1384`: resolve each `let name = value` of a legacy-flat project in its
/// one shared namespace, as the project's semantic analysis does.
pub fn _resolve_legacy_flat_query_names(
    ast: &mut Ast,
    result: &Arc<ProjectParseCheckResult>,
) -> Arc<ProjectParseCheckResult> {
    let scripts: Vec<Id<Script>> = result
        .parsed_inputs
        .iter()
        .map(|parsed| parsed.script)
        .collect();
    let namespace = _shared_namespace(ast, &scripts);
    let (resolved, _) = normalize_query_names(ast, namespace, &[], None);
    let mut definitions = ast.get(resolved).definitions.clone().into_iter();
    let mut parsed_inputs = Vec::with_capacity(result.parsed_inputs.len());
    let mut changed = false;
    for parsed in &result.parsed_inputs {
        let old = ast.get(parsed.script).definitions.clone();
        let own: Vec<Definition> = old
            .iter()
            .map(|_| definitions.next().expect("one resolved definition each"))
            .collect();
        if own == old {
            parsed_inputs.push(Arc::clone(parsed));
            continue;
        }
        let mut script = ast.get(parsed.script).clone();
        script.definitions = own;
        changed = true;
        parsed_inputs.push(Arc::new(ProjectParsedInput {
            script: ast.push(script),
            authored_script: Some(parsed.script),
            ..(**parsed).clone()
        }));
    }
    if !changed {
        return Arc::clone(result);
    }
    Arc::new(ProjectParseCheckResult {
        modules: _build_project_logical_modules(
            result.compilation_mode,
            &result.inputs,
            &parsed_inputs,
        )
        .unwrap_or_else(|error| panic!("{error}")),
        parsed_inputs,
        ..(**result).clone()
    })
}

/// py: `_project/check.py:1423`: the selected scripts of a legacy-flat project read as one script
/// in module order.
pub fn _shared_namespace(ast: &mut Ast, scripts: &[Id<Script>]) -> Id<Script> {
    let mut namespace = ast.get(scripts[0]).clone();
    namespace.definitions = scripts
        .iter()
        .flat_map(|&script| ast.get(script).definitions.clone())
        .collect();
    namespace.relationships = scripts
        .iter()
        .flat_map(|&script| ast.get(script).relationships.clone())
        .collect();
    namespace.relationship_templates = scripts
        .iter()
        .flat_map(|&script| ast.get(script).relationship_templates.clone())
        .collect();
    namespace.module_statements = scripts
        .iter()
        .flat_map(|&script| ast.get(script).module_statements.clone())
        .collect();
    ast.push(namespace)
}

/// py: `_project/check.py:1443`: PIE-S2006 once project processing exceeds the recursion limit,
/// spanning the parsed module whose syntax nests deepest.
pub fn project_recursion_limit_diagnostic(
    ast: &Ast,
    parse_result: &ProjectParseCheckResult,
) -> Arc<Diagnostic> {
    let legacy_flat = parse_result.compilation_mode == ProjectCompilationMode::LegacyFlat;
    let scripts: Vec<Id<Script>> = parse_result
        .parsed_inputs
        .iter()
        .map(|parsed| {
            parsed
                .authored_script
                .filter(|_| legacy_flat)
                .unwrap_or(parsed.script)
        })
        .collect();
    recursion_limit_diagnostic(ast, &scripts)
}

/// py: `_project/check.py:1463`: complete a legacy-flat project check with the semantic checks,
/// analyzing the sources as one script in module order after the project model's diagnostics.
pub fn check_legacy_flat_semantics(
    ast: &mut Ast,
    semantic_result: &ProjectSemanticResult,
) -> (Vec<Arc<Diagnostic>>, bool) {
    let Some(model) = semantic_result
        .model
        .as_ref()
        .filter(|model| !model.inputs.is_empty())
    else {
        return (semantic_result.diagnostics.clone(), semantic_result.ok());
    };
    let scripts: Vec<Id<Script>> = model
        .inputs
        .iter()
        .map(|parsed| parsed.authored_script.unwrap_or(parsed.script))
        .collect();
    let namespace = _shared_namespace(ast, &scripts);
    let statements = module_statement_diagnostics(ast, namespace, true);
    let refused: Vec<Span> = legacy_flat_refused(ast, namespace)
        .into_iter()
        .map(|node| {
            let raw = match node {
                JoinClauseOrAnyExprOrCallExpr::JoinClause(id) => id.raw(),
                JoinClauseOrAnyExprOrCallExpr::AnyExpr(id) => id.raw(),
                JoinClauseOrAnyExprOrCallExpr::CallExpr(id) => id.raw(),
            };
            ast.node(raw)
                .span()
                .expect("a refused node has a span")
                .clone()
        })
        .collect();
    let without = without_any(ast, namespace);
    let mut analyzed: Vec<Arc<Diagnostic>> = analyze_project_namespace(ast, without)
        .diagnostics
        .iter()
        .filter(|item| !refused.iter().any(|span| _inside(&item.location, span)))
        .cloned()
        .collect();
    if analyzed.iter().any(|item| item.code == "PIE-S2006") {
        // The namespace has the first file's span: name the file that nests deepest.
        analyzed = vec![recursion_limit_diagnostic(ast, &scripts)];
    }
    let reported: HashSet<&Diagnostic> = semantic_result
        .diagnostics
        .iter()
        .map(|item| &**item)
        .collect();
    let mut diagnostics: Vec<Arc<Diagnostic>> = semantic_result
        .diagnostics
        .iter()
        .cloned()
        .chain(statements)
        .collect();
    diagnostics.extend(
        analyzed
            .into_iter()
            .filter(|item| !reported.contains(&**item)),
    );
    let ok = !_has_errors(&diagnostics);
    (diagnostics, ok)
}

/// py: `_project/check.py:1505`
pub fn _inside(location: &SourceLocation, span: &Span) -> bool {
    let end = |value: Option<i64>, start: i64| value.filter(|found| *found != 0).unwrap_or(start);
    location.path.as_ref() == span.path.as_deref()
        && (i64::from(span.line), i64::from(span.column)) <= (location.line, location.column)
        && (
            end(location.end_line, location.line),
            end(location.end_column, location.column),
        ) <= (i64::from(span.end_line), i64::from(span.end_column))
}

/// py: `_project/check.py:1517`
pub type _InputOutcome = (
    Arc<ProjectInput>,
    Option<Arc<ProjectParsedInput>>,
    Option<ProjectSource>,
    Vec<Arc<ProjectDiscoveryError>>,
    Vec<Arc<Diagnostic>>,
);

/// py: `_project/check.py:1527`: a selected input that parsed, read up to its syntax admission,
/// before its def calls are inlined.
// shortcut: Python's `recursion` flag (a RecursionError while reading) has no Rust source yet: the
// semantic passes do not count frames. Add it when a corpus cell nests past the limit.
#[derive(Debug)]
pub struct _ReadInput {
    pub entry: Arc<ProjectSelectedInputEntry>,
    pub trusted_source: ProjectSource,
    /// The parsed script (Python's `ast`).
    pub ast: Id<Script>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub script: Id<Script>,
    pub existence_generators: Vec<Arc<AnyUseInfo>>,
    pub existence_diagnostics: Vec<Arc<Diagnostic>>,
    /// Taken by the one `_finish_selected_input` that records into it.
    pub any_trace: Option<AnyValueTrace>,
    pub gate: Vec<Arc<Diagnostic>>,
}

/// `_ReadInput | _InputOutcome`.
#[derive(Debug)]
pub enum _Read {
    Input(_ReadInput),
    Outcome(_InputOutcome),
}

/// py: `_project/check.py:1543`: read, parse and admit one selected input that imports no def;
/// `frames` are the Python frames it may push, its own included.
pub fn _parse_selected_input(
    ast: &mut Ast,
    pinned_root: &ProjectPinnedRoot,
    selected_input: &Arc<ProjectSelectedInputEntry>,
    explicit_modules: bool,
    capture_diagnostics_out: Option<&mut Vec<Arc<Diagnostic>>>,
    parameter_positions_out: Option<&mut Vec<Arc<Diagnostic>>>,
    unadmitted_paths_out: Option<&mut BTreeSet<PyStr>>,
    frames: u32,
) -> _InputOutcome {
    match _read_selected_input(
        ast,
        pinned_root,
        selected_input,
        _InputSource::Disk,
        explicit_modules,
    ) {
        _Read::Outcome(outcome) => outcome,
        _Read::Input(mut read) => {
            let any_trace = read.any_trace.take();
            _finish_selected_input(
                ast,
                &read,
                any_trace,
                explicit_modules,
                &IndexMap::new(),
                &IndexMap::new(),
                false,
                &ImportedConstants::default(),
                None,
                &[],
                capture_diagnostics_out,
                parameter_positions_out,
                unadmitted_paths_out,
                frames.saturating_sub(1),
                &Cell::new(0),
            )
        }
    }
}

/// Where [`_read_selected_input`] reads a selected input's text (Python's `overlay` argument,
/// plus a native-only variant).
#[derive(Debug, Clone, Copy)]
pub enum _InputSource<'a> {
    /// The file, read under its selection's trust checks.
    Disk,
    /// Editor text read in place of the file.
    Overlay(&'a str),
    /// Native only (package compilation): a package module's bytes, read and verified once under
    /// its package pin and never read again.
    Verified(&'a Arc<ProjectTrustedSourceSnapshot>),
}

/// py: `_project/check.py:1568`: read one selected input from `source` and parse it into `ast`,
/// up to its syntax admission.
pub fn _read_selected_input(
    ast: &mut Ast,
    pinned_root: &ProjectPinnedRoot,
    selected_input: &Arc<ProjectSelectedInputEntry>,
    source: _InputSource,
    explicit_modules: bool,
) -> _Read {
    read_input(
        ast,
        pinned_root,
        selected_input,
        source,
        explicit_modules,
        None,
        &mut { MAX_CHAIN_EXPRESSIONS },
    )
}

/// `chain_expressions_left` is what the files read before leave of [`MAX_CHAIN_EXPRESSIONS`].
fn read_input(
    ast: &mut Ast,
    pinned_root: &ProjectPinnedRoot,
    selected_input: &Arc<ProjectSelectedInputEntry>,
    source: _InputSource,
    explicit_modules: bool,
    changes: Option<&mut EditorChanges>,
    chain_expressions_left: &mut usize,
) -> _Read {
    let path = &selected_input.identity.path;
    let failed = || {
        Arc::new(ProjectInput {
            path: path.clone(),
            status: _ERROR_STATUS.to_owned(),
        })
    };
    let trusted_source = match source {
        _InputSource::Verified(snapshot) => {
            ProjectSource::ProjectTrustedSourceSnapshot(Arc::clone(snapshot))
        }
        _InputSource::Disk => match _read_selected_source(pinned_root, selected_input) {
            Err(error) => return _Read::Outcome((failed(), None, None, vec![error], Vec::new())),
            Ok(ProjectTrustedSourceSnapshotOrDiagnostic::Diagnostic(diagnostic)) => {
                return _Read::Outcome((failed(), None, None, Vec::new(), vec![diagnostic]));
            }
            Ok(ProjectTrustedSourceSnapshotOrDiagnostic::ProjectTrustedSourceSnapshot(
                snapshot,
            )) => ProjectSource::ProjectTrustedSourceSnapshot(snapshot),
        },
        _InputSource::Overlay(text) => match _overlay_source(selected_input, text) {
            ProjectOverlaySourceOrDiagnostic::Diagnostic(diagnostic) => {
                return _Read::Outcome((failed(), None, None, Vec::new(), vec![diagnostic]));
            }
            ProjectOverlaySourceOrDiagnostic::ProjectOverlaySource(overlay) => {
                ProjectSource::ProjectOverlaySource(overlay)
            }
        },
    };
    let parse_result = parse_project_source(
        source_text(&trusted_source),
        Some(DiagStrOrPath::Str(path)),
        chain_expressions_left,
    );
    let diagnostics: Vec<Arc<Diagnostic>> = parse_result
        .diagnostics
        .iter()
        .map(|diagnostic| _with_project_relative_path(diagnostic, path))
        .collect();
    if _has_errors(&diagnostics) {
        return _Read::Outcome((
            failed(),
            None,
            Some(trusted_source),
            Vec::new(),
            diagnostics,
        ));
    }
    let Some(parsed) = parse_result.ast else {
        let error = Arc::new(ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ProjectResource,
            message: "Project parser produced no AST.".to_owned(),
            path: Some(path.clone()),
        });
        return _Read::Outcome((
            failed(),
            None,
            Some(trusted_source),
            vec![error],
            diagnostics,
        ));
    };
    if let Some(changes) = changes {
        let mut found = EditorFacts::changes(&parse_result.changes, Some(path));
        found
            .declarations
            .extend(EditorFacts::checks(&parse_result.nodes, parsed, Some(path)).declarations);
        if !found.declarations.is_empty() {
            changes.push((path.clone(), found));
        }
    }
    let parsed = parsed.rebased(ast.append(parse_result.nodes));
    admit_input(
        ast,
        selected_input,
        trusted_source,
        diagnostics,
        parsed,
        parsed,
        explicit_modules,
    )
}

pub(super) fn admit_input(
    ast: &mut Ast,
    selected_input: &Arc<ProjectSelectedInputEntry>,
    trusted_source: ProjectSource,
    diagnostics: Vec<Arc<Diagnostic>>,
    parsed: Id<Script>,
    script: Id<Script>,
    explicit_modules: bool,
) -> _Read {
    // A check block is read apart, as the queries that hold it ([`CheckInputs`]).
    let script = without_checks(ast, script);
    // A SELECT item's `any(... for o in group)` is the test of a group.
    let mut script = group_any_calls(ast, script);
    let (mut existence_generators, mut existence_diagnostics, mut any_trace) =
        (Vec::new(), Vec::new(), None);
    if explicit_modules {
        // An admitted asof JOIN reads its latest row through `not any(...)`.
        script = lower_latest_rows(ast, script);
        let mut trace = AnyValueTrace::new(ast, script, &[]);
        // A schema_version = 2 project selects the conditional count that an
        // `any(... for o in group)` hint names.
        (script, existence_generators, existence_diagnostics) = normalize_existence_generators(
            ast,
            script,
            Some(&mut |ast: &Ast, before, after| trace.record(ast, before, after)),
            true,
        );
        any_trace = Some(trace);
    }
    let gate =
        unadmitted_syntax_diagnostics(ast, script, explicit_modules, false, &SemanticHooksImpl);
    _Read::Input(_ReadInput {
        entry: Arc::clone(selected_input),
        trusted_source,
        ast: parsed,
        diagnostics,
        script,
        existence_generators,
        existence_diagnostics,
        any_trace,
        gate,
    })
}

/// py: `_project/check.py:1660`: inline the def calls of a read input, with the defs it imports in
/// `imported`, and run its capture and header checks. A `blocked` input keeps its def calls; when
/// it imports a def that `failed` in its own module, its own defs are still checked. `any_trace`
/// is the read's, taken out of it. `frames` are the Python frames it may push, its own included:
/// a capture check that exceeds them is Python's RecursionError, which refuses the whole input
/// with PIE-S2006 and leaves it unadmitted. `expanded` counts the nodes that the expansions
/// of every input add (`_MAX_EXPANDED_NODES`).
pub fn _finish_selected_input(
    ast: &mut Ast,
    read: &_ReadInput,
    mut any_trace: Option<AnyValueTrace>,
    explicit_modules: bool,
    imported: &IndexMap<String, Arc<DefTemplate>>,
    failed: &IndexMap<String, Id<FunctionDef>>,
    blocked: bool,
    constants: &ImportedConstants,
    templates_out: Option<&mut IndexMap<String, Arc<DefTemplate>>>,
    imported_relationships: &[(String, PyStr, String)],
    capture_diagnostics_out: Option<&mut Vec<Arc<Diagnostic>>>,
    parameter_positions_out: Option<&mut Vec<Arc<Diagnostic>>>,
    unadmitted_paths_out: Option<&mut BTreeSet<PyStr>>,
    frames: u32,
    expanded: &Cell<i64>,
) -> _InputOutcome {
    let path = &read.entry.identity.path;
    let mut script = read.script;
    let mut existence_generators = read.existence_generators.clone();
    let mut existence_values = Vec::new();
    let (existence_diagnostics, gate) = (&read.existence_diagnostics, &read.gate);
    let mut captures: Vec<Arc<Diagnostic>> = Vec::new();
    let mut parameter_positions: Vec<Arc<Diagnostic>> = Vec::new();
    let mut imported_spans: BTreeSet<Span> = BTreeSet::new();
    let mut inlined: Vec<Arc<Diagnostic>> = Vec::new();
    let mut admitted = any_trace.is_some() && gate.is_empty() && existence_diagnostics.is_empty();
    // Each constant read is its literal from here on, as if written there.
    let declaring = with_imported_constants(ast, script, constants);
    // While one has no value, only the constants' own errors and earlier ones are reported.
    let mut unread = constants.blocked || !ast.get(declaring).constants.is_empty();
    if admitted && unread {
        inlined = module_constant_diagnostics(ast, declaring, constants);
        unread = constants.blocked || !inlined.is_empty();
        admitted = !unread;
        if !unread {
            let trace = any_trace.as_mut().expect("an admitted input has a trace");
            let before_constants = script;
            script = substitute_constants(
                ast,
                declaring,
                Some(&mut |ast: &Ast, before, after| trace.record(ast, before, after)),
            );
            existence_generators =
                rebind_existence_generators(ast, before_constants, script, &existence_generators);
        }
    }
    if !failed.is_empty() && admitted {
        // A call of a failed def adds no error, and nor does a def that calls one; each other
        // error of this module's defs is reported.
        let scope = builtin_shadows(ast, &[], [], &[read.ast]);
        let open = scope.enter();
        let found = inline_functions(ast, &scope, script, None, imported, failed, None, expanded).1;
        drop(open);
        inlined = name_uncallable_calls(ast, &found, false, &[read.ast]);
    } else if admitted && !blocked {
        // An admitted generator's member field `o.f` reads the input row's field `f`.
        let before_generators = script;
        script = normalize_group_generators(ast, script);
        existence_generators =
            rebind_existence_generators(ast, before_generators, script, &existence_generators);
        // Every later reader, and the capture and header checks, see each def call inlined.
        let before_inlining = script;
        let scope = builtin_shadows(ast, &[], [], &[read.ast]);
        let open = scope.enter();
        let trace = any_trace.as_mut().expect("an admitted input has a trace");
        let found;
        (script, found) = inline_functions(
            ast,
            &scope,
            script,
            Some(&mut |ast: &Ast, before, after| trace.record(ast, before, after)),
            imported,
            &IndexMap::new(),
            templates_out,
            expanded,
        );
        imported_spans = imported_nodes(&scope).into_iter().collect();
        drop(open);
        existence_generators =
            rebind_existence_generators(ast, before_inlining, script, &existence_generators);
        inlined = name_uncallable_calls(ast, &found, false, &[read.ast]);
    }
    if let Some(trace) = &any_trace {
        existence_values = collect_any_values(ast, script, trace);
    }
    let mut recursion = false;
    if explicit_modules && inlined.is_empty() && !unread {
        match capture_diagnostics(ast, script, frames.saturating_sub(1)) {
            Ok(found) => captures = found,
            Err(DepthExceeded) => recursion = true,
        }
    }
    // A comparison chain's inner operand is read once per comparison and written once, so each
    // error in it is reported once, as in a file.
    let admission = if recursion {
        vec![recursion_limit_diagnostic(ast, &[read.ast])]
    } else if inlined.is_empty() {
        // Capture refusals are pre-admission diagnostics: one source order with the gate's, then
        // the header checks.
        let mut found: Vec<Arc<Diagnostic>> = existence_diagnostics
            .iter()
            .chain(gate)
            .chain(&captures)
            .cloned()
            .collect();
        found.sort_by(|left, right| source_order(left).cmp(&source_order(right)));
        if explicit_modules && !unread {
            found.extend(query_parameter_diagnostics(
                ast,
                script,
                Some(&mut parameter_positions),
            ));
        }
        drop_repeated_operand_diagnostics(ast, read.ast, &found)
    } else {
        drop_repeated_operand_diagnostics(ast, read.ast, &inlined)
    };
    if (recursion || !gate.is_empty() || !existence_diagnostics.is_empty())
        && let Some(out) = unadmitted_paths_out
    {
        out.insert(path.clone());
    }
    let rebased_admission: Vec<Arc<Diagnostic>> = admission
        .iter()
        .map(|item| _with_project_relative_path(item, path))
        .collect();
    let picked = |out: Option<&mut Vec<Arc<Diagnostic>>>, from: &[Arc<Diagnostic>]| {
        if let Some(out) = out {
            out.extend(
                admission
                    .iter()
                    .zip(&rebased_admission)
                    .filter(|(item, _)| from.iter().any(|found| Arc::ptr_eq(found, item)))
                    .map(|(_, rebased)| Arc::clone(rebased)),
            );
        }
    };
    picked(capture_diagnostics_out, &captures);
    picked(parameter_positions_out, &parameter_positions);
    let diagnostics: Vec<Arc<Diagnostic>> = read
        .diagnostics
        .iter()
        .cloned()
        .chain(rebased_admission)
        .collect();
    let scalar_callables = ast
        .get(read.ast)
        .definitions
        .iter()
        .filter_map(|item| match *item {
            Definition::FunctionDef(id) => Some(id),
            _ => None,
        })
        .collect();
    let parsed = ProjectParsedInput {
        script: _without_callable_items(ast, script),
        existence_generators,
        existence_values,
        scalar_callables,
        exported_defs: _exported(ast, read.ast, ModuleDeclarationKind::Def),
        exported_relationships: _exported(ast, read.ast, ModuleDeclarationKind::Relationship),
        constants: {
            let exported = _exported(ast, read.ast, ModuleDeclarationKind::Constant);
            let declared = ast.get(read.ast).constants.iter();
            declared
                .map(|item| (*item, exported.contains(&ast.get(*item).name)))
                .collect()
        },
        imported_relationships: imported_relationships.to_vec(),
        imported_nodes: imported_spans,
        .._parsed_input(path.clone(), script, false)
    };
    parsed
        .__post_init__(ast)
        .unwrap_or_else(|error| panic!("{error}"));
    (
        Arc::new(ProjectInput {
            path: path.clone(),
            status: _PARSED_STATUS.to_owned(),
        }),
        Some(Arc::new(parsed)),
        Some(read.trusted_source.clone()),
        Vec::new(),
        diagnostics,
    )
}

/// py: `_project/check.py:1813`: editor text read in place of a selected file, under the file's
/// limit.
pub fn _overlay_source(
    selected_input: &Arc<ProjectSelectedInputEntry>,
    text: &str,
) -> ProjectOverlaySourceOrDiagnostic {
    if text.len() > _PROJECT_SOURCE_UTF8_BYTES as usize {
        return ProjectOverlaySourceOrDiagnostic::Diagnostic(Arc::new(Diagnostic {
            code: "PIE-P1006".to_owned(),
            severity: Severity::Error,
            message: PyStr::from(format!(
                "Source exceeds the maximum supported size of {_PROJECT_SOURCE_UTF8_BYTES} UTF-8 \
                 bytes."
            )),
            location: Arc::new(SourceLocation {
                path: Some(selected_input.identity.path.clone()),
                line: 1,
                column: 1,
                end_line: None,
                end_column: None,
            }),
            suggestion: None,
        }));
    }
    ProjectOverlaySourceOrDiagnostic::ProjectOverlaySource(Arc::new(ProjectOverlaySource {
        selected_input: Arc::clone(selected_input),
        source_text: text.to_owned(),
    }))
}

/// The formatter's record of each parent directory opened while reading (Python keeps the
/// `os.fstat` result; the identity facts here are the ones its write compares).
pub type DirectoryIdentities = IndexMap<PathBuf, (Arc<ProjectPinnedRoot>, ProjectFilesystemState)>;

/// One read source: its selected entry with the trusted text or the PIE-P1006 diagnostic.
pub type ReadSource = (
    Arc<ProjectSelectedInputEntry>,
    ProjectTrustedSourceSnapshotOrDiagnostic,
);

/// py: `_project/check.py:1833`: read, without parsing, every selected source of a
/// schema_version 2 project in module order: its selected entry with the trusted text, or with
/// the PIE-P1006 diagnostic of a source over the size limit, and the project errors; one without
/// a path stops the reading. Native only (PC2 D6): a schema_version 4 root gives the root
/// package's own modules in K order, from the bytes the front half verified, or the front half's
/// errors and nothing; a dependency package's module is never given, so never written. `command`
/// names the caller in the refusal of any other schema version. The formatter may record in
/// `directory_identities` the identity of each parent opened while reading (on schema 4, after
/// the verified read), closed at once, so that its write refuses another one. `frames` is
/// `load_project_config`'s.
pub fn read_explicit_module_sources(
    root: &PackageStrOrPath,
    command: &str,
    mut directory_identities: Option<&mut DirectoryIdentities>,
    frames: u32,
) -> (Vec<Arc<ProjectDiscoveryError>>, Vec<ReadSource>) {
    let config_result = load_project_config(root, frames);
    if config_result.config.as_ref().is_some_and(|config| {
        config.compilation_mode == ProjectCompilationMode::PackageRoot && config.schema_version == 4
    }) {
        let (compilation, snapshots) = match load_package_compilation(&config_result, frames) {
            Ok(found) => found,
            Err(errors) => return (errors, Vec::new()),
        };
        let pinned_root = (config_result.pinned_root.as_ref())
            .expect("AssertionError: a mounted package tree has a pinned root");
        let (mut errors, mut sources) = (Vec::new(), Vec::new());
        for snapshot in snapshots {
            let entry = Arc::clone(&snapshot.selected_input);
            if !compilation.packages[compilation.module_package[&entry.identity]].root {
                continue;
            }
            if let Err(error) =
                _record_parent_identity(directory_identities.as_deref_mut(), pinned_root, &entry)
            {
                errors.push(error);
                continue;
            }
            let source = ProjectTrustedSourceSnapshotOrDiagnostic::ProjectTrustedSourceSnapshot;
            sources.push((entry, source(snapshot)));
        }
        return (errors, sources);
    }
    if let Some(config) = &config_result.config
        && config.compilation_mode != ProjectCompilationMode::ExplicitModules
    {
        let hint = if config.compilation_mode == ProjectCompilationMode::LegacyFlat {
            "Set schema_version = 2 and declare the names a file uses from another file with \
             import and export."
        } else {
            "Format each package module with pietto fmt FILE."
        };
        let error = ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ConfigSchema,
            message: format!(
                "{command} needs schema_version = 2 (explicit modules); this project uses \
                 schema_version {}. {hint}",
                config.schema_version
            ),
            path: Some(PyStr::from(_PROJECT_CONFIG_PATH)),
        };
        return (vec![Arc::new(error)], Vec::new());
    }
    let selection = select_project_sources(&config_result, &BTreeSet::new());
    let (Some(pinned_root), Some(index)) =
        (&selection.pinned_root, &selection.selected_input_index)
    else {
        let errors = if selection.errors.is_empty() {
            _selection_resource_error(&selection).errors.clone()
        } else {
            selection.errors.clone()
        };
        return (errors, Vec::new());
    };
    let (mut errors, mut sources) = (Vec::new(), Vec::new());
    for entry in &index.entries {
        if let Err(error) =
            _record_parent_identity(directory_identities.as_deref_mut(), pinned_root, entry)
        {
            errors.push(error);
            continue;
        }
        match _read_selected_source(pinned_root, entry) {
            Ok(source) => sources.push((Arc::clone(entry), source)),
            Err(error) => {
                let stop = error.path.is_none();
                errors.push(error);
                if stop {
                    break;
                }
            }
        }
    }
    (errors, sources)
}

/// With `identities` and directory-relative opens, record once the identity of `entry`'s parent,
/// opened under `pinned_root` and closed at once; or the project error that refuses the entry.
fn _record_parent_identity(
    identities: Option<&mut DirectoryIdentities>,
    pinned_root: &Arc<ProjectPinnedRoot>,
    entry: &ProjectSelectedInputEntry,
) -> Result<(), Arc<ProjectDiscoveryError>> {
    let Some(identities) = identities.filter(|_| _supports_directory_relative_open()) else {
        return Ok(());
    };
    let parent = entry
        .canonical_path
        .parent()
        .expect("a selected source has a parent directory")
        .to_path_buf();
    if !identities.contains_key(&parent) {
        let Ok(identity) = _open_pinned_directory(pinned_root, &parent).and_then(_fstat_state)
        else {
            return Err(Arc::new(ProjectDiscoveryError {
                kind: ProjectDiscoveryErrorKind::SourceRead,
                message: "Project source file is not readable.".to_owned(),
                path: Some(entry.identity.path.clone()),
            }));
        };
        identities.insert(parent, (Arc::clone(pinned_root), identity));
    }
    Ok(())
}

/// py: `_project/check.py:1911`: the trusted text of one selected source, the PIE-P1006
/// diagnostic of a source over the size limit, or the project error that refuses it.
pub fn _read_selected_source(
    pinned_root: &ProjectPinnedRoot,
    selected_input: &Arc<ProjectSelectedInputEntry>,
) -> Result<ProjectTrustedSourceSnapshotOrDiagnostic, Arc<ProjectDiscoveryError>> {
    let message =
        match _load_trusted_source(pinned_root, selected_input, _PROJECT_SOURCE_UTF8_BYTES) {
            Ok(source) => return Ok(source),
            Err(TrustedSourceLoadError::UnicodeDecode) => {
                "Project source file must be valid UTF-8."
            }
            Err(TrustedSourceLoadError::Trusted(error)) => {
                return Err(_trusted_source_failure(
                    &selected_input.project_input,
                    error.reason,
                ));
            }
            Err(TrustedSourceLoadError::PathTrust(error)) if error.is_os_error() => {
                "Project source file is not readable."
            }
            // Python lets these escape: a `relative_to` `ValueError` (the root's own check refuses
            // such a path first) and a byte-limit `ValueError` (the limit here is the standard one).
            Err(error) => panic!("uncaught exception reading a selected source: {error:?}"),
        };
    Err(Arc::new(ProjectDiscoveryError {
        kind: ProjectDiscoveryErrorKind::SourceRead,
        message: message.to_owned(),
        path: Some(selected_input.identity.path.clone()),
    }))
}

/// py: `_project/check.py:1935`
pub fn _trusted_source_failure(
    selected_input: &ProjectInput,
    reason: ProjectTrustedSourceFailure,
) -> Arc<ProjectDiscoveryError> {
    use ProjectDiscoveryErrorKind as K;
    use ProjectTrustedSourceFailure as F;
    let path = Some(selected_input.path.clone());
    let (kind, message, path) = match reason {
        F::RootChanged => (
            K::ProjectRoot,
            "Project root identity changed during project loading.",
            None,
        ),
        F::IdentityUnavailable => (
            K::ProjectResource,
            "Project filesystem identity is unavailable.",
            None,
        ),
        F::SymbolicLinkChanged => (
            K::SourceRead,
            "Project source symbolic link changed after selection.",
            path,
        ),
        F::SourceChanged => (
            K::SourceRead,
            "Project source file changed after selection.",
            path,
        ),
        F::OpenedIdentityMismatch => (
            K::SourceRead,
            "Project source opened identity does not match the selected file.",
            path,
        ),
        F::NotRegular => (
            K::SourceRead,
            "Project source path must resolve to a regular file.",
            path,
        ),
        F::ReadMutation => (
            K::SourceRead,
            "Project source file changed while being read.",
            path,
        ),
    };
    Arc::new(ProjectDiscoveryError {
        kind,
        message: message.to_owned(),
        path,
    })
}

/// py: `_project/check.py:1979`
pub fn _with_project_relative_path(
    diagnostic: &Diagnostic,
    relative_path: &PyStr,
) -> Arc<Diagnostic> {
    let mut location = (*diagnostic.location).clone();
    location.path = Some(relative_path.clone());
    Arc::new(Diagnostic {
        location: Arc::new(location),
        ..diagnostic.clone()
    })
}

/// py: `_project/check.py:1989`
pub fn _has_errors(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

/// py: `_project/check.py:1993`
pub fn _root_error(
    message: &str,
    compilation_mode: ProjectCompilationMode,
) -> Arc<ProjectParseCheckResult> {
    Arc::new(ProjectParseCheckResult {
        root: None,
        config_path: None,
        inputs: Vec::new(),
        errors: vec![Arc::new(ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ProjectRoot,
            message: message.to_owned(),
            path: None,
        })],
        diagnostics: Vec::new(),
        parsed_inputs: Vec::new(),
        compilation_mode,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_diagnostic_facts: None,
        package_compilation: None,
    })
}

/// py: `_project/check.py:2014`
pub fn _selection_resource_error(
    selection_result: &ProjectDiscoveryResult,
) -> Arc<ProjectParseCheckResult> {
    let error = ProjectDiscoveryError {
        kind: ProjectDiscoveryErrorKind::ProjectResource,
        message: "Project selected-input index is unavailable.".to_owned(),
        path: None,
    };
    selection_error(selection_result, vec![Arc::new(error)])
}

/// The selection alone with `errors`, and no source kept.
fn selection_error(
    selection: &ProjectDiscoveryResult,
    errors: Vec<Arc<ProjectDiscoveryError>>,
) -> Arc<ProjectParseCheckResult> {
    Arc::new(ProjectParseCheckResult {
        root: selection.root.clone(),
        config_path: selection.config_path.clone(),
        inputs: selection.inputs.clone(),
        errors,
        diagnostics: Vec::new(),
        parsed_inputs: Vec::new(),
        compilation_mode: selection.compilation_mode,
        modules: selection.modules.clone(),
        pinned_root: selection.pinned_root.clone(),
        selected_input_index: selection.selected_input_index.clone(),
        trusted_source_snapshots: Vec::new(),
        module_diagnostic_facts: None,
        package_compilation: None,
    })
}
