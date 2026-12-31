//! Mirror of `pietto.semantic.analyzer` (`src/pietto/semantic/analyzer.py`, 2238 lines; Pietto 191f0eed).
//!
//! The transformations before analysis build nodes, so the entry points take the arena mutably.
//! `with builtin_shadows(script)` is the [`ShadowScope`] `analyze` opens and passes down.
//! Python's `except RecursionError` is an explicit depth (blueprint 3.5): the
//! expression-level bound (`_MAX_EXPRESSION_LEVELS`), the alias expansion depth
//! ([`MAX_ALIAS_EXPANSION_DEPTH`](crate::semantic::type_aliases::MAX_ALIAS_EXPANSION_DEPTH))
//! and the relation schema frames
//! ([`MAX_RELATION_SCHEMA_FRAMES`](crate::semantic::relation_schemas::MAX_RELATION_SCHEMA_FRAMES))
//! refuse a script with PIE-S2006.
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

use pyvalue::PyStr;
use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, CallExpr, ConstraintDef, Definition, DeriveDef, EnumDef, Expr, FieldValue,
    FromClause, Id, LiteralValue, ModelDef, ModuleStatement, NodeId, NodeKind, Nullability, Script,
    ShapeItem, Span, TypeDef, TypeExpr, WindowExpr, WindowSpec,
};
use pietto_ast::syntax_admission::unadmitted_syntax_diagnostics;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::_builtin_shadows::{ShadowScope, builtin_shadows};
use crate::_flat_relational_admission::syntax_diagnostics;
use crate::ports::SemanticHooksImpl;
use crate::py::{self, SourceDefOrTableDefOrQueryDef as P, TableDefOrQueryDef as D};
use crate::semantic::aggregates::{
    MAX_AGGREGATE_NAME, MIN_AGGREGATE_NAME, is_semantic_aggregate_call,
    semantic_aggregate_call_name,
};
use crate::semantic::any_values::{
    Owner as AvO, Relation as AvR, check_any_values, resolve_any_inputs,
};
use crate::semantic::callables::{check_callable_bodies, check_callable_signatures};
use crate::semantic::catalog::{BUILTIN_TYPE_NAMES, REPLACEABLE_TYPE_NAMES};
use crate::semantic::constants::{
    constant_diagnostics, int_literal_diagnostics, minimum_magnitude, negation_diagnostics,
    number_literal_diagnostics, substitute_constants,
};
use crate::semantic::data_rules;
use crate::semantic::decimal_types::{DecimalType, Digits};
use crate::semantic::emission_warnings::emission_warnings;
use crate::semantic::existence_generators::{
    AnyUseInfo, AnyValueInfo, AnyValueTrace, any_binders, collect_any_values,
    normalize_existence_generators, rebind_existence_generators,
};
use crate::semantic::expressions::{
    NameExprs, NameTypes, TypeMap, type_callable_bodies, type_relation_expressions,
    type_shape_field_derives, type_shape_predicates, type_source_connector_arguments,
};
use crate::semantic::field_derive_cycles::check_field_derive_cycles;
use crate::semantic::generators::{definition_name, group_any_calls, normalize_group_generators};
use crate::semantic::habit_warnings::habit_warnings;
use crate::semantic::inline_functions::{
    DefTemplate, OccurrenceObserver, drop_repeated_call_diagnostics,
    drop_repeated_operand_diagnostics, inline_functions,
};
use crate::semantic::join_fanout::join_fanout_proofs;
use crate::semantic::joins::{
    JoinStructure, build_join_structures, check_join_semantics, join_input_row, join_post_pass,
    joined_input_rows,
};
use crate::semantic::let_bindings::{
    DerivedRelation as LbD, RelationDefinition as LbR, RelationInputSchemas,
    analyze_relation_let_bindings, drop_repeated_expansions, join_reserved_let_names,
    let_expansion_diagnostics,
};
use crate::semantic::measure_plans::{Plans, next_plan};
use crate::semantic::member_reads::{
    ModelReads, QueryReads, ScriptReads, file_path_tests, model_texts, read_script_members, settle,
    show_let_names,
};
use crate::semantic::model::{
    CheckMode, DecimalPrecisionScale, EffectiveNullability, LetScopeSemanticInfo, ResolvedType,
    RowField, RowSchema, SemanticModel, SemanticResult, TypeKind,
};
use crate::semantic::model_members::{hidden_models, read_models};
use crate::semantic::models::{self, FileModelRows, ModelFact, file_module};
use crate::semantic::modern_inputs::{
    bind_script_relationship_predicates, normalize_query_names, normalize_script_window_keys,
};
use crate::semantic::null_warnings::{_holds, null_warnings};
use crate::semantic::ordered_values::ordered_value_diagnostics;
use crate::semantic::premises::{PremiseRole, rely};
use crate::semantic::relation_cycles::{
    DerivedRelation as RcD, RelationDefinition as RcR, check_relation_cycles,
};
use crate::semantic::relation_limits::check_relation_limits;
use crate::semantic::relation_schemas::{
    DerivedRelation as RsD, JoinedInputBuilder, RelationDefinition as RsR, project_relation_schema,
    propagate_relation_schemas, reads_relation_input,
};
use crate::semantic::relations::resolve_relation_inputs;
use crate::semantic::relationship_composition::{Scope, compose};
use crate::semantic::relationship_predicates::{
    RelationshipCallFailure, check_relationship_templates, parameter_row, row_mismatch,
    unchecked_relationship,
};
use crate::semantic::satisfying::check_satisfying_clauses;
use crate::semantic::set_operations::{
    self, SetInputs, SetSources, resolve_set_inputs, set_diagnostics, set_row,
};
use crate::semantic::shapes::{check_field_derives, check_shape_structures};
use crate::semantic::source_connectors::{
    LEGACY_FLAT_CONNECTORS, SINGLE_FILE_CONNECTORS, check_source_connectors, check_table_names,
};
use crate::semantic::sources::check_sources;
use crate::semantic::total_order::once::FileOnce;
use crate::semantic::total_order::{FileFacts, FileRows, JoinedRows};
use crate::semantic::totalled_keys::file_totalled_keys;
use crate::semantic::type_aliases::{DepthExceeded, expand_type_aliases};
use crate::semantic::window_semantics::{
    AggregateWindowAnalysis, ResolvedNamedWindowNamespace, WindowExpressionAnalysis,
};
use crate::semantic::window_stages::{
    drop_refused_queries, script_stages, settle_stage_diagnostics, split_script,
};

/// py: `semantic/analyzer.py:1250`
pub use crate::semantic::relations::RelationDefinition;
/// py: `semantic/analyzer.py:1251`
pub type DerivedRelation = crate::py::TableDefOrQueryDef;

/// The same relation in another module's spelling of `TableDef | QueryDef` (or with
/// `SourceDef`): the skeleton gave each Python alias its own enum.
// shortcut: maps are re-keyed by copying (O(n) per call); drop once the aliases share one enum.
macro_rules! conv {
    ($value:expr, $from:ident => $to:ident) => {
        conv!($value, $from => $to; TableDef, QueryDef)
    };
    ($value:expr, $from:ident => $to:ident; $($variant:ident),+) => {
        match $value {
            $( $from::$variant(id) => $to::$variant(id), )+
        }
    };
}

/// `definition.<field>` of a `TableDef | QueryDef`.
macro_rules! rel {
    ($ast:expr, $definition:expr, $field:ident) => {
        match $definition {
            D::TableDef(id) => &$ast.get(id).$field,
            D::QueryDef(id) => &$ast.get(id).$field,
        }
    };
}

/// py: `semantic/analyzer.py:172`
pub const _DECIMAL_PRECISION_MAX: i64 = 65;

/// py: `semantic/analyzer.py:180`
pub const _MAX_EXPRESSION_LEVELS: i64 = 450;

/// py: `semantic/analyzer.py:182`
pub const _UNKNOWN_FUNCTION: &str = "Unknown function: ";

type Diags = Vec<Arc<Diagnostic>>;
type TypeResolutions = IndexMap<Id<TypeExpr>, Arc<ResolvedType>>;
type Precisions = IndexMap<Id<TypeExpr>, Arc<DecimalPrecisionScale>>;
type FromResolutions = IndexMap<Id<FromClause>, RelationDefinition>;
type SourceRows = IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>;
type RelationRows = IndexMap<D, Arc<RowSchema>>;

fn definition_of(definition: D) -> Definition {
    match definition {
        D::TableDef(id) => Definition::TableDef(id),
        D::QueryDef(id) => Definition::QueryDef(id),
    }
}

fn unknown_row() -> Arc<RowSchema> {
    Arc::new(RowSchema {
        is_unknown: true,
        ..RowSchema::default()
    })
}

/// The model of an analysis that stops early (`SemanticModel(mode=mode)`).
pub fn empty_model(mode: CheckMode) -> SemanticModel {
    SemanticModel {
        mode,
        type_symbols: IndexMap::new(),
        callable_symbols: IndexMap::new(),
        relation_symbols: IndexMap::new(),
        type_resolutions: IndexMap::new(),
        type_expansions: IndexMap::new(),
        type_nullability: IndexMap::new(),
        decimal_precision_scales: IndexMap::new(),
        source_row_schemas: IndexMap::new(),
        from_resolutions: IndexMap::new(),
        set_inputs: IndexMap::new(),
        relation_row_schemas: IndexMap::new(),
        expression_value_types: IndexMap::new(),
        window_expression_analyses: IndexMap::new(),
        aggregate_window_analyses: IndexMap::new(),
        named_window_namespaces: IndexMap::new(),
        result_predicates: IndexMap::new(),
        let_scopes: IndexMap::new(),
        relation_joins: IndexMap::new(),
        relationships: Vec::new(),
        relationship_templates: Vec::new(),
        relationship_calls: Vec::new(),
        existence_generators: Vec::new(),
        any_values: IndexMap::new(),
        reliances: IndexMap::new(),
        model_reads: Arc::default(),
    }
}

pub fn refused(mode: CheckMode, diagnostics: Diags, script: Id<Script>) -> Arc<SemanticResult> {
    Arc::new(SemanticResult {
        model: Arc::new(empty_model(mode)),
        diagnostics,
        script: Some(script),
        models: Vec::new(),
    })
}

/// `heapq.merge(first, second, key=_diagnostic_order)`: on a tie, `first` comes first.
fn merge(first: &[Arc<Diagnostic>], second: &[Arc<Diagnostic>]) -> Diags {
    let mut merged = Vec::with_capacity(first.len() + second.len());
    let (mut i, mut j) = (0, 0);
    while i < first.len() && j < second.len() {
        if _diagnostic_order(&second[j]) < _diagnostic_order(&first[i]) {
            merged.push(Arc::clone(&second[j]));
            j += 1;
        } else {
            merged.push(Arc::clone(&first[i]));
            i += 1;
        }
    }
    merged.extend_from_slice(&first[i..]);
    merged.extend_from_slice(&second[j..]);
    merged
}

/// `any_trace.record` as an occurrence observer.
fn recorder(trace: &mut AnyValueTrace) -> impl FnMut(&Ast, NodeId, NodeId) + '_ {
    move |ast, before, after| trace.record(ast, before, after)
}

/// py: `semantic/analyzer.py:185`
pub fn analyze(
    ast: &mut Ast,
    script: Id<Script>,
    mode_override: Option<CheckMode>,
) -> Arc<SemanticResult> {
    analyze_with(ast, script, mode_override, true)
}

/// [`analyze`] of a script that differs by a condition from one that passed it: its models, which
/// passed too, are read and not checked, and their relations may be left out.
pub fn analyze_changed(
    ast: &mut Ast,
    script: Id<Script>,
    mode_override: Option<CheckMode>,
) -> Arc<SemanticResult> {
    analyze_with(ast, script, mode_override, false)
}

fn analyze_with(
    ast: &mut Ast,
    script: Id<Script>,
    mode_override: Option<CheckMode>,
    check_models: bool,
) -> Arc<SemanticResult> {
    let script = file_path_tests(ast, script);
    let authored = script;
    let script = models::without_models(ast, script);
    let shadows = builtin_shadows(ast, &[], [], &[script]);
    let open = shadows.enter();
    let members = ast.get(authored).models.clone();
    let result = _analyze_script(
        ast,
        &shadows,
        script,
        &members,
        mode_override,
        true,
        &Cell::new(0),
    );
    if !check_models {
        return result;
    }
    let mut hidden = hidden_diagnostics(
        ast,
        &shadows,
        authored,
        script,
        mode_override,
        &result.diagnostics,
    );
    let mut own = result.diagnostics.clone();
    if !members.is_empty() {
        let own = [&mut own, &mut hidden.diagnostics];
        let mut reads = vec![Arc::clone(&hidden.reads)];
        if hidden.refused {
            // An error of a model can stop the analysis before what its queries read.
            reads.push(Arc::clone(&result.model.model_reads));
        }
        let found = settle(
            ast,
            &hidden.models,
            &reads,
            hidden.refused,
            "PIE-S2381",
            own,
        );
        hidden.diagnostics = merge(&hidden.diagnostics, &found);
    }
    let Hidden {
        diagnostics: hidden,
        models,
        ..
    } = hidden;
    drop(open);
    let statements = module_statement_diagnostics(ast, script, false);
    if statements.is_empty() && hidden.is_empty() && models.is_empty() {
        return result;
    }
    Arc::new(SemanticResult {
        diagnostics: merge(&merge(&own, &hidden), &statements),
        models,
        ..(*result).clone()
    })
}

/// What the queries that hold the check blocks and models of a file say.
#[derive(Default)]
struct Hidden {
    diagnostics: Diags,
    models: Vec<ModelFact>,
    /// Whether a model has an error.
    refused: bool,
    /// What the queries of the file and those of its checks read of the models.
    reads: Arc<ModelReads>,
}

/// The diagnostics of a file's check blocks (Q16a) and models (Q15), in source order, and the
/// facts of its models: their names, and what the analysis of the queries that hold them reports
/// inside them (`data_rules`, `model_members`). `authored` is the file as it is written, `script`
/// the same without its models, and `own` what the analysis of `script` without its checks reports.
fn hidden_diagnostics(
    ast: &mut Ast,
    shadows: &ShadowScope,
    authored: Id<Script>,
    script: Id<Script>,
    mode_override: Option<CheckMode>,
    own: &[Arc<Diagnostic>],
) -> Hidden {
    let mut taken = data_rules::relation_names(ast, script);
    let expanded = Cell::new(0);
    let models = (!ast.get(authored).models.is_empty())
        .then(|| read_models(ast, vec![file_module(ast, authored)]));
    let reached = |relation: &str, parts: &[String]| models.as_ref()?.reached(0, relation, parts);
    let checks = data_rules::hidden_queries(ast, script, &mut taken, &expanded, &reached);
    let with_checks = checks.as_ref().map_or(script, |checks| checks.script);
    let models = models.map(|models| hidden_models(ast, models, &[with_checks], &expanded));
    if checks.is_none() && models.is_none() {
        return Hidden::default();
    }
    // shortcut: a file that declares a check or a model is analysed twice, about doubling `check`'s
    // time; analyse the hidden queries in the file's one pass if that cost shows.
    let hidden = models
        .as_ref()
        .map_or(with_checks, |models| models.scripts[0]);
    let members = ast.get(authored).models.clone();
    let analysed = _analyze_script(
        ast,
        shadows,
        hidden,
        &members,
        mode_override,
        true,
        &expanded,
    );
    let (mut found, sites) = checks.map_or_else(Default::default, |checks| {
        (checks.diagnostics, checks.sites)
    });
    let (of_checks, of_models): (Diags, Diags) =
        (analysed.diagnostics.iter().cloned()).partition(|item| {
            models.is_none() || sites.iter().any(|site| data_rules::within(site, item))
        });
    found.extend(data_rules::check_diagnostics(&sites, &of_checks, own));
    let (mut facts, mut refused) = (Vec::new(), false);
    if let Some(models) = models {
        let mut rows = FileModelRows::new(ast, &analysed);
        // An error of a check that stops the analysis leaves the relations without rows.
        let stopped = analysed.model.relation_symbols.is_empty();
        let mut told = own.to_vec();
        told.extend(of_checks.into_iter().filter(|_| stopped));
        let (refusals, read) = models.read_facts(ast, &mut rows, &of_models, &told);
        refused = refusals.iter().any(|item| item.severity == Severity::Error);
        found.extend(refusals);
        facts = read;
    }
    found.sort_by_cached_key(_diagnostic_order);
    Hidden {
        diagnostics: found,
        models: facts,
        refused,
        reads: Arc::clone(&analysed.model.model_reads),
    }
}

/// py: `semantic/analyzer.py:203`
pub fn module_statement_diagnostics(ast: &Ast, script: Id<Script>, legacy_flat: bool) -> Diags {
    ast.get(script)
        .module_statements
        .iter()
        .map(|statement| {
            let statement_kind = match statement {
                ModuleStatement::ImportStatement(_) => "import",
                ModuleStatement::ExportStatement(_) => "export",
            };
            let message = if legacy_flat {
                format!(
                    "Module {statement_kind} is read only in a schema_version = 2 project: set \
                     schema_version = 2 in pietto.toml"
                )
            } else {
                format!(
                    "Module {statement_kind} is resolved only by check --project ROOT, in a \
                     schema_version = 2 project"
                )
            };
            let severity = if legacy_flat {
                Severity::Error
            } else {
                Severity::Warning
            };
            Arc::new(py::diagnostic(
                py::span(ast, statement.raw()),
                "PIE-S2708",
                severity,
                message,
                None,
            ))
        })
        .collect()
}

/// py: `semantic/analyzer.py:238`
pub fn analyze_project_namespace(ast: &mut Ast, script: Id<Script>) -> Arc<SemanticResult> {
    let shadows = builtin_shadows(ast, &[], [], &[script]);
    let _open = shadows.enter();
    _analyze_script(
        ast,
        &shadows,
        script,
        &[],
        Some(CheckMode::Loose),
        false,
        &Cell::new(0),
    )
}

/// py: `semantic/analyzer.py:269`; `models` are those whose members its queries read, and `expanded`
/// counts the nodes that expansions add (`_MAX_EXPANDED_NODES`).
pub fn _analyze_script(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
    models: &[Id<ModelDef>],
    mode_override: Option<CheckMode>,
    single_file: bool,
    expanded: &Cell<i64>,
) -> Arc<SemanticResult> {
    let mode = mode_override.unwrap_or(CheckMode::Checked);
    // What stops a single file early comes in source order too.
    let refused = |mode: CheckMode, mut diagnostics: Diags, script: Id<Script>| {
        if single_file {
            diagnostics.sort_by_cached_key(_diagnostic_order);
        }
        refused(mode, diagnostics, script)
    };
    // A check block is analysed apart, as the queries that hold it (`check_rule_diagnostics`).
    let script = data_rules::without_checks(ast, script);
    // A SELECT item's `any(... for o in group)` is the test of a group.
    let script = group_any_calls(ast, script);
    let parsed = script;
    let mut any_trace = AnyValueTrace::new(ast, script, &[]);
    let (script, existence_generators, existence_diagnostics) = normalize_existence_generators(
        ast,
        script,
        Some(&mut recorder(&mut any_trace)),
        single_file,
    );
    if !existence_diagnostics.is_empty() {
        let diagnostics = drop_repeated_operand_diagnostics(ast, parsed, &existence_diagnostics);
        return refused(mode, diagnostics, script);
    }
    collect_any_values(ast, script, &any_trace);
    let unadmitted =
        unadmitted_syntax_diagnostics(ast, script, false, single_file, &SemanticHooksImpl);
    if !unadmitted.is_empty() {
        let diagnostics = drop_repeated_operand_diagnostics(ast, parsed, &unadmitted);
        return refused(mode, diagnostics, script);
    }
    let constant_errors = constant_diagnostics(ast, script);
    if !constant_errors.is_empty() {
        let diagnostics = drop_repeated_operand_diagnostics(ast, parsed, &constant_errors);
        return refused(mode, diagnostics, script);
    }
    // Each constant read is its literal from here on, as if written there.
    let before_constants = script;
    let script = substitute_constants(ast, script, Some(&mut recorder(&mut any_trace)));
    let existence_generators =
        rebind_existence_generators(ast, before_constants, script, &existence_generators);
    collect_any_values(ast, script, &any_trace);
    let scalar_names: BTreeSet<String> = ast
        .get(script)
        .definitions
        .iter()
        .filter_map(|item| match item {
            Definition::FunctionDef(id) => Some(ast.get(*id).name.clone()),
            _ => None,
        })
        .collect();
    let before_generators = script;
    let script = normalize_group_generators(ast, script);
    let existence_generators =
        rebind_existence_generators(ast, before_generators, script, &existence_generators);
    let before_naming = script;
    let (script, naming_diagnostics) = normalize_query_names(
        ast,
        script,
        &existence_generators,
        Some(&mut recorder(&mut any_trace)),
    );
    let existence_generators =
        rebind_existence_generators(ast, before_naming, script, &existence_generators);
    collect_any_values(ast, script, &any_trace);
    if !naming_diagnostics.is_empty() {
        let diagnostics = drop_repeated_operand_diagnostics(ast, parsed, &naming_diagnostics);
        return refused(mode, diagnostics, script);
    }
    let before_inlining = script;
    // Only the minimum Int can overflow under another sign. Keep the
    // expanded bodies in that case, including defs with no call site.
    let check_signs = single_file && ast.ids().any(|node| minimum_magnitude(ast, node));
    let mut templates = IndexMap::new();
    let (script, inline_diagnostics) = inline_functions(
        ast,
        shadows,
        script,
        Some(&mut recorder(&mut any_trace)),
        &IndexMap::new(),
        &IndexMap::new(),
        Some(&mut templates),
        expanded,
    );
    if !inline_diagnostics.is_empty() {
        let dropped = drop_repeated_operand_diagnostics(ast, parsed, &inline_diagnostics);
        let diagnostics = name_uncallable_calls(ast, &dropped, !single_file, &[parsed]);
        return refused(mode, diagnostics, script);
    }
    // Measured with every def call inlined, as analysis reads the script:
    // an expansion can nest deeper than its call. The checks above walk
    // the parsed script without recursion, so their errors come first.
    if _expression_levels(ast, script) > _MAX_EXPRESSION_LEVELS {
        return refused(
            mode,
            vec![recursion_limit_diagnostic(ast, &[script])],
            script,
        );
    }
    let existence_generators =
        rebind_existence_generators(ast, before_inlining, script, &existence_generators);
    let texts = model_texts(ast, models, parsed, &mut |ast, texts| {
        let texts = group_any_calls(ast, texts);
        let texts = substitute_constants(ast, texts, None);
        let texts = normalize_group_generators(ast, texts);
        let none = IndexMap::new();
        let (inlined, found) = inline_functions(
            ast,
            shadows,
            texts,
            None,
            &none,
            &IndexMap::new(),
            None,
            expanded,
        );
        if found.is_empty() { inlined } else { texts }
    });
    let mut tests = any_trace.authored(ast, script.raw());
    tests.extend((existence_generators.iter()).map(|used| (used.clause.raw(), used.expression)));
    let read = read_script_members(
        ast,
        script,
        &texts,
        &existence_generators,
        &tests,
        &mut recorder(&mut any_trace),
        expanded,
    );
    let written = Written {
        parsed,
        before_inlining,
        read: &read,
        scalar_names: &scalar_names,
        templates: &templates,
        check_signs,
        single_file,
        mode,
    };
    // One SELECT for each query, and several where a measure needs them.
    let result = analyze_written(ast, shadows, &written, any_trace.clone(), &Plans::new());
    let mut plans = Plans::new();
    let mut planned = Arc::clone(&result);
    loop {
        let failed = planned.diagnostics.iter().any(data_rules::written_error);
        if failed || planned.model.model_reads.apart.is_empty() {
            break;
        }
        match next_plans(ast, &planned, &plans) {
            Ok(next) => plans = next,
            Err(refusals) => {
                let diagnostics = merge(&result.diagnostics, &refusals);
                return Arc::new(SemanticResult {
                    diagnostics,
                    ..(*result).clone()
                });
            }
        }
        planned = analyze_written(ast, shadows, &written, any_trace.clone(), &plans);
    }
    if plans.is_empty() {
        return result;
    }
    // The author wrote the one SELECT: what is said of the others is no more than an error.
    let mut errors = planned.diagnostics.clone();
    errors.retain(|item| item.severity == Severity::Error);
    Arc::new(SemanticResult {
        diagnostics: merge(&result.diagnostics, &errors),
        ..(*planned).clone()
    })
}

/// The plans that follow from `plans`, by which `result` was analysed: some aggregates of measures
/// read a row more than once. The refusals are those of each query that has no plan.
fn next_plans(ast: &Ast, result: &SemanticResult, plans: &Plans) -> Result<Plans, Diags> {
    let reads = &result.model.model_reads;
    let mut plans = plans.clone();
    let mut rows = FileRows::new(ast, FileFacts::from(&*result.model), &result.diagnostics);
    let mut refusals = Vec::new();
    for (place, query) in reads.queries.iter().enumerate() {
        let Some(apart) = reads.apart_of(place) else {
            continue;
        };
        let before = plans.get(&place);
        let rows = || query_select(ast, &result.model, &mut rows, query);
        match next_plan(ast, query, &apart, before, rows, |model| {
            Some(model.name.clone())
        }) {
            Ok(next) => {
                plans.insert(place, next);
            }
            Err(refusal) => refusals.push(refusal),
        }
    }
    if refusals.is_empty() {
        Ok(plans)
    } else {
        Err(refusals)
    }
}

/// The JOIN rows of `query`; its windows may have moved its JOINs into a private relation.
pub fn query_rows(
    ast: &Ast,
    model: &SemanticModel,
    rows: &mut FileRows<'_>,
    query: &QueryReads,
) -> Option<JoinedRows> {
    query_select(ast, model, rows, query).map(|(rows, _)| rows)
}

fn query_select(
    ast: &Ast,
    model: &SemanticModel,
    rows: &mut FileRows<'_>,
    query: &QueryReads,
) -> Option<(JoinedRows, Arc<crate::semantic::total_order::once::Body<P>>)> {
    (model.relation_symbols.iter())
        .filter(|(name, definition)| query.is_of(name, py::span(ast, definition.raw())))
        .filter_map(|(_, definition)| DerivedRelation::of(*definition))
        .filter_map(|definition| rows.select_rows(definition))
        .find(|((inputs, _), _)| query.has_inputs(inputs))
}

/// A script whose names are resolved, as [`_analyze_script`] leaves it for its analysis.
struct Written<'a> {
    parsed: Id<Script>,
    before_inlining: Id<Script>,
    read: &'a ScriptReads,
    scalar_names: &'a BTreeSet<String>,
    templates: &'a IndexMap<String, Arc<DefTemplate>>,
    /// Whether a sign can stand in front of the minimum Int.
    check_signs: bool,
    single_file: bool,
    mode: CheckMode,
}

/// The analysis of a script whose measures are read by `plans`.
fn analyze_written(
    ast: &mut Ast,
    shadows: &ShadowScope,
    written: &Written<'_>,
    mut any_trace: AnyValueTrace,
    plans: &Plans,
) -> Arc<SemanticResult> {
    let Written {
        parsed,
        before_inlining,
        read,
        scalar_names,
        templates,
        check_signs,
        single_file,
        mode,
    } = *written;
    let whole = read.script;
    let split = split_script(ast, whole, &read.uses, read.reads.clone(), plans);
    for (before, after) in &split.copies {
        any_trace.record(ast, *before, *after);
    }
    let (script, existence_generators) = (split.script, split.uses);
    let stages = script_stages(ast, whole, script);
    let before_keys = script;
    let script = normalize_script_window_keys(ast, script, Some(&mut recorder(&mut any_trace)));
    let existence_generators =
        rebind_existence_generators(ast, before_keys, script, &existence_generators);
    let any_uses = collect_any_values(ast, script, &any_trace);
    let Ok(result) = _analyze(
        ast,
        shadows,
        script,
        mode,
        single_file,
        scalar_names,
        &existence_generators,
        &any_uses,
        Some(&mut any_trace),
        None,
        &split.reads,
    ) else {
        // `except RecursionError`: the whole result is the one diagnostic.
        return refused(
            mode,
            vec![recursion_limit_diagnostic(ast, &[script])],
            script,
        );
    };
    let dropped = drop_repeated_call_diagnostics(ast, parsed, &result.diagnostics);
    let mut diagnostics = name_uncallable_calls(ast, &dropped, !single_file, &[parsed]);
    let analyzed = result.script.unwrap_or(script);
    // Only an otherwise valid file: a limit, window frame or window
    // count out of range keeps its own error alone. A warning is no
    // error, so an lpad width beyond it is PIE-S2385 and PIE-S2364.
    if single_file && !diagnostics.iter().any(data_rules::written_error) {
        // Check raw magnitudes first. Inlining must not make a positive
        // 2^63 argument legal by placing a minus in front of it.
        let (decimals, mut errors) =
            number_literal_diagnostics(ast, &result.model.expression_value_types);
        errors.extend(int_literal_diagnostics(ast, parsed, &decimals));
        if check_signs && errors.is_empty() {
            errors = negation_diagnostics(ast, before_inlining, analyzed, &result.model, templates);
        }
        diagnostics = merge(&diagnostics, &errors);
    }
    let mut warnings = habit_warnings(
        ast,
        parsed,
        analyzed,
        &result.model,
        &diagnostics,
        templates,
        single_file,
    );
    warnings.sort_by_cached_key(_diagnostic_order);
    let mut diagnostics = merge(&diagnostics, &warnings);
    settle_stage_diagnostics(ast, &stages, &mut diagnostics);
    show_let_names(&mut diagnostics);
    if !split.refused.is_empty() {
        drop_refused_queries(ast, &split.refused, &mut diagnostics);
        let refusals: Diags = split.refused.into_iter().map(|(_, why)| why).collect();
        let refusals = drop_repeated_operand_diagnostics(ast, parsed, &refusals);
        diagnostics = merge(&diagnostics, &refusals);
    }
    if !split.errors.is_empty() {
        let errors = drop_repeated_operand_diagnostics(ast, parsed, &split.errors);
        // What holds a misplaced flag was read without it.
        diagnostics.retain(|item| {
            !errors
                .iter()
                .any(|error| _holds(&item.location, &error.location))
        });
        diagnostics = merge(&diagnostics, &errors);
    }
    // Each was typed with the names of members in it. The queries of a check have one place, so all
    // lose what was found there before any gets its refusals.
    for (owner, _) in &read.refused {
        let query = py::span(ast, *owner).clone();
        diagnostics.retain(|item| !_within(ast, &item.location, query.clone()));
    }
    for (_, refusals) in &read.refused {
        diagnostics = merge(&diagnostics, refusals);
    }
    let mut errors: Diags = read
        .reads
        .totals
        .iter()
        .flat_map(|query| query.diagnostics(&diagnostics))
        .collect();
    if !errors.is_empty() {
        errors.sort_by_cached_key(_diagnostic_order);
        diagnostics = merge(&diagnostics, &errors);
    }
    Arc::new(SemanticResult {
        diagnostics,
        ..(*result).clone()
    })
}

/// py: `semantic/analyzer.py:417`
pub fn name_uncallable_calls(
    ast: &Ast,
    diagnostics: &[Arc<Diagnostic>],
    shared: bool,
    scripts: &[Id<Script>],
) -> Diags {
    let mut kinds: HashMap<(Option<PyStr>, String), &str> = HashMap::new();
    for &script in scripts {
        for &definition in &ast.get(script).definitions {
            let (name, kind) = match definition {
                Definition::ConstraintDef(id) => (&ast.get(id).name, "constraint"),
                Definition::DeriveDef(id) => (&ast.get(id).name, "derive"),
                _ => continue,
            };
            let path = if shared {
                None
            } else {
                py::span(ast, definition.raw()).path.as_deref().cloned()
            };
            kinds.entry((path, name.clone())).or_insert(kind);
        }
    }
    diagnostics
        .iter()
        .map(|diagnostic| {
            let named = (diagnostic.code == "PIE-S2103")
                .then(|| diagnostic.message.strip_prefix(_UNKNOWN_FUNCTION))
                .flatten()
                .and_then(|rest| {
                    // The called name, before any hint for it (a hint may name a path).
                    let head = rest.split_once(";").map_or(rest.clone(), |(head, _)| head);
                    let name = head.as_str()?;
                    let path = if shared {
                        None
                    } else {
                        diagnostic.location.path.clone()
                    };
                    kinds.get(&(path, name.to_owned())).map(|kind| {
                        PyStr::from(format!(
                            "{_UNKNOWN_FUNCTION}{name}; {name} is a {kind}, which cannot be \
                             called; write a `def` instead"
                        ))
                    })
                });
            match named {
                Some(message) => Arc::new(Diagnostic {
                    message,
                    // The declaration it names replaces another hint.
                    suggestion: crate::semantic::expressions::without_hint(diagnostic)
                        .map_or_else(|| diagnostic.suggestion.clone(), |_| None),
                    ..(**diagnostic).clone()
                }),
                None => Arc::clone(diagnostic),
            }
        })
        .collect()
}

/// py: `semantic/analyzer.py:457`
pub fn _expression_levels(ast: &Ast, script: Id<Script>) -> i64 {
    let mut deepest = 0;
    let mut pending = vec![(FieldValue::Node(script.raw()), 0)];
    while let Some((value, mut levels)) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => {
                pending.extend(items.into_iter().map(|item| (item, levels)))
            }
            // Every AST dataclass, a window frame and its bounds included.
            FieldValue::Node(raw) => {
                if ast.kind(raw).is_expression() {
                    levels += 1;
                    deepest = deepest.max(levels);
                }
                pending.extend(
                    ast.fields(raw)
                        .into_iter()
                        .map(|(_, field)| (field, levels)),
                );
            }
        }
    }
    deepest
}

/// py: `semantic/analyzer.py:477`
pub fn recursion_limit_diagnostic(ast: &Ast, scripts: &[Id<Script>]) -> Arc<Diagnostic> {
    let mut deepest: Option<(i64, Id<Script>)> = None;
    for &script in scripts {
        let depth = _nesting_depth(ast, script);
        if deepest.is_none_or(|(most, _)| depth > most) {
            deepest = Some((depth, script));
        }
    }
    let (_, script) = deepest.expect("max() of at least one script");
    Arc::new(py::diagnostic(
        &ast.get(script).span,
        "PIE-S2006",
        Severity::Error,
        "Semantic analysis recursion limit exceeded while processing source.",
        None,
    ))
}

/// py: `semantic/analyzer.py:496`
pub fn _nesting_depth(ast: &Ast, script: Id<Script>) -> i64 {
    let mut deepest = 0;
    // A project reads each conjunct of a relationship `on` one at a time and
    // only at its top, so the condition adds no depth.
    let mut pending = vec![(FieldValue::Node(script.raw()), 0)];
    while let Some((value, depth)) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => pending.extend(items.into_iter().map(|item| (item, depth))),
            // A window frame and its bounds are no `Node`.
            FieldValue::Node(raw) if ast.node(raw).span().is_some() => {
                deepest = deepest.max(depth);
                if ast.kind(raw) != NodeKind::RelationshipMatchClause {
                    pending.extend(
                        ast.fields(raw)
                            .into_iter()
                            .map(|(_, field)| (field, depth + 1)),
                    );
                }
            }
            FieldValue::Node(_) => {}
        }
    }
    deepest
}

/// py: `semantic/analyzer.py:514` — the analysis inside the public recursion boundary.
///
/// A table or query row argument binds unchecked first. If a typed output row
/// then misses a parameter field, the analysis runs again from `script`
/// with those rows (`relation_rows`, keyed by the parsed definition), and the call fails as it binds.
///
/// # Errors
/// [`DepthExceeded`] where Python raises RecursionError.
pub fn _analyze(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
    mode: CheckMode,
    single_file: bool,
    scalar_names: &BTreeSet<String>,
    existence_generators: &[Arc<AnyUseInfo>],
    any_uses: &[Arc<AnyValueInfo>],
    mut any_trace: Option<&mut AnyValueTrace>,
    relation_rows: Option<&IndexMap<NodeId, Arc<RowSchema>>>,
    reads: &ModelReads,
) -> Result<Arc<SemanticResult>, DepthExceeded> {
    let input = script;
    let mut apart = Vec::new();
    let mut type_symbols: IndexMap<String, Definition> = IndexMap::new();
    let mut callable_symbols: IndexMap<String, Definition> = IndexMap::new();
    let mut relation_symbols: IndexMap<String, Definition> = IndexMap::new();
    let mut type_resolutions: TypeResolutions = IndexMap::new();
    let mut type_nullability: IndexMap<Id<TypeExpr>, EffectiveNullability> = IndexMap::new();
    let mut decimal_precision_scales: Precisions = IndexMap::new();
    let mut diagnostics: Diags = Vec::new();

    for definition in ast.get(script).definitions.clone() {
        let namespace_name = _namespace_for(ast, definition);
        if let Definition::EnumDef(id) = definition {
            diagnostics.extend(_duplicate_enum_member_diagnostics(ast, id));
        }
        let namespace = match namespace_name {
            "type" => &mut type_symbols,
            "callable" => &mut callable_symbols,
            _ => &mut relation_symbols,
        };
        let name = definition_name(ast, definition);
        if namespace.contains_key(name) {
            diagnostics.push(_duplicate_diagnostic(ast, definition, namespace_name));
            continue;
        }
        namespace.insert(name.to_owned(), definition);
    }

    let mut declared = _iter_type_expressions(ast, script);
    declared.extend(_iter_cast_target_type_expressions(ast, script));
    for type_expr in declared {
        _record_type_expression(
            ast,
            type_expr,
            &type_symbols,
            &mut type_resolutions,
            &mut type_nullability,
            &mut decimal_precision_scales,
            &mut diagnostics,
        );
    }

    let (mut type_expansions, alias_diagnostics) =
        expand_type_aliases(ast, script, &type_symbols, &type_resolutions)?;
    diagnostics.extend(alias_diagnostics);
    let propagated = _propagate_decimal_precision_scale_aliases(
        ast,
        &type_resolutions,
        &decimal_precision_scales,
    );
    decimal_precision_scales.extend(propagated);
    diagnostics.extend(check_callable_signatures(ast, script, &type_expansions));
    diagnostics.extend(check_shape_structures(ast, script));
    diagnostics.extend(check_field_derive_cycles(ast, script));
    let (mut source_row_schemas, source_diagnostics) = check_sources(
        ast,
        script,
        mode,
        &type_symbols,
        &type_resolutions,
        &type_nullability,
    );
    diagnostics.extend(source_diagnostics);
    if !single_file {
        for schema in source_row_schemas.values_mut() {
            *schema = _enum_alias_fields_as_enums(ast, schema, &type_expansions);
        }
    }
    let mut shape_candidates: IndexMap<String, Vec<NodeId>> = IndexMap::new();
    for &definition in &ast.get(script).definitions {
        if matches!(
            definition,
            Definition::ShapeDef(_) | Definition::TypeDef(_) | Definition::EnumDef(_)
        ) {
            shape_candidates
                .entry(definition_name(ast, definition).to_owned())
                .or_default()
                .push(definition.raw());
        }
    }
    let compositions = if single_file && !ast.get(script).relationship_templates.is_empty() {
        compose(
            ast,
            &IndexMap::from([(
                script,
                Scope {
                    shapes: &shape_candidates,
                    imports: Vec::new(),
                },
            )]),
            &type_resolutions,
            &type_expansions,
            &type_nullability,
            None,
        )
    } else {
        HashMap::new()
    };
    let (relationship_templates, template_diagnostics) = check_relationship_templates(
        ast,
        &ast.get(script).relationship_templates,
        &compositions,
        &shape_candidates,
        &type_resolutions,
        &type_expansions,
        &type_nullability,
    );
    diagnostics.extend(template_diagnostics);
    let previous_definitions = ast.get(script).definitions.clone();
    let before_predicates = script;
    let (script, relationship_calls, call_diagnostics, failed_relationship_calls) = {
        let mut record = any_trace.as_deref_mut().map(recorder);
        bind_script_relationship_predicates(
            ast,
            shadows,
            script,
            &relationship_templates,
            &shape_candidates,
            scalar_names,
            record
                .as_mut()
                .map(|record| record as OccurrenceObserver<'_>),
            Some(&type_expansions),
            Some(&type_nullability),
            relation_rows,
        )
    };
    let any_uses_now = match any_trace.as_deref() {
        Some(trace) => collect_any_values(ast, script, trace),
        None => any_uses.to_vec(),
    };
    // Keep the failed occurrences for downstream binding, but report a failed
    // composition once at its declaration, even when it has many callers.
    let checked: HashSet<_> = relationship_templates
        .iter()
        .map(|t| t.declaration)
        .collect();
    let blocked: HashSet<_> = compositions
        .iter()
        .filter(|(_, result)| !result.as_ref().is_ok_and(|id| checked.contains(id)))
        .map(|(&template, _)| unchecked_relationship(&ast.get(template).name))
        .collect();
    diagnostics.extend(call_diagnostics.into_iter().filter(|diagnostic| {
        !diagnostic
            .message
            .as_str()
            .is_some_and(|message| blocked.contains(message))
    }));
    // Predicate instantiation copies located cast targets; bind those exact nodes.
    let mut known_targets: HashSet<Id<TypeExpr>> = type_resolutions.keys().copied().collect();
    for target in _iter_cast_target_type_expressions(ast, script) {
        if !known_targets.insert(target) {
            continue;
        }
        _record_type_expression(
            ast,
            target,
            &type_symbols,
            &mut type_resolutions,
            &mut type_nullability,
            &mut decimal_precision_scales,
            &mut diagnostics,
        );
        let direct = Arc::clone(&type_resolutions[&target]);
        let expansion = if direct.kind == TypeKind::TypeAlias {
            let alias: Id<TypeDef> = direct
                .definition
                .and_then(|raw| ast.cast(raw))
                .expect("assert isinstance(alias, TypeDef)");
            Arc::clone(&type_expansions[&ast.get(alias).base])
        } else {
            direct
        };
        type_expansions.insert(target, expansion);
    }
    let propagated = _propagate_decimal_precision_scale_aliases(
        ast,
        &type_resolutions,
        &decimal_precision_scales,
    );
    decimal_precision_scales.extend(propagated);
    let existence_generators_now =
        rebind_existence_generators(ast, before_predicates, script, existence_generators);
    let definitions = ast.get(script).definitions.clone();
    assert_eq!(
        previous_definitions.len(),
        definitions.len(),
        "zip(strict=True)"
    );
    let normalized: HashMap<NodeId, Definition> = previous_definitions
        .iter()
        .zip(&definitions)
        .map(|(before, after)| (before.raw(), *after))
        .collect();
    let relation_symbols: IndexMap<String, Definition> = relation_symbols
        .iter()
        .map(|(name, definition)| (name.clone(), normalized[&definition.raw()]))
        .collect();
    let (from_resolutions, relation_diagnostics) =
        resolve_relation_inputs(ast, script, &relation_symbols);
    diagnostics.extend(relation_diagnostics);
    let (set_inputs, set_input_diagnostics) = resolve_set_inputs(ast, script, &relation_symbols);
    diagnostics.extend(set_input_diagnostics);
    let (mut structures, join_resolutions) = if single_file {
        let (structures, join_resolutions, join_diagnostics) =
            build_join_structures(ast, script, &relation_symbols);
        diagnostics.extend(join_diagnostics);
        (structures, Some(join_resolutions))
    } else {
        (IndexMap::new(), None)
    };
    let scoped_uses: &[Arc<AnyValueInfo>] = if single_file { &any_uses_now } else { &[] };
    let (any_resolutions, any_resolution_diagnostics) = resolve_any_inputs(
        ast,
        scoped_uses,
        &relation_symbols,
        &existence_generators_now,
    );
    diagnostics.extend(any_resolution_diagnostics);
    let cycle_from: IndexMap<Id<FromClause>, RcR> = from_resolutions
        .iter()
        .map(|(clause, target)| {
            (
                *clause,
                conv!(*target, RelationDefinition => RcR; SourceDef, TableDef, QueryDef),
            )
        })
        .collect();
    let cycle_joins: Option<IndexMap<_, RcR>> = join_resolutions.as_ref().map(|resolutions| {
        resolutions
            .iter()
            .map(|(clause, target)| {
                (
                    *clause,
                    conv!(*target, RelationDefinition => RcR; SourceDef, TableDef, QueryDef),
                )
            })
            .collect()
    });
    let mut other_dependencies: Vec<(RcD, NodeId, Option<RcR>)> = scoped_uses
        .iter()
        .map(|item| {
            (
                conv!(item.owner, D => RcD),
                item.expression.raw(),
                any_resolutions
                    .get(&item.expression)
                    .map(|target| conv!(target.clone(), AvR => RcR; SourceDef, TableDef, QueryDef)),
            )
        })
        .collect();
    for definition in definitions.iter().filter_map(|item| D::of(*item)) {
        let set = set_of(ast, definition, &from_resolutions, &set_inputs);
        for operand in set.iter().flat_map(|(_, set)| &set.operands) {
            other_dependencies.push((
                conv!(definition, D => RcD),
                operand.name.raw(),
                (operand.relation.clone())
                    .map(|target| conv!(target, P => RcR; SourceDef, TableDef, QueryDef)),
            ));
        }
    }
    let (cyclic, cycle_diagnostics) = check_relation_cycles(
        ast,
        script,
        &cycle_from,
        cycle_joins.as_ref(),
        &other_dependencies,
    );
    diagnostics.extend(cycle_diagnostics);
    let cyclic_relations: BTreeSet<D> = cyclic
        .into_iter()
        .map(|item| conv!(item, RcD => D))
        .collect();
    structures.retain(|definition, _| !cyclic_relations.contains(definition));
    let (
        relation_row_schemas,
        schema_diagnostics,
        relation_value_types,
        relation_expression_diagnostics,
        let_scopes,
        window_expression_analyses,
        aggregate_window_analyses,
        named_window_namespaces,
        set_rows,
    ) = _analyze_relation_schema_expressions(
        ast,
        shadows,
        script,
        mode,
        &from_resolutions,
        &set_inputs,
        &source_row_schemas,
        &cyclic_relations,
        &type_expansions,
        single_file,
        &structures,
        &existence_generators_now,
        &any_uses_now,
        Some(&any_resolutions),
        &failed_relationship_calls,
    )?;
    if relation_rows.is_none()
        && relationship_calls.iter().any(|call| {
            call.arguments.iter().any(|argument| {
                let derived = match argument.relation {
                    P::TableDef(id) => D::TableDef(id),
                    P::QueryDef(id) => D::QueryDef(id),
                    P::SourceDef(_) => return false,
                };
                relation_row_schemas.get(&derived).is_some_and(|columns| {
                    let fields = parameter_row(
                        ast,
                        argument.shape,
                        &type_expansions,
                        &type_nullability,
                        None,
                    );
                    row_mismatch(ast, &fields, columns, &type_expansions).is_some()
                })
            })
        })
    {
        let rows: IndexMap<NodeId, Arc<RowSchema>> = previous_definitions
            .iter()
            .zip(&definitions)
            .filter_map(|(before, after)| {
                D::of(*after)
                    .and_then(|after| relation_row_schemas.get(&after))
                    .map(|schema| (before.raw(), Arc::clone(schema)))
            })
            .collect();
        return _analyze(
            ast,
            shadows,
            input,
            mode,
            single_file,
            scalar_names,
            existence_generators,
            any_uses,
            any_trace,
            Some(&rows),
            reads,
        );
    }
    source_row_schemas.extend(set_rows);
    diagnostics.extend(schema_diagnostics);
    let (mut expression_value_types, mut expression_diagnostics) = type_shape_predicates(
        ast,
        shadows,
        script,
        &type_resolutions,
        &type_expansions,
        &type_nullability,
    );
    let (connector_value_types, connector_expression_diagnostics) =
        type_source_connector_arguments(ast, shadows, script);
    expression_value_types
        .items
        .extend(connector_value_types.items);
    expression_diagnostics.extend(connector_expression_diagnostics.iter().cloned());
    let (field_derive_value_types, field_derive_diagnostics) =
        type_shape_field_derives(ast, shadows, script, &type_expansions, &type_nullability);
    expression_value_types
        .items
        .extend(field_derive_value_types.items);
    expression_diagnostics.extend(field_derive_diagnostics);
    let (callable_value_types, callable_expression_diagnostics) =
        type_callable_bodies(ast, shadows, script, &type_expansions, &type_nullability);
    expression_value_types
        .items
        .extend(callable_value_types.items);
    expression_diagnostics.extend(callable_expression_diagnostics);
    expression_value_types.items.extend(relation_value_types);
    expression_diagnostics.extend(relation_expression_diagnostics);
    let failure_diagnostics = failure_diagnostic_ids(&failed_relationship_calls);
    diagnostics.extend(
        expression_diagnostics
            .into_iter()
            .filter(|item| !failure_diagnostics.contains(&Arc::as_ptr(item))),
    );
    let any_from: IndexMap<Id<FromClause>, AvR> = from_resolutions
        .iter()
        .map(|(clause, target)| {
            (
                *clause,
                conv!(*target, RelationDefinition => AvR; SourceDef, TableDef, QueryDef),
            )
        })
        .collect();
    let any_structures: IndexMap<AvO, Arc<JoinStructure>> = structures
        .iter()
        .map(|(definition, structure)| (conv!(*definition, D => AvO), Arc::clone(structure)))
        .collect();
    let any_rows: IndexMap<AvO, Arc<RowSchema>> = relation_row_schemas
        .iter()
        .map(|(definition, schema)| (conv!(*definition, D => AvO), Arc::clone(schema)))
        .collect();
    let any_lets: IndexMap<AvO, Arc<LetScopeSemanticInfo>> = let_scopes
        .iter()
        .map(|(definition, scope)| (conv!(*definition, D => AvO), Arc::clone(scope)))
        .collect();
    let any_cyclic: BTreeSet<AvO> = cyclic_relations
        .iter()
        .map(|definition| conv!(*definition, D => AvO))
        .collect();
    let binders = any_binders(ast, &existence_generators_now);
    let errors: Vec<Arc<SourceLocation>> = diagnostics
        .iter()
        .filter(|item| item.severity == Severity::Error)
        .map(|item| Arc::clone(&item.location))
        .collect();
    let (any_values, any_diagnostics) = check_any_values(
        ast,
        shadows,
        scoped_uses,
        &any_resolutions,
        &any_from,
        &any_structures,
        &source_row_schemas,
        &any_rows,
        &any_lets,
        &mut expression_value_types.items,
        &type_expansions,
        Some(&any_cyclic),
        &failed_relationship_calls,
        Some(&binders),
        &errors,
    );
    diagnostics.extend(
        any_diagnostics
            .into_iter()
            .filter(|item| !failure_diagnostics.contains(&Arc::as_ptr(item))),
    );
    if single_file {
        drop_repeated_expansions(ast, &definitions, &mut diagnostics);
    }
    diagnostics.extend(check_relation_limits(ast, script));
    let connectors = if single_file {
        SINGLE_FILE_CONNECTORS
    } else {
        LEGACY_FLAT_CONNECTORS
    };
    let connector_diagnostics =
        check_source_connectors(ast, script, &expression_value_types, connectors);
    diagnostics.extend(connector_diagnostics.iter().cloned());
    if single_file {
        let mut reported = connector_expression_diagnostics;
        reported.extend(connector_diagnostics);
        diagnostics.extend(check_table_names(ast, script, &reported));
    }
    let joined_inputs = single_file.then(|| {
        joined_input_rows(
            ast,
            &definitions,
            &structures,
            &source_row_schemas,
            &relation_row_schemas,
        )
    });
    let relation_let_expressions = _relation_let_expressions_for_satisfying(ast, &let_scopes);
    let relation_let_value_types: IndexMap<D, NameTypes> = let_scopes
        .iter()
        .map(|(definition, scope)| (*definition, scope.value_types.clone()))
        .collect();
    let (result_predicates, satisfying_diagnostics) = check_satisfying_clauses(
        ast,
        script,
        &from_resolutions,
        &source_row_schemas,
        &relation_row_schemas,
        Some(&relation_let_expressions),
        Some(&relation_let_value_types),
        Some(&type_expansions),
        true,
        Some(&expression_value_types.items),
        joined_inputs.as_ref(),
    );
    diagnostics.extend(satisfying_diagnostics);
    diagnostics.extend(check_callable_bodies(
        ast,
        script,
        &type_expansions,
        &expression_value_types,
    ));
    diagnostics.extend(check_field_derives(
        ast,
        script,
        &type_expansions,
        &expression_value_types,
    ));
    let mut checks = None;
    let mut reliances = IndexMap::new();
    let inputs: IndexMap<Id<FromClause>, P> = (from_resolutions.iter())
        .map(|(clause, target)| {
            let target = *target;
            (
                *clause,
                conv!(target, RelationDefinition => P; SourceDef, TableDef, QueryDef),
            )
        })
        .collect();
    if single_file {
        let mut found = check_join_semantics(
            ast,
            shadows,
            script,
            &structures,
            &relation_symbols,
            &source_row_schemas,
            &relation_row_schemas,
            &mut expression_value_types,
            &type_expansions,
            &failed_relationship_calls,
            Some(&binders),
            Some(&type_symbols),
        );
        diagnostics.extend(found.diagnostics.iter().cloned());
        reliances = std::mem::take(&mut found.reliances);
        let no_lets = IndexMap::new();
        let facts = FileFacts {
            type_symbols: &type_symbols,
            type_expansions: &type_expansions,
            source_row_schemas: &source_row_schemas,
            relation_row_schemas: &relation_row_schemas,
            from_resolutions: &inputs,
            relation_joins: &found.facts,
            set_inputs: &set_inputs,
        };
        let mut once = FileOnce::new(ast, FileRows::new(ast, facts, &diagnostics), reads);
        for definition in definitions.iter().filter_map(|item| D::of(*item)) {
            let (keys, refusals, more) = match found.facts.get(&definition) {
                Some(info) => join_fanout_proofs(
                    ast,
                    &definition,
                    info,
                    &type_symbols,
                    &source_row_schemas,
                    &relation_row_schemas,
                    relation_let_expressions
                        .get(&definition)
                        .unwrap_or(&no_lets),
                    &type_expansions,
                    &relationship_calls,
                    |own, of_value| once.proofs(definition, own, of_value),
                ),
                None => once.proofs(definition, Vec::new(), &|_, _, _| None),
            };
            apart.extend(more);
            let name = match definition {
                D::TableDef(id) => &ast.get(id).name,
                D::QueryDef(id) => &ast.get(id).name,
            };
            let paths = once.path_keys(definition, name).into_iter();
            let paths = paths.map(|key| (key, PremiseRole::Measure));
            for (key, role) in keys.into_iter().chain(paths) {
                let relied = reliances.entry(definition).or_default();
                rely(relied, key, role);
            }
            diagnostics.extend(refusals);
        }
        let ordered = ordered_value_diagnostics(
            ast,
            script,
            &from_resolutions,
            &type_symbols,
            &source_row_schemas,
            &relation_row_schemas,
            &expression_value_types,
            &relation_let_expressions,
            &diagnostics,
            &mut reliances,
            (reads, &mut apart),
        );
        diagnostics.extend(ordered);
        let nulls = null_warnings(
            ast,
            script,
            &found.facts,
            &expression_value_types,
            &source_row_schemas,
            &relation_row_schemas,
            &diagnostics,
        );
        diagnostics.extend(nulls);
        let any_joins = existence_generators_now.iter().map(|used| used.clause);
        let totals = file_totalled_keys(
            ast,
            script,
            facts,
            &expression_value_types,
            &any_values,
            &any_joins.collect(),
            &diagnostics,
        );
        diagnostics.extend(totals);
        let emission = emission_warnings(
            ast,
            script,
            &window_expression_analyses,
            &aggregate_window_analyses,
            &found.facts,
            &let_scopes,
            &type_expansions,
            &expression_value_types,
            &from_resolutions,
            &set_inputs,
            &relationship_calls,
            &diagnostics,
        );
        diagnostics.extend(emission);
        checks = Some(found);
    } else {
        // A LEGACY_FLAT project refuses every JOIN.
        diagnostics.extend(null_warnings(
            ast,
            script,
            &IndexMap::new(),
            &expression_value_types,
            &source_row_schemas,
            &relation_row_schemas,
            &diagnostics,
        ));
    }

    let mut model = SemanticModel {
        mode,
        type_symbols,
        callable_symbols,
        relation_symbols,
        type_resolutions,
        type_expansions,
        type_nullability,
        decimal_precision_scales,
        source_row_schemas,
        from_resolutions: inputs,
        set_inputs,
        relation_row_schemas,
        expression_value_types: expression_value_types.items,
        window_expression_analyses,
        aggregate_window_analyses,
        named_window_namespaces,
        result_predicates,
        let_scopes,
        relation_joins: IndexMap::new(),
        relationships: Vec::new(),
        relationship_templates,
        relationship_calls,
        existence_generators: existence_generators_now,
        any_values,
        reliances,
        model_reads: Arc::new(ModelReads {
            apart,
            ..reads.clone()
        }),
    };
    for &definition in &definitions {
        let distinct = D::of(definition).filter(|_| single_file).and_then(|owner| {
            crate::_flat_relational_admission::single_file_distinct(ast, owner, &model)
        });
        diagnostics.extend(syntax_diagnostics(
            ast,
            definition,
            distinct.is_some(),
            true,
        ));
        diagnostics.extend(distinct.and_then(Result::err));
    }
    let mut diagnostics = match checks {
        Some(checks) => {
            let result = join_post_pass(&diagnostics, &checks);
            model.relation_joins = checks.facts;
            result
        }
        None => _without_relations_only_projects_type(ast, script, &diagnostics),
    };
    let clean = !(diagnostics.iter()).any(|item| item.severity == Severity::Error);
    for (source, set) in &model.set_inputs {
        let rows = operand_rows(
            set,
            &model.source_row_schemas,
            &model.relation_row_schemas,
            &cyclic_relations,
        );
        let expansions = &model.type_expansions;
        diagnostics.extend(set_diagnostics(ast, set, &rows, expansions, *source, clean));
    }
    let ties = FileRows::new(ast, FileFacts::from(&model), &diagnostics).proofs(&definitions);
    for (definition, proof) in ties {
        match proof.keys {
            Ok(keys) => {
                for key in keys {
                    let relied = model.reliances.entry(definition).or_default();
                    rely(relied, key, PremiseRole::TotalOrder);
                }
            }
            Err(refusal) => diagnostics.push(refusal),
        }
    }
    diagnostics.sort_by_cached_key(_diagnostic_order);
    Ok(Arc::new(SemanticResult {
        model: Arc::new(model),
        diagnostics,
        script: Some(script),
        models: Vec::new(),
    }))
}

/// `{id(d) for failure in failed_relationship_calls for d in failure.diagnostics}`.
fn failure_diagnostic_ids(failures: &[Arc<RelationshipCallFailure>]) -> HashSet<*const Diagnostic> {
    failures
        .iter()
        .flat_map(|failure| failure.diagnostics.iter().map(Arc::as_ptr))
        .collect()
}

/// What [`check_module_declarations`] finds.
#[derive(Debug, Clone)]
pub struct CheckedDeclarations {
    pub diagnostics: Diags,
    pub value_types: TypeMap,
    pub type_expansions: TypeResolutions,
}

/// py: `semantic/analyzer.py:990`
///
/// Each module is its script, its type namespace and the type names whose resolution failed
/// with an error reported elsewhere. `shadows` is the caller's `builtin_shadows` scope. The types
/// are those of every expression in the declarations, and `type_expansions` those they name.
pub fn check_module_declarations(
    ast: &mut Ast,
    shadows: &ShadowScope,
    modules: &[(Id<Script>, IndexMap<String, Definition>, BTreeSet<String>)],
) -> CheckedDeclarations {
    let mut type_resolutions: TypeResolutions = IndexMap::new();
    for (script, type_symbols, _) in modules {
        for type_expr in _iter_type_expressions(ast, *script) {
            type_resolutions.insert(type_expr, _resolve_type(ast, type_expr, type_symbols));
        }
    }
    let type_expansions: TypeResolutions = type_resolutions
        .iter()
        .map(|(type_expr, direct)| (*type_expr, _expanded_type(ast, direct, &type_resolutions)))
        .collect();
    let type_nullability: IndexMap<Id<TypeExpr>, EffectiveNullability> = type_resolutions
        .keys()
        .map(|type_expr| (*type_expr, _effective_nullability(ast, *type_expr)))
        .collect();
    let mut reported = Vec::new();
    let mut types = TypeMap::new();
    for (script, _, blocked) in modules {
        let script = *script;
        let mut diagnostics: Diags = Vec::new();
        let mut callable_symbols: HashSet<String> = HashSet::new();
        let mut signature_types: HashSet<Id<TypeExpr>> = HashSet::new();
        for &definition in &ast.get(script).definitions {
            let (name, parameters, return_type) = match definition {
                Definition::ConstraintDef(id) => {
                    let item = ast.get(id);
                    (&item.name, &item.parameters, item.return_type)
                }
                Definition::DeriveDef(id) => {
                    let item = ast.get(id);
                    (&item.name, &item.parameters, item.return_type)
                }
                _ => continue,
            };
            signature_types.extend(parameters.iter().map(|item| ast.get(*item).r#type));
            signature_types.insert(return_type);
            if !callable_symbols.insert(name.clone()) {
                diagnostics.push(_duplicate_diagnostic(ast, definition, "callable"));
            }
        }
        for type_expr in _iter_type_expressions(ast, script) {
            if signature_types.contains(&type_expr)
                && type_resolutions[&type_expr].kind == TypeKind::Unknown
                && !blocked.contains(&ast.get(type_expr).name)
            {
                diagnostics.push(_unknown_type_diagnostic(ast, type_expr));
            }
            if let (_, Some(decimal_diagnostic)) = _decimal_precision_scale_fact(ast, type_expr) {
                diagnostics.push(decimal_diagnostic);
            }
        }
        diagnostics.extend(check_callable_signatures(ast, script, &type_expansions));
        diagnostics.extend(check_field_derive_cycles(ast, script));
        let (mut value_types, predicate_diagnostics) = type_shape_predicates(
            ast,
            shadows,
            script,
            &type_resolutions,
            &type_expansions,
            &type_nullability,
        );
        diagnostics.extend(predicate_diagnostics);
        let (typed, typing_diagnostics) =
            type_shape_field_derives(ast, shadows, script, &type_expansions, &type_nullability);
        value_types.items.extend(typed.items);
        diagnostics.extend(typing_diagnostics);
        let (typed, typing_diagnostics) =
            type_callable_bodies(ast, shadows, script, &type_expansions, &type_nullability);
        value_types.items.extend(typed.items);
        diagnostics.extend(typing_diagnostics);
        diagnostics.extend(check_callable_bodies(
            ast,
            script,
            &type_expansions,
            &value_types,
        ));
        diagnostics.extend(check_field_derives(
            ast,
            script,
            &type_expansions,
            &value_types,
        ));
        diagnostics.sort_by_cached_key(_diagnostic_order);
        reported.extend(diagnostics);
        types.extend(value_types.items);
    }
    CheckedDeclarations {
        diagnostics: reported,
        value_types: types,
        type_expansions,
    }
}

/// py: `semantic/analyzer.py:1083`
pub fn _expanded_type(
    ast: &Ast,
    direct: &Arc<ResolvedType>,
    type_resolutions: &TypeResolutions,
) -> Arc<ResolvedType> {
    let mut direct = Arc::clone(direct);
    let mut aliases: HashSet<Id<TypeDef>> = HashSet::new();
    while direct.kind == TypeKind::TypeAlias {
        let alias: Id<TypeDef> = direct
            .definition
            .and_then(|raw| ast.cast(raw))
            .expect("assert isinstance(alias, TypeDef)");
        if !aliases.insert(alias) {
            return Arc::new(ResolvedType {
                name: "<unknown>".to_owned(),
                kind: TypeKind::Unknown,
                definition: None,
            });
        }
        direct = Arc::clone(&type_resolutions[&ast.get(alias).base]);
    }
    let declared = direct.definition.and_then(|raw| match ast.kind(raw) {
        NodeKind::EnumDef => Some(definition_name(ast, Definition::EnumDef(ast.cast(raw)?))),
        NodeKind::ShapeDef => Some(definition_name(ast, Definition::ShapeDef(ast.cast(raw)?))),
        _ => None,
    });
    match declared {
        Some(name) => Arc::new(ResolvedType {
            name: name.to_owned(),
            ..(*direct).clone()
        }),
        None => direct,
    }
}

/// py: `semantic/analyzer.py:1103` — drop the diagnostics of the relations a project types and
/// this cannot (see the Python docstring).
pub fn _without_relations_only_projects_type(
    ast: &Ast,
    script: Id<Script>,
    diagnostics: &[Arc<Diagnostic>],
) -> Diags {
    let relations: Vec<D> = ast
        .get(script)
        .definitions
        .iter()
        .filter_map(|definition| D::of(*definition))
        .collect();
    let mut readers: HashMap<&str, Vec<D>> = HashMap::new();
    for &relation in &relations {
        let mut names: IndexSet<&str> = IndexSet::new();
        names.insert(&ast.get(*rel!(ast, relation, from_clause)).source_name);
        for clause in rel!(ast, relation, join_clauses) {
            names.insert(&ast.get(*clause).target_relation_name);
        }
        for name in names {
            readers.entry(name).or_default().push(relation);
        }
    }
    let mut pending: Vec<D> = relations
        .iter()
        .copied()
        .filter(|relation| _reads_join_binding(ast, relation) || _groups_by_let(ast, relation))
        .collect();
    let mut dropped: IndexMap<NodeId, &Span> = IndexMap::new();
    while let Some(relation) = pending.pop() {
        if !dropped.contains_key(&relation.raw()) {
            dropped.insert(relation.raw(), py::span(ast, relation.raw()));
            let name = rel!(ast, relation, name);
            pending.extend(readers.get(name.as_str()).into_iter().flatten());
        }
    }
    // The dropped spans by path and line, so each diagnostic is one lookup.
    let mut lines: HashMap<(Option<&pyvalue::PyStr>, i64), Vec<&Span>> = HashMap::new();
    for span in dropped.values() {
        for line in span.line..=span.end_line {
            lines
                .entry((span.path.as_deref(), i64::from(line)))
                .or_default()
                .push(span);
        }
    }
    let extrema: HashSet<(Option<pyvalue::PyStr>, i64, i64)> = relations
        .iter()
        .flat_map(|relation| _let_extrema(ast, relation))
        .map(|span| {
            let path = span.path.as_deref().cloned();
            (path, i64::from(span.line), i64::from(span.column))
        })
        .collect();
    diagnostics
        .iter()
        .filter(|diagnostic| {
            let location = &diagnostic.location;
            let inside = lines
                .get(&(location.path.as_ref(), location.line))
                .is_some_and(|spans| {
                    spans
                        .iter()
                        .any(|span| _within(ast, location, (*span).clone()))
                });
            !inside
                && !(diagnostic.code == "PIE-S2315"
                    && extrema.contains(&(location.path.clone(), location.line, location.column)))
        })
        .cloned()
        .collect()
}

/// The fields of `raw` to walk, when it is a `Node` (a window frame and its bounds are not).
fn node_fields(ast: &Ast, raw: NodeId) -> Option<Vec<FieldValue>> {
    ast.node(raw).span().is_some().then(|| {
        ast.fields(raw)
            .into_iter()
            .map(|(_, field)| field)
            .collect()
    })
}

/// py: `semantic/analyzer.py:1175`
pub fn _reads_join_binding(ast: &Ast, relation: &DerivedRelation) -> bool {
    let bindings: HashSet<&str> = rel!(ast, *relation, join_clauses)
        .iter()
        .map(|clause| ast.get(*clause).target_binding_name.as_str())
        .collect();
    let mut pending = if bindings.is_empty() {
        vec![]
    } else {
        vec![FieldValue::Node(relation.raw())]
    };
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => pending.extend(items),
            FieldValue::Node(raw) => {
                if let Some(dotted) = ast.cast::<pietto_ast::ast_nodes::DottedNameExpr>(raw) {
                    if bindings.contains(ast.get(dotted).parts[0].as_str()) {
                        return true;
                    }
                } else if let Some(fields) = node_fields(ast, raw) {
                    pending.extend(fields);
                }
            }
        }
    }
    false
}

/// py: `semantic/analyzer.py:1190`
pub fn _groups_by_let(ast: &Ast, relation: &DerivedRelation) -> bool {
    let (Some(let_clause), Some(_)) = (
        *rel!(ast, *relation, let_clause),
        *rel!(ast, *relation, group_by_clause),
    ) else {
        return false;
    };
    let names: HashSet<&str> = ast
        .get(let_clause)
        .bindings
        .iter()
        .map(|binding| ast.get(*binding).name.as_str())
        .collect();
    // Each value with whether it lies in a GROUP BY key or an aggregate.
    let mut pending = vec![(FieldValue::Node(relation.raw()), false)];
    while let Some((value, grouped)) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => {
                pending.extend(items.into_iter().map(|item| (item, grouped)))
            }
            FieldValue::Node(raw) => {
                if let Some(name) = ast.cast::<pietto_ast::ast_nodes::NameExpr>(raw) {
                    if grouped && names.contains(ast.get(name).name.as_str()) {
                        return true;
                    }
                } else if let Some(fields) = node_fields(ast, raw) {
                    let grouped = grouped
                        || ast.kind(raw) == NodeKind::GroupByClause
                        || Expr::of(ast, raw)
                            .is_some_and(|expression| is_semantic_aggregate_call(ast, expression));
                    pending.extend(fields.into_iter().map(|field| (field, grouped)));
                }
            }
        }
    }
    false
}

/// py: `semantic/analyzer.py:1215` — the spans of the `min` and `max` calls whose argument is a
/// `let:` name in a relation without GROUP BY.
pub fn _let_extrema(ast: &Ast, relation: &DerivedRelation) -> Vec<Span> {
    let (Some(let_clause), None) = (
        *rel!(ast, *relation, let_clause),
        *rel!(ast, *relation, group_by_clause),
    ) else {
        return vec![];
    };
    let names: HashSet<&str> = ast
        .get(let_clause)
        .bindings
        .iter()
        .map(|binding| ast.get(*binding).name.as_str())
        .collect();
    let mut spans = Vec::new();
    let mut pending = vec![FieldValue::Node(relation.raw())];
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => pending.extend(items),
            FieldValue::Node(raw) => {
                let Some(fields) = node_fields(ast, raw) else {
                    continue;
                };
                if let Some(call) = ast.cast::<CallExpr>(raw) {
                    let node = ast.get(call);
                    let extremum = semantic_aggregate_call_name(ast, Expr::CallExpr(call))
                        .is_some_and(|name| {
                            name == MIN_AGGREGATE_NAME || name == MAX_AGGREGATE_NAME
                        });
                    if extremum
                        && let [Expr::NameExpr(argument)] = node.arguments.as_slice()
                        && names.contains(ast.get(*argument).name.as_str())
                    {
                        spans.push(node.span.clone());
                    }
                }
                pending.extend(fields);
            }
        }
    }
    spans
}

/// py: `semantic/analyzer.py:1242`
pub fn _within(ast: &Ast, location: &Arc<SourceLocation>, span: Span) -> bool {
    let _ = ast;
    let start = (i64::from(span.line), i64::from(span.column));
    let end = (i64::from(span.end_line), i64::from(span.end_column));
    let at = (location.line, location.column);
    location.path.as_ref() == span.path.as_deref() && start <= at && at < end
}

/// py: `semantic/analyzer.py:1330` — a relation input schema for private post-analysis fact
/// collection.
pub fn _relation_input_schema(
    ast: &Ast,
    definition: &DerivedRelation,
    from_resolutions: &FromResolutions,
    source_row_schemas: &SourceRows,
    relation_row_schemas: &RelationRows,
    joined_inputs: Option<&RelationRows>,
) -> Arc<RowSchema> {
    if let Some(joined) = joined_inputs.and_then(|joined| joined.get(definition)) {
        return Arc::clone(joined);
    }
    match from_resolutions.get(rel!(ast, *definition, from_clause)) {
        Some(RelationDefinition::SourceDef(target)) => Arc::clone(&source_row_schemas[target]),
        Some(RelationDefinition::TableDef(target)) => {
            Arc::clone(&relation_row_schemas[&D::TableDef(*target)])
        }
        Some(RelationDefinition::QueryDef(target)) => {
            Arc::clone(&relation_row_schemas[&D::QueryDef(*target)])
        }
        None => unknown_row(),
    }
}

/// py: `semantic/analyzer.py:1431`
pub fn _expression_children(ast: &Ast, expression: Expr) -> Vec<Expr> {
    match expression {
        Expr::CallExpr(id) => ast.get(id).arguments.clone(),
        Expr::UnaryExpr(id) => vec![ast.get(id).operand],
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            vec![node.when_true, node.condition, node.when_false]
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            let mut children = vec![node.value];
            children.extend(node.options.iter().copied());
            children
        }
        Expr::CastExpr(id) => vec![ast.get(id).value],
        Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            vec![node.value, node.lower, node.upper]
        }
        Expr::IsNullExpr(id) => vec![ast.get(id).value],
        Expr::GeneratorExpr(id) => ast.get(id).operands(),
        Expr::LiteralExpr(_)
        | Expr::NameExpr(_)
        | Expr::DottedNameExpr(_)
        | Expr::CollectRelationExpr(_)
        | Expr::WindowExpr(_)
        | Expr::AnyExpr(_) => vec![],
        other => panic!(
            "AssertionError: Unsupported expression: {:?}",
            ast.kind(other.raw())
        ),
    }
}

/// py: `semantic/analyzer.py:1467` — refine relation schemas from computed projection
/// expression types.
///
/// # Errors
/// [`DepthExceeded`] where Python raises RecursionError.
pub fn _analyze_relation_schema_expressions(
    ast: &mut Ast,
    shadows: &ShadowScope,
    script: Id<Script>,
    mode: CheckMode,
    from_resolutions: &FromResolutions,
    set_inputs: &SetSources,
    source_row_schemas: &SourceRows,
    cyclic_relations: &BTreeSet<DerivedRelation>,
    type_expansions: &TypeResolutions,
    single_file: bool,
    join_structures: &IndexMap<DerivedRelation, Arc<JoinStructure>>,
    existence_generators: &[Arc<AnyUseInfo>],
    any_uses: &[Arc<AnyValueInfo>],
    any_resolutions: Option<&IndexMap<Id<AnyExpr>, AvR>>,
    failed_relationship_calls: &[Arc<RelationshipCallFailure>],
) -> Result<
    (
        RelationRows,
        Diags,
        TypeMap,
        Diags,
        IndexMap<DerivedRelation, Arc<LetScopeSemanticInfo>>,
        IndexMap<Id<WindowExpr>, Arc<WindowExpressionAnalysis>>,
        IndexMap<Id<WindowExpr>, Arc<AggregateWindowAnalysis>>,
        IndexMap<DerivedRelation, Arc<ResolvedNamedWindowNamespace>>,
        SourceRows,
    ),
    DepthExceeded,
> {
    // The rows of a set operation change with those of its operands, pass by pass.
    let mut set_rows: SourceRows = source_row_schemas.clone();
    let build_joined_input =
        |ast: &Ast, definition: &RsD, schema_of: &dyn Fn(&RsR) -> Arc<RowSchema>| {
            let structure = join_structures.get(&conv!(*definition, RsD => D))?;
            let schema_of = |relation: &P| {
                schema_of(&conv!(relation.clone(), P => RsR; SourceDef, TableDef, QueryDef))
            };
            Some(join_input_row(ast, structure, &schema_of))
        };
    let joined_input_builder: Option<&JoinedInputBuilder> =
        single_file.then_some(&build_joined_input as &JoinedInputBuilder);
    let definitions = ast.get(script).definitions.clone();
    let reserved_names: Option<IndexMap<D, BTreeSet<String>>> = single_file.then(|| {
        definitions
            .iter()
            .filter_map(|item| D::of(*item))
            .filter(|definition| !rel!(ast, *definition, join_clauses).is_empty())
            .map(|definition| {
                let generated: Vec<_> = existence_generators
                    .iter()
                    .filter(|item| item.owner == definition)
                    .map(|item| item.clause)
                    .collect();
                let names = join_reserved_let_names(ast, &conv!(definition, D => LbD), &generated);
                (definition, names)
            })
            .collect()
    });
    let reserved_schemas: Option<IndexMap<RsD, BTreeSet<String>>> =
        reserved_names.as_ref().map(|names| {
            names
                .iter()
                .map(|(definition, names)| (conv!(*definition, D => RsD), names.clone()))
                .collect()
        });
    let reserved_lets: Option<IndexMap<LbD, BTreeSet<String>>> =
        reserved_names.as_ref().map(|names| {
            names
                .iter()
                .map(|(definition, names)| (conv!(*definition, D => LbD), names.clone()))
                .collect()
        });
    let schema_from: IndexMap<Id<FromClause>, RsR> = from_resolutions
        .iter()
        .map(|(clause, target)| {
            (
                *clause,
                conv!(*target, RelationDefinition => RsR; SourceDef, TableDef, QueryDef),
            )
        })
        .collect();
    let let_from: IndexMap<Id<FromClause>, LbR> = from_resolutions
        .iter()
        .map(|(clause, target)| {
            (
                *clause,
                conv!(*target, RelationDefinition => LbR; SourceDef, TableDef, QueryDef),
            )
        })
        .collect();
    let schema_cyclic: BTreeSet<RsD> = cyclic_relations
        .iter()
        .map(|definition| conv!(*definition, D => RsD))
        .collect();
    let from_schemas = |schemas: IndexMap<RsD, Arc<RowSchema>>| -> RelationRows {
        schemas
            .into_iter()
            .map(|(definition, schema)| (conv!(definition, RsD => D), schema))
            .collect()
    };
    let let_rows = |schemas: &RelationRows| {
        RelationInputSchemas::Dict(
            schemas
                .iter()
                .map(|(definition, schema)| (conv!(*definition, D => LbD), Arc::clone(schema)))
                .collect(),
        )
    };
    let let_joined = |joined: &Option<RelationRows>| -> Option<IndexMap<LbD, Arc<RowSchema>>> {
        joined.as_ref().map(|joined| {
            joined
                .iter()
                .map(|(definition, schema)| (conv!(*definition, D => LbD), Arc::clone(schema)))
                .collect()
        })
    };
    let from_lets = |scopes: IndexMap<LbD, Arc<LetScopeSemanticInfo>>| {
        scopes
            .into_iter()
            .map(|(definition, scope)| (conv!(definition, LbD => D), scope))
            .collect::<IndexMap<D, Arc<LetScopeSemanticInfo>>>()
    };

    let (schemas, _) = propagate_relation_schemas(
        ast,
        script,
        mode,
        &schema_from,
        source_row_schemas,
        &schema_cyclic,
        None,
        None,
        Some(type_expansions),
        None,
        joined_input_builder,
        reserved_schemas.as_ref(),
    )?;
    let mut relation_row_schemas = from_schemas(schemas);
    let derived_relation_count = definitions
        .iter()
        .filter(|item| D::of(**item).is_some())
        .count();
    let iteration_limit = derived_relation_count + 1;
    let mut stabilized = false;

    // Each pass types every relation against the previous pass's schemas, then
    // projects every relation after the relation it reads. A pass redoes only a
    // relation whose input changed, so a chain of tables that settles one level
    // per pass costs linear rather than quadratic time, with the same passes
    // and schemas as redoing every relation. Expressions belong to one relation
    // each, so its value types replace the ones it had.
    let ordered: Vec<D> = relation_row_schemas.keys().copied().collect();
    let positions: HashMap<D, usize> = ordered
        .iter()
        .enumerate()
        .map(|(index, definition)| (*definition, index))
        .collect();
    let mut readers: HashMap<D, Vec<D>> = HashMap::new();
    for &definition in &ordered {
        let mut targets: Vec<Option<D>> =
            vec![
                match from_resolutions.get(rel!(ast, definition, from_clause)) {
                    Some(RelationDefinition::TableDef(id)) => Some(D::TableDef(*id)),
                    Some(RelationDefinition::QueryDef(id)) => Some(D::QueryDef(*id)),
                    _ => None,
                },
            ];
        if let Some(structure) = join_structures.get(&definition) {
            targets.extend(
                structure
                    .inputs
                    .iter()
                    .skip(1)
                    .map(|item| match item.relation {
                        P::TableDef(id) => Some(D::TableDef(id)),
                        P::QueryDef(id) => Some(D::QueryDef(id)),
                        P::SourceDef(_) => None,
                    }),
            );
        }
        let set = set_of(ast, definition, from_resolutions, set_inputs);
        targets.extend(
            (set.iter().flat_map(|(_, set)| &set.operands))
                .map(|operand| operand.relation.as_ref().and_then(set_operations::derived)),
        );
        if let Some(any_resolutions) = any_resolutions {
            targets.extend(
                any_uses
                    .iter()
                    .filter(|item| item.owner == definition)
                    .map(|item| match any_resolutions.get(&item.expression) {
                        Some(AvR::TableDef(id)) => Some(D::TableDef(*id)),
                        Some(AvR::QueryDef(id)) => Some(D::QueryDef(*id)),
                        _ => None,
                    }),
            );
        }
        for target in targets.into_iter().flatten().collect::<IndexSet<D>>() {
            readers.entry(target).or_default().push(definition);
        }
    }
    let mut temporary_value_types: TypeMap = IndexMap::new();
    let mut typed: HashMap<D, Vec<Expr>> = HashMap::new();
    let mut retyped = ordered.clone();
    for _ in 0..iteration_limit {
        let previous_rows = let_rows(&relation_row_schemas);
        for definition in retyped.iter().copied().collect::<IndexSet<D>>() {
            if let Some((source, set)) = set_of(ast, definition, from_resolutions, set_inputs) {
                let rows = operand_rows(set, &set_rows, &relation_row_schemas, cyclic_relations);
                set_rows.insert(source, set_row(ast, set, &rows, type_expansions));
            }
            let source_row_schemas = &set_rows;
            let joined_inputs = single_file.then(|| {
                joined_input_rows(
                    ast,
                    &[definition_of(definition)],
                    join_structures,
                    source_row_schemas,
                    &relation_row_schemas,
                )
            });
            for expression in typed.remove(&definition).unwrap_or_default() {
                temporary_value_types.swap_remove(&expression);
            }
            let (temporary_let_scopes, temporary_let_value_types, temporary_let_diagnostics) =
                analyze_relation_let_bindings(
                    ast,
                    &[definition_of(definition)],
                    &let_from,
                    source_row_schemas,
                    &previous_rows,
                    !single_file,
                    Some(type_expansions),
                    let_joined(&joined_inputs).as_ref(),
                    reserved_lets.as_ref(),
                    None,
                    failed_relationship_calls,
                );
            let let_value_types: IndexMap<D, NameTypes> = from_lets(temporary_let_scopes)
                .into_iter()
                .map(|(relation, scope)| (relation, scope.value_types.clone()))
                .collect();
            let alone = ast.push(pietto_ast::ast_nodes::Script {
                definitions: vec![definition_of(definition)],
                ..ast.get(script).clone()
            });
            let (mut relation_value_types, _, _, _) = type_relation_expressions(
                ast,
                shadows,
                alone,
                from_resolutions,
                source_row_schemas,
                &relation_row_schemas,
                Some(&let_value_types),
                None,
                Some(type_expansions),
                &temporary_let_diagnostics,
                single_file,
                Some(&temporary_let_value_types),
                joined_inputs.as_ref(),
                failed_relationship_calls,
            );
            relation_value_types.items.extend(temporary_let_value_types);
            typed.insert(
                definition,
                relation_value_types.items.keys().copied().collect(),
            );
            temporary_value_types.extend(relation_value_types.items);
        }
        let positions_now: BTreeSet<usize> = retyped.iter().map(|item| positions[item]).collect();
        let mut queued: HashSet<usize> = positions_now.iter().copied().collect();
        let mut pending: BinaryHeap<Reverse<usize>> =
            positions_now.into_iter().map(Reverse).collect();
        retyped = Vec::new();
        stabilized = true;
        while let Some(Reverse(position)) = pending.pop() {
            let definition = ordered[position];
            if let Some((source, set)) = set_of(ast, definition, from_resolutions, set_inputs) {
                let rows = operand_rows(set, &set_rows, &relation_row_schemas, cyclic_relations);
                set_rows.insert(source, set_row(ast, set, &rows, type_expansions));
            }
            let source_row_schemas = &set_rows;
            let as_schema = conv!(definition, D => RsD);
            let input_schema =
                if reads_relation_input(ast, &as_schema, &schema_cyclic, joined_input_builder) {
                    let joined = single_file.then(|| {
                        joined_input_rows(
                            ast,
                            &[definition_of(definition)],
                            join_structures,
                            source_row_schemas,
                            &relation_row_schemas,
                        )
                    });
                    _relation_input_schema(
                        ast,
                        &definition,
                        from_resolutions,
                        source_row_schemas,
                        &relation_row_schemas,
                        joined.as_ref(),
                    )
                } else {
                    unknown_row()
                };
            let schema = project_relation_schema(
                ast,
                &as_schema,
                &input_schema,
                mode,
                &temporary_value_types,
                type_expansions,
                joined_input_builder,
                reserved_schemas.as_ref(),
            );
            let previous = Arc::clone(&relation_row_schemas[&definition]);
            if schema == previous {
                continue;
            }
            relation_row_schemas.insert(definition, Arc::clone(&schema));
            if _schema_fingerprint(&schema) != _schema_fingerprint(&previous) {
                stabilized = false;
            }
            for &reader in readers.get(&definition).into_iter().flatten() {
                retyped.push(reader);
                let position = positions[&reader];
                if reads_relation_input(
                    ast,
                    &conv!(reader, D => RsD),
                    &schema_cyclic,
                    joined_input_builder,
                ) && queued.insert(position)
                {
                    pending.push(Reverse(position));
                }
            }
        }
        if stabilized {
            break;
        }
    }
    let source_row_schemas = &set_rows;

    let joined_inputs = single_file.then(|| {
        joined_input_rows(
            ast,
            &definitions,
            join_structures,
            source_row_schemas,
            &relation_row_schemas,
        )
    });
    let (let_scopes, let_value_types, let_diagnostics) = analyze_relation_let_bindings(
        ast,
        &definitions,
        &let_from,
        source_row_schemas,
        &let_rows(&relation_row_schemas),
        !single_file,
        Some(type_expansions),
        let_joined(&joined_inputs).as_ref(),
        reserved_lets.as_ref(),
        None,
        failed_relationship_calls,
    );
    let let_scopes = from_lets(let_scopes);
    let relation_let_value_types: IndexMap<D, NameTypes> = let_scopes
        .iter()
        .map(|(definition, scope)| (*definition, scope.value_types.clone()))
        .collect();
    let (
        mut relation_value_types,
        mut relation_expression_diagnostics,
        analyzed_windows,
        named_window_namespaces,
    ) = type_relation_expressions(
        ast,
        shadows,
        script,
        from_resolutions,
        source_row_schemas,
        &relation_row_schemas,
        Some(&relation_let_value_types),
        None,
        Some(type_expansions),
        &let_diagnostics,
        single_file,
        Some(&let_value_types),
        joined_inputs.as_ref(),
        failed_relationship_calls,
    );
    relation_value_types.items.extend(let_value_types);
    relation_expression_diagnostics.extend(let_diagnostics);
    let expansion_diagnostics: Diags = if single_file {
        let_scopes
            .iter()
            .flat_map(|(definition, scope)| {
                let_expansion_diagnostics(
                    ast,
                    &conv!(*definition, D => LbD),
                    &scope.value_types,
                    &[],
                    true,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    // A key over the let inlining limit already has that error: no PIE-S2380.
    let over_limit: HashSet<&SourceLocation> = expansion_diagnostics
        .iter()
        .map(|item| &*item.location)
        .collect();
    relation_expression_diagnostics
        .retain(|item| !(item.code == "PIE-S2380" && over_limit.contains(&*item.location)));
    relation_expression_diagnostics.extend(expansion_diagnostics);
    let reported: BTreeSet<Arc<Diagnostic>> =
        relation_expression_diagnostics.iter().cloned().collect();
    let (final_schemas, schema_diagnostics) = propagate_relation_schemas(
        ast,
        script,
        mode,
        &schema_from,
        source_row_schemas,
        &schema_cyclic,
        Some(&relation_value_types.items),
        None,
        Some(type_expansions),
        Some(&reported),
        joined_input_builder,
        reserved_schemas.as_ref(),
    )?;
    if stabilized {
        relation_row_schemas = from_schemas(final_schemas);
    }

    let mut window_expression_analyses = IndexMap::new();
    let mut aggregate_window_analyses = IndexMap::new();
    for (expression, analysis) in analyzed_windows {
        match analysis {
            py::WindowExpressionAnalysisOrAggregateWindowAnalysis::WindowExpressionAnalysis(
                item,
            ) => {
                window_expression_analyses.insert(expression, item);
            }
            py::WindowExpressionAnalysisOrAggregateWindowAnalysis::AggregateWindowAnalysis(
                item,
            ) => {
                aggregate_window_analyses.insert(expression, item);
            }
        }
    }
    Ok((
        relation_row_schemas,
        schema_diagnostics,
        relation_value_types.items,
        relation_expression_diagnostics,
        let_scopes,
        window_expression_analyses,
        aggregate_window_analyses,
        named_window_namespaces,
        set_rows,
    ))
}

/// The set operation that `definition` stands for, and its private source.
fn set_of<'a>(
    ast: &Ast,
    definition: DerivedRelation,
    from_resolutions: &FromResolutions,
    set_inputs: &'a SetSources,
) -> Option<(Id<pietto_ast::ast_nodes::SourceDef>, &'a SetInputs)> {
    match from_resolutions.get(rel!(ast, definition, from_clause))? {
        RelationDefinition::SourceDef(source) => Some((*source, set_inputs.get(source)?)),
        _ => None,
    }
}

/// The rows of each operand of a set operation; those of a relation on a cycle are not known.
fn operand_rows(
    set: &SetInputs,
    source_rows: &SourceRows,
    relation_rows: &RelationRows,
    cyclic_relations: &BTreeSet<DerivedRelation>,
) -> Vec<Option<Arc<RowSchema>>> {
    let rows = |relation: &P| match (relation, set_operations::derived(relation)) {
        (P::SourceDef(id), _) => source_rows.get(id).cloned(),
        (_, derived) => derived
            .filter(|derived| !cyclic_relations.contains(derived))
            .and_then(|derived| relation_rows.get(&derived).cloned()),
    };
    (set.operands.iter())
        .map(|operand| operand.relation.as_ref().and_then(rows))
        .collect()
}

/// py: `semantic/analyzer.py:1772` — type each field of an alias of an enum as that enum, as a
/// project does.
pub fn _enum_alias_fields_as_enums(
    ast: &Ast,
    schema: &Arc<RowSchema>,
    type_expansions: &TypeResolutions,
) -> Arc<RowSchema> {
    let fields = schema
        .fields
        .iter()
        .map(|(name, row_field)| {
            let alias: Option<Id<TypeDef>> = (row_field.resolved_type.kind == TypeKind::TypeAlias)
                .then(|| {
                    row_field
                        .resolved_type
                        .definition
                        .and_then(|raw| ast.cast(raw))
                })
                .flatten();
            let expanded = alias.and_then(|alias| type_expansions.get(&ast.get(alias).base));
            let field = match expanded {
                Some(expanded) if expanded.kind == TypeKind::Enum => Arc::new(RowField {
                    resolved_type: Arc::clone(expanded),
                    ..(**row_field).clone()
                }),
                _ => Arc::clone(row_field),
            };
            (name.clone(), field)
        })
        .collect();
    Arc::new(RowSchema {
        fields,
        ..(**schema).clone()
    })
}

/// py: `semantic/analyzer.py:1795` — compare relation schemas by stable semantic facts instead
/// of identity.
pub fn _schema_fingerprint(
    schema: &Arc<RowSchema>,
) -> (bool, Vec<(String, String, TypeKind, EffectiveNullability)>) {
    (
        schema.is_unknown,
        schema
            .fields
            .iter()
            .map(|(name, field)| {
                (
                    name.clone(),
                    field.resolved_type.name.clone(),
                    field.resolved_type.kind,
                    field.nullability,
                )
            })
            .collect(),
    )
}

/// py: `semantic/analyzer.py:1814` — admitted relation-local let expressions for satisfying
/// checks.
pub fn _relation_let_expressions_for_satisfying(
    ast: &Ast,
    let_scopes: &IndexMap<DerivedRelation, Arc<LetScopeSemanticInfo>>,
) -> IndexMap<DerivedRelation, NameExprs> {
    let_scopes
        .iter()
        .map(|(definition, scope)| {
            let expressions = scope
                .bindings
                .iter()
                .map(|binding| ast.get(*binding))
                .filter(|binding| scope.value_types.contains_key(&binding.name))
                .map(|binding| (binding.name.clone(), binding.expression))
                .collect();
            (*definition, expressions)
        })
        .collect()
}

/// py: `semantic/analyzer.py:1829` — the name of the namespace a top-level definition belongs
/// to (the caller picks that namespace's table).
pub fn _namespace_for(ast: &Ast, definition: Definition) -> &'static str {
    match definition {
        Definition::TypeDef(_) | Definition::EnumDef(_) | Definition::ShapeDef(_) => "type",
        Definition::ConstraintDef(_) | Definition::DeriveDef(_) => "callable",
        Definition::SourceDef(_)
        | Definition::TableDef(_)
        | Definition::QueryDef(_)
        | Definition::SetRelationDef(_) => "relation",
        other => panic!(
            "AssertionError: Unsupported definition: {:?}",
            ast.kind(other.raw())
        ),
    }
}

/// py: `semantic/analyzer.py:1847` — a duplicate at the later definition's complete source span.
pub fn _duplicate_diagnostic(
    ast: &Ast,
    definition: Definition,
    namespace_name: &str,
) -> Arc<Diagnostic> {
    Arc::new(py::diagnostic(
        py::span(ast, definition.raw()),
        "PIE-S2001",
        Severity::Error,
        format!(
            "Duplicate symbol name in {namespace_name} namespace: {}",
            definition_name(ast, definition)
        ),
        None,
    ))
}

/// py: `semantic/analyzer.py:1870` — each repeated member name once at the enum declaration.
pub fn _duplicate_enum_member_diagnostics(ast: &Ast, definition: Id<EnumDef>) -> Diags {
    let node = ast.get(definition);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut repeated: IndexSet<&str> = IndexSet::new();
    for member in &node.members {
        if !seen.insert(member) {
            repeated.insert(member);
        }
    }
    repeated
        .into_iter()
        .map(|member| {
            Arc::new(py::diagnostic(
                &node.span,
                "PIE-S2001",
                Severity::Error,
                format!("Duplicate member name in enum {}: {member}", node.name),
                None,
            ))
        })
        .collect()
}

/// py: `semantic/analyzer.py:1900` — supported type expressions in source order.
pub fn _iter_type_expressions(ast: &Ast, script: Id<Script>) -> Vec<Id<TypeExpr>> {
    let mut found = Vec::new();
    for &definition in &ast.get(script).definitions {
        match definition {
            Definition::TypeDef(id) => found.push(ast.get(id).base),
            Definition::ConstraintDef(_) | Definition::DeriveDef(_) => {
                let (parameters, return_type) = signature(ast, definition);
                found.extend(parameters.iter().map(|item| ast.get(*item).r#type));
                found.push(return_type);
            }
            Definition::ShapeDef(id) => {
                found.extend(
                    ast.get(id)
                        .fields()
                        .into_iter()
                        .map(|field| ast.get(field).type_expr),
                );
            }
            _ => {}
        }
    }
    found
}

fn signature(
    ast: &Ast,
    definition: Definition,
) -> (&[Id<pietto_ast::ast_nodes::Parameter>], Id<TypeExpr>) {
    match definition {
        Definition::ConstraintDef(id) => {
            let node: &ConstraintDef = ast.get(id);
            (&node.parameters, node.return_type)
        }
        Definition::DeriveDef(id) => {
            let node: &DeriveDef = ast.get(id);
            (&node.parameters, node.return_type)
        }
        _ => unreachable!("a constraint or derive"),
    }
}

fn callable_body(ast: &Ast, definition: Definition) -> Expr {
    match definition {
        Definition::ConstraintDef(id) => ast.get(id).body,
        Definition::DeriveDef(id) => ast.get(id).body,
        _ => unreachable!("a constraint or derive"),
    }
}

/// py: `semantic/analyzer.py:1915` — cast targets without applying declaration-nullability
/// policy.
pub fn _iter_cast_target_type_expressions(ast: &Ast, script: Id<Script>) -> Vec<Id<TypeExpr>> {
    let mut found = Vec::new();
    let node = ast.get(script);
    for &definition in &node.definitions {
        match definition {
            Definition::TypeDef(id) => {
                let item = ast.get(id);
                found.extend(_cast_targets_in_type_arguments(ast, item.base));
                for ensure in &item.ensures {
                    cast_targets_into(ast, ast.get(*ensure).expression, &mut found);
                }
            }
            Definition::ConstraintDef(_) | Definition::DeriveDef(_) => {
                let (parameters, return_type) = signature(ast, definition);
                for parameter in parameters {
                    found.extend(_cast_targets_in_type_arguments(
                        ast,
                        ast.get(*parameter).r#type,
                    ));
                }
                found.extend(_cast_targets_in_type_arguments(ast, return_type));
                cast_targets_into(ast, callable_body(ast, definition), &mut found);
            }
            Definition::ShapeDef(id) => {
                for item in &ast.get(id).items {
                    match *item {
                        ShapeItem::FieldDef(field) => {
                            let field = ast.get(field);
                            found.extend(_cast_targets_in_type_arguments(ast, field.type_expr));
                            if let Some(derive) = field.derive_expression {
                                cast_targets_into(ast, derive, &mut found);
                            }
                            for ensure in &field.ensure_clauses {
                                cast_targets_into(ast, ast.get(*ensure).expression, &mut found);
                            }
                        }
                        ShapeItem::CheckDef(check) => {
                            cast_targets_into(ast, ast.get(check).expression, &mut found);
                        }
                        ShapeItem::IndexDef(index) => {
                            if let Some(predicate) = ast.get(index).predicate {
                                cast_targets_into(ast, predicate, &mut found);
                            }
                        }
                        ShapeItem::UniqueDef(_) => {}
                    }
                }
            }
            Definition::SourceDef(id) => cast_targets_into(ast, ast.get(id).connector, &mut found),
            Definition::TableDef(id) => found.extend(_relation_cast_targets(ast, &D::TableDef(id))),
            Definition::QueryDef(id) => found.extend(_relation_cast_targets(ast, &D::QueryDef(id))),
            _ => {}
        }
    }
    for template in &node.relationship_templates {
        cast_targets_into(ast, ast.get(*template).body, &mut found);
    }
    found
}

/// py: `semantic/analyzer.py:1948` — casts written in one declaration type's value arguments.
pub fn _cast_targets_in_type_arguments(ast: &Ast, type_expr: Id<TypeExpr>) -> Vec<Id<TypeExpr>> {
    let mut found = Vec::new();
    for argument in &ast.get(type_expr).arguments {
        cast_targets_into(ast, ast.get(*argument).value, &mut found);
    }
    found
}

/// py: `semantic/analyzer.py:1955` — resolve one declared or cast-target type without weakening
/// validation.
pub fn _record_type_expression(
    ast: &Ast,
    type_expr: Id<TypeExpr>,
    type_symbols: &IndexMap<String, Definition>,
    type_resolutions: &mut TypeResolutions,
    type_nullability: &mut IndexMap<Id<TypeExpr>, EffectiveNullability>,
    decimal_precision_scales: &mut Precisions,
    diagnostics: &mut Diags,
) {
    let resolved_type = _resolve_type(ast, type_expr, type_symbols);
    let unknown = resolved_type.kind == TypeKind::Unknown;
    type_resolutions.insert(type_expr, resolved_type);
    type_nullability.insert(type_expr, _effective_nullability(ast, type_expr));
    if unknown {
        diagnostics.push(_unknown_type_diagnostic(ast, type_expr));
    }
    let (decimal_precision_scale, decimal_diagnostic) =
        _decimal_precision_scale_fact(ast, type_expr);
    if let Some(fact) = decimal_precision_scale {
        decimal_precision_scales.insert(type_expr, fact);
    }
    diagnostics.extend(decimal_diagnostic);
}

/// py: `semantic/analyzer.py:1980` — casts from one relation body in authored clause order.
pub fn _relation_cast_targets(
    ast: &Ast,
    definition: &crate::py::TableDefOrQueryDef,
) -> Vec<Id<TypeExpr>> {
    let definition = *definition;
    let mut found = Vec::new();
    if let Some(clause) = *rel!(ast, definition, let_clause) {
        for binding in &ast.get(clause).bindings {
            cast_targets_into(ast, ast.get(*binding).expression, &mut found);
        }
    }
    if let Some(clause) = *rel!(ast, definition, where_clause) {
        cast_targets_into(ast, ast.get(clause).expression, &mut found);
    }
    // A GROUP BY key is a name or a dotted name: no cast.
    for item in rel!(ast, definition, select_items) {
        cast_targets_into(ast, ast.get(*item).expression, &mut found);
    }
    if let Some(clause) = *rel!(ast, definition, satisfying_clause) {
        cast_targets_into(ast, ast.get(clause).expression, &mut found);
    }
    if let Some(clause) = *rel!(ast, definition, qualify_clause) {
        cast_targets_into(ast, ast.get(clause).expression, &mut found);
    }
    if let Some(clause) = *rel!(ast, definition, order_by_clause) {
        for item in &ast.get(clause).items {
            cast_targets_into(ast, ast.get(*item).expression, &mut found);
        }
    }
    if let Some(clause) = *rel!(ast, definition, limit_clause) {
        cast_targets_into(ast, ast.get(clause).expression, &mut found);
    }
    for join in rel!(ast, definition, join_clauses) {
        if let Some(on) = ast.get(*join).on_clause {
            cast_targets_into(ast, ast.get(on).expression, &mut found);
        }
    }
    for named_window in rel!(ast, definition, named_windows) {
        if let Some(spec) = ast.get(*named_window).spec {
            found.extend(_window_spec_cast_targets(ast, spec));
        }
    }
    found
}

fn cast_targets_into(ast: &Ast, expression: Expr, found: &mut Vec<Id<TypeExpr>>) {
    match expression {
        Expr::AnyExpr(id) => cast_targets_into(ast, ast.get(id).predicate, found),
        Expr::CastExpr(id) => {
            cast_targets_into(ast, ast.get(id).value, found);
            found.push(ast.get(id).target);
        }
        Expr::WindowExpr(id) => {
            cast_targets_into(ast, Expr::CallExpr(ast.get(id).call), found);
            found.extend(_window_spec_cast_targets(ast, ast.get(id).spec));
        }
        _ => {
            for child in _expression_children(ast, expression) {
                cast_targets_into(ast, child, found);
            }
        }
    }
}

/// py: `semantic/analyzer.py:2010` — every cast target while preserving expression source order.
pub fn _cast_targets_in_expression(ast: &Ast, expression: Expr) -> Vec<Id<TypeExpr>> {
    let mut found = Vec::new();
    cast_targets_into(ast, expression, &mut found);
    found
}

/// py: `semantic/analyzer.py:2028` — casts in a parsed window spec without widening its
/// semantics.
pub fn _window_spec_cast_targets(ast: &Ast, spec: Id<WindowSpec>) -> Vec<Id<TypeExpr>> {
    let spec = ast.get(spec);
    let mut found = Vec::new();
    for expression in &spec.partition_by {
        cast_targets_into(ast, *expression, &mut found);
    }
    for item in &spec.order_by {
        cast_targets_into(ast, ast.get(*item).expression, &mut found);
    }
    let frame = ast.get(spec.frame);
    for bound in [frame.start, frame.end].into_iter().flatten() {
        if let Some(offset) = ast.get(bound).offset {
            cast_targets_into(ast, offset, &mut found);
        }
    }
    found
}

/// py: `semantic/analyzer.py:2041` — resolve one type name without alias expansion.
pub fn _resolve_type(
    ast: &Ast,
    type_expr: Id<TypeExpr>,
    type_symbols: &IndexMap<String, Definition>,
) -> Arc<ResolvedType> {
    let name = &ast.get(type_expr).name;
    let replaced =
        REPLACEABLE_TYPE_NAMES.contains(&name.as_str()) && type_symbols.contains_key(name);
    if BUILTIN_TYPE_NAMES.contains(&name.as_str()) && !replaced {
        return Arc::new(ResolvedType {
            name: name.clone(),
            kind: TypeKind::Builtin,
            definition: None,
        });
    }
    let definition = type_symbols.get(name);
    let kind = match definition {
        Some(Definition::TypeDef(_)) => TypeKind::TypeAlias,
        Some(Definition::EnumDef(_)) => TypeKind::Enum,
        Some(Definition::ShapeDef(_)) => TypeKind::Shape,
        _ => {
            return Arc::new(ResolvedType {
                name: name.clone(),
                kind: TypeKind::Unknown,
                definition: None,
            });
        }
    };
    Arc::new(ResolvedType {
        name: name.clone(),
        kind,
        definition: definition.map(|item| item.raw()),
    })
}

/// py: `semantic/analyzer.py:2066` — validate and return internal Decimal precision-scale facts.
pub fn _decimal_precision_scale_fact(
    ast: &Ast,
    type_expr: Id<TypeExpr>,
) -> (Option<Arc<DecimalPrecisionScale>>, Option<Arc<Diagnostic>>) {
    let node = ast.get(type_expr);
    if node.name != "Decimal" || node.arguments.is_empty() {
        return (None, None);
    }
    let arguments: Vec<_> = node.arguments.iter().map(|item| ast.get(*item)).collect();
    let refuse = |message: &str| {
        (
            None,
            Some(_invalid_decimal_type_arguments_diagnostic(
                ast, type_expr, message,
            )),
        )
    };
    if arguments.len() != 2 || arguments.iter().any(|argument| argument.name.is_some()) {
        return refuse(
            "Decimal precision-scale requires exactly two positional integer literal arguments",
        );
    }
    let precision = _integer_literal_value(ast, arguments[0].value);
    let scale = _integer_literal_value(ast, arguments[1].value);
    let (Some(precision), Some(scale)) = (precision, scale) else {
        return refuse("Decimal precision and scale must be integer literals");
    };
    if !(1..=_DECIMAL_PRECISION_MAX).contains(&precision) {
        return refuse(&format!(
            "Decimal precision must be an integer from 1 to {_DECIMAL_PRECISION_MAX}"
        ));
    }
    if scale < 0 || scale > precision {
        return refuse("Decimal scale must be an integer from 0 to precision");
    }
    (
        Some(Arc::new(DecimalPrecisionScale { precision, scale })),
        None,
    )
}

/// The digits that the declared type `type_expr` writes, also through type aliases of its file;
/// none for a bare `Decimal`, and for any other type.
#[must_use]
pub fn declared_digits(
    ast: &Ast,
    type_expr: Id<TypeExpr>,
    type_resolutions: &TypeResolutions,
) -> Digits {
    let mut current = type_expr;
    // One alias a step; an alias cycle is an error, and the bound ends it.
    for _ in 0..=type_resolutions.len() {
        if let (Some(fact), _) = _decimal_precision_scale_fact(ast, current) {
            let (precision, scale) = (fact.precision, fact.scale);
            return Digits(Some(DecimalType { precision, scale }), false);
        }
        let alias = (type_resolutions.get(&current))
            .filter(|resolved| resolved.kind == TypeKind::TypeAlias)
            .and_then(|resolved| resolved.definition)
            .and_then(|raw| ast.cast::<TypeDef>(raw));
        let Some(alias) = alias else {
            break;
        };
        current = ast.get(alias).base;
    }
    Digits::default()
}

/// py: `semantic/analyzer.py:2119` — copy Decimal precision-scale facts to safe alias-use type
/// expressions.
pub fn _propagate_decimal_precision_scale_aliases(
    ast: &Ast,
    type_resolutions: &TypeResolutions,
    decimal_precision_scales: &Precisions,
) -> Precisions {
    type_resolutions
        .iter()
        .filter(|(type_expr, resolved_type)| {
            !decimal_precision_scales.contains_key(*type_expr)
                && resolved_type.kind == TypeKind::TypeAlias
        })
        .filter_map(|(type_expr, resolved_type)| {
            _decimal_precision_scale_for_alias_target(
                ast,
                resolved_type,
                type_resolutions,
                decimal_precision_scales,
            )
            .map(|fact| (*type_expr, fact))
        })
        .collect()
}

/// py: `semantic/analyzer.py:2142` — resolve an alias target to existing Decimal precision-scale
/// facts.
pub fn _decimal_precision_scale_for_alias_target(
    ast: &Ast,
    resolved_type: &Arc<ResolvedType>,
    type_resolutions: &TypeResolutions,
    decimal_precision_scales: &Precisions,
) -> Option<Arc<DecimalPrecisionScale>> {
    let mut visited: HashSet<Id<TypeDef>> = HashSet::new();
    let mut current = resolved_type
        .definition
        .and_then(|raw| ast.cast::<TypeDef>(raw));
    while let Some(alias) = current {
        if !visited.insert(alias) {
            break;
        }
        let base = ast.get(alias).base;
        if let Some(fact) = decimal_precision_scales.get(&base) {
            return Some(Arc::clone(fact));
        }
        let direct = type_resolutions.get(&base)?;
        if direct.kind != TypeKind::TypeAlias {
            return None;
        }
        current = direct.definition.and_then(|raw| ast.cast::<TypeDef>(raw));
    }
    None
}

/// py: `semantic/analyzer.py:2164` — an `int` literal's value; one beyond `i64` saturates,
/// which keeps every Decimal range check's outcome.
pub fn _integer_literal_value(ast: &Ast, expression: Expr) -> Option<i64> {
    let Expr::LiteralExpr(id) = expression else {
        return None;
    };
    let LiteralValue::Int(value) = &ast.get(id).value else {
        return None;
    };
    let text = value.decimal_unlimited();
    Some(text.parse().unwrap_or(if text.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    }))
}

/// py: `semantic/analyzer.py:2170` — map parsed nullability syntax to the initial semantic
/// state.
pub fn _effective_nullability(ast: &Ast, type_expr: Id<TypeExpr>) -> EffectiveNullability {
    match ast.get(type_expr).nullability {
        Nullability::Nullable => EffectiveNullability::Nullable,
        Nullability::NotNull => EffectiveNullability::NonNull,
        Nullability::Implicit => EffectiveNullability::Unknown,
    }
}

/// py: `semantic/analyzer.py:2180` — an unresolved type name at its complete type-expression
/// span.
pub fn _unknown_type_diagnostic(ast: &Ast, type_expr: Id<TypeExpr>) -> Arc<Diagnostic> {
    let name = &ast.get(type_expr).name;
    let message = format!("Unknown type: {name}");
    crate::semantic::expressions::with_type_hint(
        _type_diagnostic(ast, type_expr, "PIE-S2002", Severity::Error, &message),
        name,
    )
}

/// py: `semantic/analyzer.py:2191`
pub fn _invalid_decimal_type_arguments_diagnostic(
    ast: &Ast,
    type_expr: Id<TypeExpr>,
    message: &str,
) -> Arc<Diagnostic> {
    _type_diagnostic(ast, type_expr, "PIE-S2004", Severity::Error, message)
}

/// py: `semantic/analyzer.py:2205`
pub fn _type_diagnostic(
    ast: &Ast,
    type_expr: Id<TypeExpr>,
    code: &str,
    severity: Severity,
    message: &str,
) -> Arc<Diagnostic> {
    Arc::new(py::diagnostic(
        &ast.get(type_expr).span,
        code,
        severity,
        message,
        None,
    ))
}

/// py: `semantic/analyzer.py:2229` — order diagnostics deterministically by source position and
/// code.
pub fn _diagnostic_order(diagnostic: &Arc<Diagnostic>) -> (PyStr, i64, i64, String) {
    let location = &diagnostic.location;
    (
        location.path.clone().unwrap_or_default(),
        location.line,
        location.column,
        diagnostic.code.clone(),
    )
}
