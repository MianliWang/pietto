//! Mirror of `pietto.semantic.window_analysis` (`src/pietto/semantic/window_analysis.py`, 1798 lines; Pietto 191f0eed).
//!
//! Resolving a window specification builds AST nodes (its effective frame bounds, a named use's
//! effective expression), so the analyses take the arena mutably. Python's exact-type
//! `TypeError` checks are Rust's types; a `ValueError` or `AssertionError` nobody catches is a
//! panic with its text, as is a failure of a constructor Python runs here (its own uncaught
//! `ValueError`).
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, Id, NameExpr, NameOrDotted, SelectItem, TypeExpr, WindowExpr,
    WindowUseKind,
};
use pietto_ast::window_identity::WindowFunctionIdentity;
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::PyInt;

use crate::_builtin_shadows::ShadowScope;
use crate::py::{
    AggregateWindowComputationOrWindowComputationUnsupported as AggregateOutcome,
    ComposedNamedWindowUseOrNamedWindowUseResolutionFailure as ComposedOrFailure,
    FrameValueWindowComputationOrWindowComputationUnsupported as FrameValueOutcome,
    NameExprOrDottedNameExpr as FieldExpr,
    NamedWindowOccurrenceOrWindowUseOccurrence as IssueOwner,
    NamedWindowResolutionFailureOrNamedWindowUseResolutionFailure as ResolutionFailure,
    NavigationWindowComputationOrWindowComputationUnsupported as NavigationOutcome,
    ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as NamespaceOrFailure,
    TableDefOrQueryDef, ValidatedFrameOrValidatedFrameNotApplicable as ValidatedFrameEvidence,
    ValidatedWindowSpecificationOrWindowSpecificationValidationFailureEtcc2b734 as ValidationOutcome,
    WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as ComputationOutcome,
    WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as ExpressionOutcome,
};
use crate::semantic::aggregates::{
    branch_values, child_expressions, contains_semantic_aggregate,
    deferred_argument_expression_diagnostic, has_unknown_field_reference,
    is_supported_semantic_aggregate_arity, nested_aggregate_diagnostic, nested_semantic_aggregate,
    semantic_aggregate_call_name,
};
use crate::semantic::expressions::{
    _aggregate_value_type, _call_argument_types, _canonical_resolved_type, _reads_erroneous_let,
    _reads_only_null, Infer, Lets, ValueTypes as TypedValues, order_output_ambiguity_diagnostic,
};
use crate::semantic::generic_compatibility::{
    ConcreteTypeExpression, GenericSignature, LogicalTypeIdentity, SignatureBindingResult,
    SignatureParameter, TypeExpression, bind_signature,
};
use crate::semantic::model::{
    EffectiveNullability, ResolvedType, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::nullability_formulas::{
    NonNullFormula, NullabilityEvaluationContext, NullabilityEvaluationResult, NullabilityFormula,
    SignatureResultFormula, evaluate_signature_result_nullability,
};
use crate::semantic::typed_places;
use crate::semantic::window_input_analysis::{
    DerivedRelation, WindowInputScope, WindowInputScopeKind, build_window_input_scope,
    computed_key_let_names, computed_let_names, is_key_value,
};
use crate::semantic::window_navigation_analysis::{
    _frame_value_semantic_fact_from_computation, _is_count_parameter,
    _navigation_semantic_fact_from_computation, analyze_frame_value_computation_arguments,
    analyze_navigation_computation_arguments, builtin_identity, computation_unsupported,
    frame_value_function, int_literal, navigation_direction,
    navigation_window_function_frame_policy, resolve_window_function_modifiers,
    window_function_modifier_error,
};
use crate::semantic::window_order_analysis::bind_window_order_fields;
use crate::semantic::window_partition_analysis::bind_window_partition_fields;
use crate::semantic::window_semantics::{
    _effective_named_window_expression, AggregateWindowAnalysis, AggregateWindowComputation,
    ComposedNamedWindowUse, DistributionWindowPolicy, DistributionWindowSemanticFact,
    NamedWindowResolutionIssue, NamedWindowResolutionIssueKind, RankingAdvancePolicy,
    RankingWindowSemanticFact, ResolvedNamedWindowNamespace, ResolvedNamedWindowUse,
    WindowComputationAnalysis, WindowComputationUnsupported, WindowExpressionAnalysis,
    WindowExpressionSemanticFact, WindowExpressionStage, WindowExpressionUnsupported,
    WindowFunctionFramePolicy, WindowFunctionFramePolicyKind, WindowOccurrenceIdentity,
    WindowOrderBindingFact, WindowPartitionBindingFact, WindowResultAvailability,
    WindowResultAvailabilityKind, WindowValidationIssueKind,
    authored_window_specification_from_ast, checked, compose_named_window_use,
    resolve_authored_window_specification, resolve_composed_named_window_use,
    resolve_named_window_namespace, validate_resolved_window_specification,
};
use crate::semantic::window_stages::windows_in;

type TypeExpansions = IndexMap<Id<TypeExpr>, Arc<ResolvedType>>;
type ValueTypes = IndexMap<Expr, Arc<ValueType>>;
type BareValueTypes = IndexMap<String, Arc<ValueType>>;
type LetMap = IndexMap<String, Expr>;

/// The input preparation hook: it sees the arena, the effective expression of an admitted
/// shape, and the kernel's `value_types` (Python's callback fills the caller's dict the kernel
/// then reads; here the kernel hands its map over, so nothing is aliased).
pub type PrepareInputs<'a> = dyn FnMut(&Ast, Id<WindowExpr>, &mut ValueTypes) + 'a;

static EMPTY_LETS: LazyLock<LetMap> = LazyLock::new(IndexMap::new);

/// `let_expressions or {}`.
fn lets_or_empty(lets: Option<Lets<'_>>) -> &LetMap {
    lets.map_or(&*EMPTY_LETS, Lets::map)
}

fn int_type_expression(identity: &Arc<LogicalTypeIdentity>) -> TypeExpression {
    TypeExpression::ConcreteTypeExpression(Arc::new(ConcreteTypeExpression {
        logical_type: Arc::clone(identity),
    }))
}

fn concrete_signature(
    parameters: Vec<Arc<SignatureParameter>>,
    result: &Arc<LogicalTypeIdentity>,
) -> Arc<GenericSignature> {
    GenericSignature::new(Vec::new(), parameters, int_type_expression(result))
        .expect("a module signature is valid")
}

fn non_null_formula(signature: &Arc<GenericSignature>) -> Arc<SignatureResultFormula> {
    SignatureResultFormula::new(
        Arc::clone(signature),
        NullabilityFormula::NonNullFormula(Arc::new(NonNullFormula::new())),
    )
    .expect("a module result formula is valid")
}

/// py: `semantic/window_analysis.py:133`
pub static _RANKING_RESULT_IDENTITY: LazyLock<Arc<LogicalTypeIdentity>> = LazyLock::new(|| {
    LogicalTypeIdentity::new("Int", TypeKind::Builtin).expect("Int is an identifier")
});

/// py: `semantic/window_analysis.py:137`
pub static _RANKING_SIGNATURE: LazyLock<Arc<GenericSignature>> =
    LazyLock::new(|| concrete_signature(Vec::new(), &_RANKING_RESULT_IDENTITY));

/// py: `semantic/window_analysis.py:142`
pub static _RANKING_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> =
    LazyLock::new(|| non_null_formula(&_RANKING_SIGNATURE));

/// py: `semantic/window_analysis.py:146`
pub use crate::semantic::window_analysis::_RANKING_RESULT_IDENTITY as _ROW_NUMBER_RESULT_IDENTITY;

/// py: `semantic/window_analysis.py:147`
pub use crate::semantic::window_analysis::_RANKING_SIGNATURE as _ROW_NUMBER_SIGNATURE;

/// py: `semantic/window_analysis.py:148`
pub use crate::semantic::window_analysis::_RANKING_RESULT_FORMULA as _ROW_NUMBER_RESULT_FORMULA;

/// py: `semantic/window_analysis.py:150`
pub static _DISTRIBUTION_FLOAT_RESULT_IDENTITY: LazyLock<Arc<LogicalTypeIdentity>> =
    LazyLock::new(|| {
        LogicalTypeIdentity::new("Float", TypeKind::Builtin).expect("Float is an identifier")
    });

/// py: `semantic/window_analysis.py:154`
pub use crate::semantic::window_analysis::_RANKING_RESULT_IDENTITY as _DISTRIBUTION_INT_RESULT_IDENTITY;

/// py: `semantic/window_analysis.py:155`
pub static _PERCENT_RANK_SIGNATURE: LazyLock<Arc<GenericSignature>> =
    LazyLock::new(|| concrete_signature(Vec::new(), &_DISTRIBUTION_FLOAT_RESULT_IDENTITY));

/// py: `semantic/window_analysis.py:162`
pub static _PERCENT_RANK_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> =
    LazyLock::new(|| non_null_formula(&_PERCENT_RANK_SIGNATURE));

/// py: `semantic/window_analysis.py:166`
pub static _CUME_DIST_SIGNATURE: LazyLock<Arc<GenericSignature>> =
    LazyLock::new(|| concrete_signature(Vec::new(), &_DISTRIBUTION_FLOAT_RESULT_IDENTITY));

/// py: `semantic/window_analysis.py:173`
pub static _CUME_DIST_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> =
    LazyLock::new(|| non_null_formula(&_CUME_DIST_SIGNATURE));

/// py: `semantic/window_analysis.py:177`
pub static _NTILE_SIGNATURE: LazyLock<Arc<GenericSignature>> = LazyLock::new(|| {
    let parameter = SignatureParameter {
        position: 0,
        type_expression: int_type_expression(&_DISTRIBUTION_INT_RESULT_IDENTITY),
        optional: false,
        default: None,
    };
    concrete_signature(
        vec![Arc::new(parameter)],
        &_DISTRIBUTION_INT_RESULT_IDENTITY,
    )
});

/// py: `semantic/window_analysis.py:191`
pub static _NTILE_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> =
    LazyLock::new(|| non_null_formula(&_NTILE_SIGNATURE));

/// py: `semantic/window_analysis.py:196`
pub static _RANKING_POLICIES: LazyLock<Vec<(WindowFunctionIdentity, RankingAdvancePolicy)>> =
    LazyLock::new(|| {
        vec![
            (builtin_identity("row_number"), RankingAdvancePolicy::PerRow),
            (
                builtin_identity("rank"),
                RankingAdvancePolicy::GappedPeerRank,
            ),
            (
                builtin_identity("dense_rank"),
                RankingAdvancePolicy::DensePeerRank,
            ),
        ]
    });

/// One `_DISTRIBUTION_FUNCTIONS` row: identity, policy, signature, result formula.
pub type DistributionDefinition = (
    WindowFunctionIdentity,
    DistributionWindowPolicy,
    Arc<GenericSignature>,
    Arc<SignatureResultFormula>,
);

/// py: `semantic/window_analysis.py:223`
pub static _DISTRIBUTION_FUNCTIONS: LazyLock<Vec<DistributionDefinition>> = LazyLock::new(|| {
    vec![
        (
            builtin_identity("percent_rank"),
            DistributionWindowPolicy::PercentRank,
            Arc::clone(&_PERCENT_RANK_SIGNATURE),
            Arc::clone(&_PERCENT_RANK_RESULT_FORMULA),
        ),
        (
            builtin_identity("cume_dist"),
            DistributionWindowPolicy::CumulativeDistribution,
            Arc::clone(&_CUME_DIST_SIGNATURE),
            Arc::clone(&_CUME_DIST_RESULT_FORMULA),
        ),
        (
            builtin_identity("ntile"),
            DistributionWindowPolicy::BalancedBuckets,
            Arc::clone(&_NTILE_SIGNATURE),
            Arc::clone(&_NTILE_RESULT_FORMULA),
        ),
    ]
});

/// py: `semantic/window_analysis.py:257`: the exact current builtin metadata policy, or
/// `None` (fail closed) when absent.
pub fn builtin_window_function_frame_policy(
    identity: &WindowFunctionIdentity,
) -> Option<Arc<WindowFunctionFramePolicy>> {
    let policy = |kind| {
        Arc::new(WindowFunctionFramePolicy {
            identity: Arc::new(identity.clone()),
            kind,
        })
    };
    let mut matches: Vec<Arc<WindowFunctionFramePolicy>> = _RANKING_POLICIES
        .iter()
        .map(|(registered, _)| registered)
        .chain(
            _DISTRIBUTION_FUNCTIONS
                .iter()
                .map(|definition| &definition.0),
        )
        .filter(|registered| *registered == identity)
        .map(|_| policy(WindowFunctionFramePolicyKind::FrameInsensitiveExplicitForbidden))
        .collect();
    matches.extend(navigation_window_function_frame_policy(identity));
    if identity.namespace.is_empty() && _WINDOW_AGGREGATE_NAMES.contains(&identity.name.as_str()) {
        matches.push(policy(WindowFunctionFramePolicyKind::FrameSensitive));
    }
    if matches.len() > 1 {
        panic!("ValueError: builtin frame policy identity must be unique");
    }
    matches.pop()
}

/// py: `semantic/window_analysis.py:292`: run the published authored, resolved, and validated
/// frame stages.
pub fn _validate_recognized_window_specification(
    ast: &mut Ast,
    expression: Id<WindowExpr>,
    named_use: Option<&Arc<ResolvedNamedWindowUse>>,
) -> ValidationOutcome {
    let window = ast.get(expression).clone();
    let Some(policy) = builtin_window_function_frame_policy(&window.identity) else {
        panic!("AssertionError: recognized window identity requires frame policy");
    };
    let resolved = match named_use {
        None => {
            let authored = authored_window_specification_from_ast(ast, window.spec);
            resolve_authored_window_specification(
                ast,
                &authored,
                policy.required_frame_applicability(),
            )
            .expect("an authored window specification resolves")
        }
        Some(named_use) => Arc::clone(&named_use.resolved),
    };
    let arguments = ast.get(window.call).arguments.clone();
    validate_resolved_window_specification(
        ast,
        &resolved,
        &Arc::new(window.identity),
        Some(&policy),
        &arguments,
    )
    .expect("a resolved window specification validates")
}

/// py: `semantic/window_analysis.py:363`: analyze one direct selected recognized window
/// expression transiently.
///
/// Without `let_extrema`, as in a single file, a grouped input's `min` and `max` read no `let:`
/// name but a whole one of a type they take, as in its output schema. With
/// `direct_aggregate_arguments`, as in a project, an aggregate window reads only direct fields.
pub fn analyze_window_expression(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    item: Id<SelectItem>,
    selected_output_ordinal: i64,
    source_id: &pyvalue::PyStr,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut ValueTypes,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    let_value_types: Option<&BareValueTypes>,
    let_expressions: Option<Lets<'_>>,
    named_window_namespace: Option<&Arc<ResolvedNamedWindowNamespace>>,
    type_expansions: Option<&TypeExpansions>,
    let_extrema: bool,
    allow_hidden: bool,
    allow_aggregate_windows: bool,
    direct_aggregate_arguments: bool,
) -> ExpressionOutcome {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("semantic.window_analysis.analyze_window_expression");
    let reported = diagnostics.len();
    let outcome = _analyze_recognized_window_expression(
        ast,
        definition,
        item,
        selected_output_ordinal,
        source_id,
        input_schema,
        field_qualifier,
        value_types,
        diagnostics,
        let_value_types,
        let_expressions,
        named_window_namespace,
        type_expansions,
        let_extrema,
        allow_hidden,
        allow_aggregate_windows,
        direct_aggregate_arguments,
    );
    explain_output_names(ast, definition, item, &mut diagnostics[reported..]);
    outcome
}

/// A window over a query's rows reads its fields and `let` names: the PIE-S2102 for a SELECT output
/// there says so, and names the word that the window can read.
fn explain_output_names(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    item: Id<SelectItem>,
    diagnostics: &mut [Arc<Diagnostic>],
) {
    let (group_by, items, lets) = match definition {
        TableDefOrQueryDef::TableDef(id) => {
            let node = ast.get(*id);
            (node.group_by_clause, &node.select_items, node.let_clause)
        }
        TableDefOrQueryDef::QueryDef(id) => {
            let node = ast.get(*id);
            (node.group_by_clause, &node.select_items, node.let_clause)
        }
    };
    if group_by.is_some() {
        return;
    }
    for diagnostic in diagnostics {
        let Some(name) = (diagnostic.message.as_str())
            .filter(|_| diagnostic.code == "PIE-S2102")
            .and_then(|message| message.strip_prefix("Unknown field: "))
        else {
            continue;
        };
        // The window names a refused `let`, whose own error is the one to repair.
        if (lets.iter().flat_map(|id| &ast.get(*id).bindings)).any(|id| ast.get(*id).name == name) {
            continue;
        }
        let output = items
            .iter()
            .find(|output| **output != item && ast.get(**output).alias.as_deref() == Some(name));
        let Some(output) = output else {
            continue;
        };
        let read = match ast.get(*output).expression {
            Expr::NameExpr(id) => format!("write `{}`", ast.get(id).name),
            Expr::DottedNameExpr(id) => format!("write `{}`", ast.get(id).parts.join(".")),
            // A `let` holds no window.
            value if !windows_in(ast, value.raw()).is_empty() => {
                format!("read `{name}` in a query that reads this one with `from`")
            }
            _ => format!("give its value to a `let {name} = ...` and select `{name}`"),
        };
        let hint = format!(
            "{name} is a SELECT output, and a window over the rows reads fields and `let` names: \
             {read}"
        );
        *diagnostic = Arc::new(Diagnostic {
            message: pyvalue::pycat!(diagnostic.message, "; ", hint),
            suggestion: Some(pyvalue::PyStr::from(hint)),
            ..(**diagnostic).clone()
        });
    }
}

/// py: `semantic/window_analysis.py:410`: each bare name the window reads, in source order.
pub fn _window_name_reads(
    ast: &Ast,
    expression: Id<WindowExpr>,
    named_composition: Option<&Arc<ComposedNamedWindowUse>>,
) -> Vec<Id<NameExpr>> {
    let window = ast.get(expression);
    let (partition_by, order_by) = match named_composition {
        None => {
            let spec = ast.get(window.spec);
            (&spec.partition_by, &spec.order_by)
        }
        Some(composition) => (&composition.partition_by, &composition.order_by),
    };
    let mut pending: Vec<Expr> = ast
        .get(window.call)
        .arguments
        .iter()
        .copied()
        .chain(partition_by.iter().copied())
        .chain(order_by.iter().map(|item| ast.get(*item).expression))
        .collect();
    pending.reverse();
    let mut found = Vec::new();
    while let Some(node) = pending.pop() {
        if let Expr::NameExpr(name) = node {
            found.push(name);
        } else {
            pending.extend(child_expressions(ast, node).into_iter().rev());
        }
    }
    found
}

/// The refusal of each name in the window that an output and an input field of `scope` share.
#[must_use]
pub fn ambiguous_reads(
    ast: &Ast,
    scope: &WindowInputScope,
    expression: Id<WindowExpr>,
    named_composition: Option<&Arc<ComposedNamedWindowUse>>,
) -> Vec<Arc<Diagnostic>> {
    if scope.ambiguous_names.is_empty() {
        return Vec::new();
    }
    _window_name_reads(ast, expression, named_composition)
        .into_iter()
        .filter_map(|node| {
            let name = &ast.get(node).name;
            let (_, qualified) = scope
                .ambiguous_names
                .iter()
                .find(|(item, _)| item == name)?;
            Some(order_output_ambiguity_diagnostic(
                ast, node, qualified, false,
            ))
        })
        .collect()
}

/// py: `semantic/window_analysis.py:435`
pub const _WINDOW_AGGREGATE_NAMES: &[&str] = &["sum", "count", "avg", "min", "max"];

/// py: `semantic/window_analysis.py:439` (Python's defaults: `code="PIE-S2103"`, `message=None`)
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct _WindowComputationAdmissionFailure {
    pub reason: String,
    pub code: Option<String>,
    pub message: Option<String>,
}
impl _WindowComputationAdmissionFailure {
    /// `_WindowComputationAdmissionFailure(reason=reason)`.
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            code: Some("PIE-S2103".to_owned()),
            message: None,
        }
    }

    /// `_WindowComputationAdmissionFailure(reason=reason, code=None)`.
    pub fn silent(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            code: None,
            message: None,
        }
    }
}

/// py: `semantic/window_analysis.py:447`: a QUALIFY window of a query with aggregates and no
/// GROUP BY, in a single file or a project.
pub static _NO_GROUP_HIDDEN_WINDOW: LazyLock<Arc<_WindowComputationAdmissionFailure>> =
    LazyLock::new(|| {
        Arc::new(_WindowComputationAdmissionFailure::new(
            "a query with aggregates and no GROUP BY admits no hidden QUALIFY window",
        ))
    });

/// The fields of a `TableDef | QueryDef` this module reads.
macro_rules! relation_field {
    ($ast:expr, $definition:expr, $field:ident) => {
        match *$definition {
            TableDefOrQueryDef::TableDef(id) => &$ast.get(id).$field,
            TableDefOrQueryDef::QueryDef(id) => &$ast.get(id).$field,
        }
    };
}

fn derived_relation(definition: &TableDefOrQueryDef) -> DerivedRelation {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => DerivedRelation::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => DerivedRelation::QueryDef(id),
    }
}

fn window_call(ast: &Ast, expression: Id<WindowExpr>) -> Id<CallExpr> {
    ast.get(expression).call
}

fn call_arguments(ast: &Ast, expression: Id<WindowExpr>) -> &[Expr] {
    &ast.get(window_call(ast, expression)).arguments
}

fn identity_name(ast: &Ast, expression: Id<WindowExpr>) -> String {
    ast.get(expression).identity.name.clone()
}

/// `WindowExpressionUnsupported(occurrence=o, expression=e, identity=e.identity, reason=r)`.
fn expression_unsupported(
    ast: &Ast,
    occurrence: &Arc<WindowOccurrenceIdentity>,
    expression: Id<WindowExpr>,
    identity: &Arc<WindowFunctionIdentity>,
    reason: &str,
) -> ExpressionOutcome {
    ExpressionOutcome::WindowExpressionUnsupported(
        checked(
            WindowExpressionUnsupported {
                occurrence: Arc::clone(occurrence),
                expression,
                identity: Arc::clone(identity),
                reason: reason.to_owned(),
            },
            |unsupported| unsupported.__post_init__(ast),
        )
        .expect("a window rejection retains its occurrence"),
    )
}

/// py: `semantic/window_analysis.py:452`: keep the selected-output API as a compatibility
/// wrapper.
pub fn _analyze_recognized_window_expression(
    ast: &mut Ast,
    definition: &TableDefOrQueryDef,
    item: Id<SelectItem>,
    selected_output_ordinal: i64,
    source_id: &pyvalue::PyStr,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut ValueTypes,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    let_value_types: Option<&BareValueTypes>,
    let_expressions: Option<Lets<'_>>,
    named_window_namespace: Option<&Arc<ResolvedNamedWindowNamespace>>,
    type_expansions: Option<&TypeExpansions>,
    let_extrema: bool,
    allow_hidden: bool,
    allow_aggregate_windows: bool,
    direct_aggregate_arguments: bool,
) -> ExpressionOutcome {
    let Expr::WindowExpr(source_expression) = ast.get(item).expression else {
        panic!("TypeError: item expression must be an exact WindowExpr");
    };
    let source_identity = Arc::new(ast.get(source_expression).identity.clone());
    let source_name = source_identity.name.clone();
    let occurrence = checked(
        WindowOccurrenceIdentity {
            source_id: source_id.clone(),
            relation_name: relation_field!(ast, definition, name).clone(),
            selected_output_ordinal,
            span: ast.get(source_expression).span.clone(),
        },
        WindowOccurrenceIdentity::__post_init__,
    )
    .expect("a window occurrence identity is valid");
    let source_call = window_call(ast, source_expression);
    if !ast.get(source_call).aggregate_order_by.is_empty() {
        _append_call_diagnostic(
            ast,
            diagnostics,
            source_call,
            "PIE-S2104",
            "Internal ORDER BY is only supported by string_agg",
        );
        return expression_unsupported(
            ast,
            &occurrence,
            source_expression,
            &source_identity,
            "internal aggregate ORDER BY is not supported in a window",
        );
    }
    let mut named_composition: Option<Arc<ComposedNamedWindowUse>> = None;
    if ast.get(source_expression).use_kind != WindowUseKind::Inline {
        let namespace = match named_window_namespace {
            None => resolve_named_window_namespace(ast, definition)
                .expect("a named window namespace resolves or fails typed"),
            Some(namespace) => {
                NamespaceOrFailure::ResolvedNamedWindowNamespace(Arc::clone(namespace))
            }
        };
        let namespace = match namespace {
            NamespaceOrFailure::NamedWindowResolutionFailure(failure) => {
                diagnostics.extend(named_window_resolution_diagnostics(
                    ast,
                    &ResolutionFailure::NamedWindowResolutionFailure(failure),
                ));
                return expression_unsupported(
                    ast,
                    &occurrence,
                    source_expression,
                    &source_identity,
                    "named-window declaration namespace resolution failed",
                );
            }
            NamespaceOrFailure::ResolvedNamedWindowNamespace(namespace) => {
                if namespace.definition != *definition {
                    panic!("ValueError: named window namespace must retain its exact relation");
                }
                namespace
            }
        };
        match compose_named_window_use(ast, &namespace, source_expression, selected_output_ordinal)
            .expect("a named window use composes or fails typed")
        {
            ComposedOrFailure::NamedWindowUseResolutionFailure(failure) => {
                diagnostics.extend(named_window_resolution_diagnostics(
                    ast,
                    &ResolutionFailure::NamedWindowUseResolutionFailure(failure),
                ));
                return expression_unsupported(
                    ast,
                    &occurrence,
                    source_expression,
                    &source_identity,
                    "named-window use resolution failed",
                );
            }
            ComposedOrFailure::ComposedNamedWindowUse(composition) => {
                named_composition = Some(composition);
            }
        }
    }

    let select_items = relation_field!(ast, definition, select_items).clone();
    let selects_aggregate = |ast: &Ast| {
        select_items
            .iter()
            .any(|selected| contains_semantic_aggregate(ast, ast.get(*selected).expression))
    };
    let group_by_clause = *relation_field!(ast, definition, group_by_clause);
    let alias = ast.get(item).alias.clone();
    let mut admission: Option<Arc<_WindowComputationAdmissionFailure>> = None;
    let mut input_scope = None;
    if alias.is_none() && !allow_hidden {
        admission = Some(Arc::new(_WindowComputationAdmissionFailure::new(format!(
            "{source_name} requires a direct selected output alias"
        ))));
    } else if _relation_has_forbidden_window_placement(ast, definition, item) {
        admission = Some(Arc::new(_WindowComputationAdmissionFailure::new(
            "window expression appears outside one direct selected output",
        )));
    } else if let_value_types.is_none()
        && let_expressions.is_none()
        && (group_by_clause.is_some()
            || relation_field!(ast, definition, satisfying_clause).is_some()
            || relation_field!(ast, definition, let_clause).is_some()
            || selects_aggregate(ast))
    {
        admission = Some(Arc::new(_WindowComputationAdmissionFailure::new(
            "relation context requires canonical window input scope facts",
        )));
    } else if group_by_clause.is_none() && selects_aggregate(ast) {
        // A selected window here is the mixed projection PIE-S2312 reports.
        admission = Some(if alias.is_none() && allow_hidden {
            Arc::clone(&_NO_GROUP_HIDDEN_WINDOW)
        } else {
            Arc::new(_WindowComputationAdmissionFailure::silent(format!(
                "no-group aggregate context does not admit {source_name}"
            )))
        });
    } else {
        let scope = build_window_input_scope(
            ast,
            &derived_relation(definition),
            input_schema,
            field_qualifier,
            value_types,
            let_value_types,
            let_expressions.map(Lets::map),
            type_expansions,
            let_extrema,
        );
        if scope.kind == WindowInputScopeKind::GroupedResult && !scope.has_valid_group_aggregate {
            admission = Some(Arc::new(_WindowComputationAdmissionFailure::silent(
                format!("grouped context does not admit {source_name}"),
            )));
        } else {
            let reads = ambiguous_reads(ast, &scope, source_expression, named_composition.as_ref());
            if !reads.is_empty() {
                for diagnostic in reads {
                    // Windows that share a named window read its names once.
                    if !diagnostics.contains(&diagnostic) {
                        diagnostics.push(diagnostic);
                    }
                }
                admission = Some(Arc::new(_WindowComputationAdmissionFailure::silent(
                    "window reads a name an output and an input field share",
                )));
            }
        }
        input_scope = Some(scope);
    }

    // A key may name a computed `let` only over a row that is no JOIN row.
    let key_lets = input_scope
        .as_ref()
        .filter(|scope| scope.kind == WindowInputScopeKind::Row && !scope.row_schema.joined)
        .map(|_| lets_or_empty(let_expressions));
    let scope_bare_value_types = input_scope.as_ref().map(|scope| scope.bare_value_types());
    let row_scope = input_scope
        .as_ref()
        .is_none_or(|scope| scope.kind == WindowInputScopeKind::Row);
    let scope_schema = input_scope.as_ref().map_or_else(
        || Arc::clone(input_schema),
        |scope| Arc::clone(&scope.row_schema),
    );
    let allow_qualified_fields = input_scope
        .as_ref()
        .is_none_or(|scope| scope.allows_qualified_fields);
    let window_bare_value_types = match &scope_bare_value_types {
        None => let_value_types,
        Some(types) => Some(types),
    };
    // Failed inline keys already report at their own expression. Never ask
    // field resolution to diagnose a private binding as a source field.
    if admission.is_none()
        && let Some(lets) = key_lets
        && !lets.is_empty()
        && let Some(types) = window_bare_value_types
        && let Some(name) = _window_name_reads(ast, source_expression, named_composition.as_ref())
            .into_iter()
            .map(|id| &ast.get(id).name)
            .find(|name| {
                name.starts_with(crate::semantic::modern_inputs::INLINE_WINDOW_KEY)
                    && !types.contains_key(*name)
            })
    {
        let reason = "window key type must be concrete";
        let reported = let_expressions
            .and_then(Lets::values)
            .is_some_and(|values| values.erroneous.contains(name));
        admission = Some(Arc::new(if reported {
            _WindowComputationAdmissionFailure::silent(reason)
        } else {
            _WindowComputationAdmissionFailure::new(reason)
        }));
    }
    if semantic_aggregate_call_name(ast, Expr::CallExpr(source_call))
        .is_some_and(|name| _WINDOW_AGGREGATE_NAMES.contains(&name.as_str()))
        && allow_aggregate_windows
    {
        let output_reads = (input_scope.iter().filter(|_| admission.is_none()))
            .flat_map(|scope| scope.qualified_output_reads(ast, source_call, field_qualifier))
            .collect::<Vec<_>>();
        let reads_output = !output_reads.is_empty();
        diagnostics.extend(output_reads);
        let aggregate_analysis = _analyze_aggregate_window_computation(
            ast,
            source_expression,
            &scope_schema,
            field_qualifier,
            value_types,
            diagnostics,
            if row_scope {
                let_value_types
            } else {
                window_bare_value_types
            },
            if row_scope { let_expressions } else { None },
            allow_qualified_fields,
            window_bare_value_types,
            named_composition.as_ref(),
            type_expansions,
            admission.as_ref(),
            direct_aggregate_arguments,
            None,
            None,
            key_lets,
            &BTreeSet::new(),
        );
        return match aggregate_analysis {
            AggregateOutcome::WindowComputationUnsupported(refused) => expression_unsupported(
                ast,
                &occurrence,
                refused.expression,
                &refused.identity,
                &refused.reason,
            ),
            AggregateOutcome::AggregateWindowComputation(_) if reads_output => {
                expression_unsupported(
                    ast,
                    &occurrence,
                    source_expression,
                    &source_identity,
                    "window argument names an output as a field",
                )
            }
            AggregateOutcome::AggregateWindowComputation(computation) => {
                ExpressionOutcome::AggregateWindowAnalysis(_aggregate_window_analysis(
                    ast,
                    &occurrence,
                    &computation,
                ))
            }
        };
    }

    let computed = computed_let_names(ast, lets_or_empty(let_expressions));
    let computation = analyze_window_computation(
        ast,
        source_expression,
        Some(&scope_schema),
        field_qualifier,
        value_types,
        diagnostics,
        window_bare_value_types,
        allow_qualified_fields,
        named_composition.as_ref(),
        admission.as_ref(),
        None,
        type_expansions,
        &computed,
        key_lets,
        allow_aggregate_windows,
        None,
        None,
        &BTreeSet::new(),
    );
    match computation {
        ComputationOutcome::WindowComputationUnsupported(refused) => expression_unsupported(
            ast,
            &occurrence,
            refused.expression,
            &refused.identity,
            &refused.reason,
        ),
        ComputationOutcome::WindowComputationAnalysis(computation) => {
            ExpressionOutcome::WindowExpressionAnalysis(
                _window_expression_analysis_from_computation(ast, &occurrence, &computation),
            )
        }
        ComputationOutcome::AggregateWindowComputation(_) => {
            panic!("AssertionError: a selected aggregate window is analyzed above")
        }
    }
}

/// The occurrence's common semantic fact for one computation's result.
fn occurrence_fact(
    ast: &Ast,
    occurrence: &Arc<WindowOccurrenceIdentity>,
    expression: Id<WindowExpr>,
    result: &Arc<WindowResultAvailability>,
) -> Arc<WindowExpressionSemanticFact> {
    checked(
        WindowExpressionSemanticFact {
            occurrence: Arc::clone(occurrence),
            expression,
            identity: Arc::new(ast.get(expression).identity.clone()),
            result: Arc::clone(result),
            stage: WindowExpressionStage::Window,
        },
        |fact| fact.__post_init__(ast),
    )
    .expect("a window semantic fact retains its occurrence")
}

fn partition_binding_fact(
    ast: &Ast,
    fact: &Arc<WindowExpressionSemanticFact>,
    bindings: &[Arc<crate::semantic::window_semantics::WindowPartitionFieldBinding>],
) -> Arc<WindowPartitionBindingFact> {
    checked(
        WindowPartitionBindingFact {
            semantic_fact: Arc::clone(fact),
            bindings: bindings.to_vec(),
        },
        |binding| binding.__post_init__(ast),
    )
    .expect("a partition binding fact retains its occurrence")
}

fn order_binding_fact(
    ast: &Ast,
    fact: &Arc<WindowExpressionSemanticFact>,
    bindings: &[Arc<crate::semantic::window_semantics::WindowOrderFieldBinding>],
) -> Arc<WindowOrderBindingFact> {
    checked(
        WindowOrderBindingFact {
            semantic_fact: Arc::clone(fact),
            bindings: bindings.to_vec(),
        },
        |binding| binding.__post_init__(ast),
    )
    .expect("an order binding fact retains its occurrence")
}

/// py: `semantic/window_analysis.py:712`: one selected occurrence of an occurrence-neutral
/// aggregate window.
pub fn _aggregate_window_analysis(
    ast: &Ast,
    occurrence: &Arc<WindowOccurrenceIdentity>,
    computation: &Arc<AggregateWindowComputation>,
) -> Arc<AggregateWindowAnalysis> {
    let fact = occurrence_fact(ast, occurrence, computation.expression, &computation.result);
    checked(
        AggregateWindowAnalysis {
            semantic_fact: Arc::clone(&fact),
            partition_binding_fact: partition_binding_fact(
                ast,
                &fact,
                &computation.partition_bindings,
            ),
            order_binding_fact: (!computation.order_bindings.is_empty())
                .then(|| order_binding_fact(ast, &fact, &computation.order_bindings)),
            validated_specification: Arc::clone(&computation.validated_specification),
            argument_types: computation.argument_types.clone(),
            resolved_named_use: computation.resolved_named_use.clone(),
        },
        |analysis| analysis.__post_init__(ast),
    )
    .expect("an aggregate window analysis retains its computation")
}

/// The field references of keys `_direct_field` admitted.
fn field_exprs(keys: &[Expr]) -> Vec<FieldExpr> {
    keys.iter()
        .map(|key| match *key {
            Expr::NameExpr(id) => FieldExpr::NameExpr(id),
            Expr::DottedNameExpr(id) => FieldExpr::DottedNameExpr(id),
            _ => unreachable!("a direct field is a NameExpr or DottedNameExpr"),
        })
        .collect()
}

/// py: `semantic/window_analysis.py:741`: admit one aggregate using the ordinary aggregate
/// signature contract.
///
/// `computed` names the `let:` bindings whose value is no field, when no `let_expressions` give
/// them; `prepare_inputs` sees the effective expression of an admitted shape, as
/// `analyze_window_computation` does; `key_lets` and `erroneous_lets` as for
/// `analyze_window_computation`.
pub fn _analyze_aggregate_window_computation(
    ast: &mut Ast,
    expression: Id<WindowExpr>,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut ValueTypes,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    aggregate_bare_value_types: Option<&BareValueTypes>,
    let_expressions: Option<Lets<'_>>,
    allow_qualified_fields: bool,
    window_bare_value_types: Option<&BareValueTypes>,
    named_composition: Option<&Arc<ComposedNamedWindowUse>>,
    type_expansions: Option<&TypeExpansions>,
    admission_failure: Option<&Arc<_WindowComputationAdmissionFailure>>,
    direct_arguments: bool,
    computed: Option<&BTreeSet<String>>,
    prepare_inputs: Option<&mut PrepareInputs<'_>>,
    key_lets: Option<&LetMap>,
    erroneous_lets: &BTreeSet<String>,
) -> AggregateOutcome {
    let refuse = |refused: Arc<WindowComputationUnsupported>| {
        AggregateOutcome::WindowComputationUnsupported(refused)
    };
    let mut expression = expression;
    let call = window_call(ast, expression);
    let name = semantic_aggregate_call_name(ast, Expr::CallExpr(call)).unwrap_or_default();
    if !ast.get(call).aggregate_order_by.is_empty() {
        return refuse(_unsupported_computation(
            ast,
            expression,
            "internal aggregate ORDER BY is not supported in a window",
            diagnostics,
            "PIE-S2104",
            Some("Internal ORDER BY is only supported by string_agg"),
        ));
    }
    if name == "string_agg" {
        return refuse(_unsupported_computation(
            ast,
            expression,
            "string_agg is not supported as a window function",
            diagnostics,
            "PIE-S2104",
            Some("Invalid window function string_agg"),
        ));
    }
    assert!(
        _WINDOW_AGGREGATE_NAMES.contains(&name.as_str()),
        "AssertionError: an aggregate window is one of the window aggregates"
    );
    if let Some(failure) = admission_failure {
        return refuse(match &failure.code {
            Some(code) => _unsupported_computation(
                ast,
                expression,
                &failure.reason,
                diagnostics,
                code,
                failure.message.as_deref(),
            ),
            None => computation_unsupported(ast, expression, &failure.reason),
        });
    }
    let arity = i64::try_from(call_arguments(ast, expression).len()).expect("an arity fits i64");
    if !is_supported_semantic_aggregate_arity(&name, arity) {
        return refuse(_unsupported_computation(
            ast,
            expression,
            &format!("{name} has unsupported argument arity"),
            diagnostics,
            "PIE-S2104",
            Some(&format!("Invalid arguments for function {name}")),
        ));
    }
    let mut resolved_named_use: Option<Arc<ResolvedNamedWindowUse>> = None;
    if let Some(composition) = named_composition {
        let identity = Arc::new(ast.get(expression).identity.clone());
        let policy = builtin_window_function_frame_policy(&identity)
            .expect("a window aggregate has a frame policy");
        let resolved = resolve_composed_named_window_use(ast, composition, &identity, &policy)
            .expect("a composed named window use resolves");
        expression = _effective_named_window_expression(ast, &resolved)
            .expect("a named window use has an effective expression");
        resolved_named_use = Some(resolved);
    }
    let call = window_call(ast, expression);
    if let Some(modifier_error) = window_function_modifier_error(ast, expression) {
        return refuse(_unsupported_computation(
            ast,
            expression,
            &modifier_error,
            diagnostics,
            "PIE-S2104",
            Some(&format!(
                "Invalid modifiers for function {name}: {modifier_error}"
            )),
        ));
    }
    // A `let:` name whose value is no field is no direct field either.
    let computed = match computed {
        Some(computed) => computed.clone(),
        None => computed_let_names(ast, lets_or_empty(let_expressions)),
    };
    if let Some(prepare_inputs) = prepare_inputs {
        prepare_inputs(ast, expression, value_types);
    }
    // The ordinary aggregate argument rules hold in a window too.
    if let Some(nested) = nested_semantic_aggregate(ast, Expr::CallExpr(call)) {
        diagnostics.push(nested_aggregate_diagnostic(ast, nested));
        return refuse(computation_unsupported(
            ast,
            expression,
            &format!("{name} argument nests an aggregate"),
        ));
    }
    let lets = lets_or_empty(let_expressions);
    let argument_diagnostic_count = diagnostics.len();
    let shadows = ShadowScope::current();
    let cx = Infer {
        field_qualifier: Some(field_qualifier),
        allow_aggregate_projection: true,
        bare_value_types: aggregate_bare_value_types,
        bare_value_expressions: let_expressions,
        suppressed_unknown_names: (!erroneous_lets.is_empty()).then_some(erroneous_lets),
        type_expansions,
        ..Infer::new(&shadows, input_schema, true)
    };
    let mut types = TypedValues::from_items(std::mem::take(value_types));
    let (argument_types, _) = _call_argument_types(ast, call, &cx, &mut types, diagnostics);
    *value_types = types.items;
    let result_type = if argument_types
        .iter()
        .any(|item| item.kind == ValueTypeKind::Unknown)
    {
        let argument = ast.get(call).arguments.first().copied();
        let explained = diagnostics.len() > argument_diagnostic_count
            || _reads_erroneous_let(
                ast,
                Expr::CallExpr(call),
                input_schema,
                lets,
                &let_expressions
                    .and_then(Lets::values)
                    .map_or_else(BTreeSet::new, |values| values.erroneous.clone())
                    .union(erroneous_lets)
                    .cloned()
                    .collect(),
            );
        if explained {
            return refuse(computation_unsupported(
                ast,
                expression,
                &format!("{name} argument type is unavailable"),
            ));
        } else if argument.is_some_and(|argument| {
            has_unknown_field_reference(ast, argument, Some(&*value_types))
                && !_reads_only_null(ast, argument, lets)
        }) {
            // As every window over a row or a field of unknown type.
            let reason = if input_schema.is_unknown {
                "window input schema must be concrete".to_owned()
            } else {
                format!("{name} argument type must be concrete")
            };
            return refuse(_unsupported_computation(
                ast,
                expression,
                &reason,
                diagnostics,
                "PIE-S2103",
                None,
            ));
        } else {
            diagnostics.push(deferred_argument_expression_diagnostic(
                ast,
                call,
                crate::semantic::aggregates::RefusedArgument::Untyped(
                    Some(&*value_types),
                    type_expansions,
                ),
                Some(lets),
                false,
            ));
            return refuse(computation_unsupported(
                ast,
                expression,
                &format!("{name} argument is no admitted aggregate argument"),
            ));
        }
    } else {
        let result_type = _aggregate_value_type(
            ast,
            call,
            &argument_types,
            let_expressions.map(Lets::map),
            input_schema,
            type_expansions,
            true,
        );
        // A window reads no conditional, as it is or behind a `let` name.
        let conditional = ast.get(call).arguments.iter().any(|argument| {
            let bound = |value| match value {
                Expr::NameExpr(id) => lets.get(&ast.get(id).name).copied(),
                _ => None,
            };
            branch_values(ast, *argument, bound).is_some()
        });
        // A window counts a value of a built-in type only, not a shape's.
        if conditional
            || argument_types.iter().any(|item| {
                _canonical_resolved_type(ast, item, type_expansions)
                    .is_some_and(|canonical| canonical.kind == TypeKind::Shape)
            })
        {
            None
        } else {
            result_type
        }
    };
    let Some(result_type) = result_type else {
        return refuse(_unsupported_computation(
            ast,
            expression,
            &format!("{name} has unsupported result contract"),
            diagnostics,
            "PIE-S2104",
            Some(&format!("Invalid arguments for function {name}")),
        ));
    };
    let around = typed_places::Around {
        types: value_types,
        expansions: type_expansions,
        lets: None,
    };
    typed_places::keep(ast, Expr::WindowExpr(expression), &result_type, &around);
    // A project's window reads each argument as one input column, once the
    // ordinary aggregate argument rules admit it.
    if direct_arguments
        && !ast
            .get(call)
            .arguments
            .iter()
            .all(|argument| _direct_field(ast, *argument, &computed))
    {
        return refuse(_unsupported_computation(
            ast,
            expression,
            &format!("{name} argument must be a direct field in a project"),
            diagnostics,
            "PIE-S2103",
            None,
        ));
    }
    let spec = ast.get(ast.get(expression).spec).clone();
    // A key may name a computed `let` value where `key_lets` admit it; an
    // argument may not.
    let computed_keys: BTreeSet<String> = match key_lets {
        None => computed.clone(),
        Some(key_lets) => computed
            .difference(&computed_key_let_names(ast, key_lets))
            .cloned()
            .collect(),
    };
    for &item in &spec.partition_by {
        if !_direct_field(ast, item, &computed_keys) {
            return refuse(_refused_key(
                ast,
                expression,
                "partition",
                Some(item),
                key_lets,
                diagnostics,
            ));
        }
    }
    let binding_diagnostic_count = diagnostics.len();
    let Some(partition_bindings) = bind_window_partition_fields(
        ast,
        &field_exprs(&spec.partition_by),
        input_schema,
        field_qualifier,
        value_types,
        diagnostics,
        window_bare_value_types,
        allow_qualified_fields,
    )
    .expect("direct partition fields bind or fail typed") else {
        return refuse(_unbound_window_field(
            ast,
            expression,
            "window partition field type must be concrete",
            input_schema,
            diagnostics,
            binding_diagnostic_count,
        ));
    };
    let mut order_bindings = Vec::new();
    if !spec.order_by.is_empty() {
        for &item in &spec.order_by {
            let key = ast.get(item).expression;
            if !_direct_field(ast, key, &computed_keys) {
                return refuse(_refused_key(
                    ast,
                    expression,
                    "order",
                    Some(key),
                    key_lets,
                    diagnostics,
                ));
            }
        }
        let binding_diagnostic_count = diagnostics.len();
        let Some(bindings) = bind_window_order_fields(
            ast,
            &spec.order_by,
            input_schema,
            field_qualifier,
            value_types,
            diagnostics,
            window_bare_value_types,
            allow_qualified_fields,
        )
        .expect("direct order fields bind or fail typed") else {
            return refuse(_unbound_window_field(
                ast,
                expression,
                "window order field type must be concrete",
                input_schema,
                diagnostics,
                binding_diagnostic_count,
            ));
        };
        order_bindings = bindings;
    }
    let validation =
        _validate_recognized_window_specification(ast, expression, resolved_named_use.as_ref());
    let ValidationOutcome::ValidatedWindowSpecification(validation) = validation else {
        return refuse(_unsupported_computation(
            ast,
            expression,
            "window frame validation failed",
            diagnostics,
            "PIE-S2104",
            Some(&format!("Invalid window frame for function {name}")),
        ));
    };
    assert!(
        matches!(validation.frame, ValidatedFrameEvidence::ValidatedFrame(_)),
        "AssertionError: an aggregate window's frame applies"
    );
    let result = checked(
        WindowResultAvailability {
            kind: WindowResultAvailabilityKind::Concrete,
            value_type: Some(result_type),
            reason: None,
        },
        WindowResultAvailability::__post_init__,
    )
    .expect("an aggregate window result is concrete");
    AggregateOutcome::AggregateWindowComputation(
        checked(
            AggregateWindowComputation {
                expression,
                result,
                partition_bindings,
                order_bindings,
                validated_specification: validation,
                argument_types,
                resolved_named_use,
            },
            |computation| computation.__post_init__(ast),
        )
        .expect("an aggregate window computation retains its semantics"),
    )
}

/// py: `semantic/window_analysis.py:1021`: analyze one window computation without
/// selected-output identity.
///
/// A PARTITION BY or ORDER BY name in `computed_let_names` (the `let:` names whose value is not
/// a field reference) is no direct field, as its value written in its place is not, unless
/// `key_lets` (the `let:` values of a scope whose keys may name a computed `let`, a ROW scope
/// that binds them and is no JOIN row) admit it (`computed_key_let_names`). Only where
/// aggregate windows are admitted (`aggregate_windows_admitted`) is an aggregate window
/// analyzed, as a project's hidden or joined window, reading direct fields only; and only where
/// this relation context admits windows (no `admission_failure`) does a refused aggregate
/// window name the admitted ones. An aggregate window's argument that reads a name in
/// `erroneous_lets` (`let:` bindings that are no value and that no `let_expressions` give, a
/// project JOIN relation's refused ones) is refused without an error of its own, as a read of an
/// erroneous binding is.
pub fn analyze_window_computation(
    ast: &mut Ast,
    expression: Id<WindowExpr>,
    input_schema: Option<&Arc<RowSchema>>,
    field_qualifier: &str,
    value_types: &mut ValueTypes,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    bare_value_types: Option<&BareValueTypes>,
    allow_qualified_fields: bool,
    named_composition: Option<&Arc<ComposedNamedWindowUse>>,
    admission_failure: Option<&Arc<_WindowComputationAdmissionFailure>>,
    prepare_inputs: Option<&mut PrepareInputs<'_>>,
    type_expansions: Option<&TypeExpansions>,
    computed_let_names: &BTreeSet<String>,
    key_lets: Option<&LetMap>,
    aggregate_windows_admitted: bool,
    let_value_types: Option<&BareValueTypes>,
    let_expressions: Option<Lets<'_>>,
    erroneous_lets: &BTreeSet<String>,
) -> ComputationOutcome {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("semantic.window_analysis.analyze_window_computation");
    let refuse = |refused: Arc<WindowComputationUnsupported>| {
        ComputationOutcome::WindowComputationUnsupported(refused)
    };
    if named_composition.is_some_and(|composition| composition.expression != expression) {
        panic!("ValueError: named computation must retain its exact composition");
    }
    let empty_schema = || {
        Arc::new(RowSchema {
            fields: IndexMap::new(),
            is_unknown: false,
            joined: false,
        })
    };
    let source_call = window_call(ast, expression);
    let aggregate_name = semantic_aggregate_call_name(ast, Expr::CallExpr(source_call));
    if aggregate_windows_admitted
        && aggregate_name
            .as_deref()
            .is_some_and(|name| _WINDOW_AGGREGATE_NAMES.contains(&name))
    {
        let schema = input_schema.map_or_else(empty_schema, Arc::clone);
        return match _analyze_aggregate_window_computation(
            ast,
            expression,
            &schema,
            field_qualifier,
            value_types,
            diagnostics,
            // A ROW scope's `let:` types and values, as for a selected window.
            let_value_types.or(bare_value_types),
            let_expressions,
            allow_qualified_fields,
            bare_value_types,
            named_composition,
            type_expansions,
            admission_failure,
            true,
            Some(computed_let_names),
            prepare_inputs,
            key_lets,
            erroneous_lets,
        ) {
            AggregateOutcome::AggregateWindowComputation(computation) => {
                ComputationOutcome::AggregateWindowComputation(computation)
            }
            AggregateOutcome::WindowComputationUnsupported(refused) => refuse(refused),
        };
    }

    let advance_policy = _ranking_policy(ast, expression);
    let distribution_definition = _distribution_definition(ast, expression);
    let navigation = navigation_direction(ast, expression);
    let frame_value = frame_value_function(ast, expression);
    if advance_policy.is_none()
        && distribution_definition.is_none()
        && navigation.is_none()
        && frame_value.is_none()
    {
        let message = match &aggregate_name {
            None => format!(
                "Unknown function: {}",
                _source_function_name(ast, source_call)
            ),
            Some(aggregate_name) => format!(
                "Aggregate window functions are not implemented: {aggregate_name}{}",
                if aggregate_windows_admitted
                    && admission_failure.is_none()
                    && !_WINDOW_AGGREGATE_NAMES.contains(&aggregate_name.as_str())
                {
                    "; window aggregates are sum, count, avg, min and max"
                } else {
                    ""
                }
            ),
        };
        return refuse(_unsupported_computation(
            ast,
            expression,
            "unsupported window function identity",
            diagnostics,
            "PIE-S2103",
            Some(&message),
        ));
    }

    let function_name = identity_name(ast, expression);
    let modifiers = match resolve_window_function_modifiers(ast, expression) {
        Ok(modifiers) => modifiers,
        Err(error) => {
            return refuse(_unsupported_computation(
                ast,
                expression,
                &error.message,
                diagnostics,
                "PIE-S2104",
                Some(&format!(
                    "Invalid modifiers for function {function_name}: {}",
                    error.message
                )),
            ));
        }
    };

    let (signature, result_formula, distribution_policy) =
        if navigation.is_some() || frame_value.is_some() {
            (None, None, None)
        } else if advance_policy.is_some() {
            (
                Some(Arc::clone(&_RANKING_SIGNATURE)),
                Some(Arc::clone(&_RANKING_RESULT_FORMULA)),
                None,
            )
        } else {
            let (_, policy, signature, formula) = distribution_definition
                .clone()
                .expect("a recognized window is a distribution function");
            (Some(signature), Some(formula), Some(policy))
        };

    let mut expression = expression;
    let mut resolved_named_use: Option<Arc<ResolvedNamedWindowUse>> = None;
    if let Some(composition) = named_composition {
        let identity = Arc::new(ast.get(expression).identity.clone());
        let policy = builtin_window_function_frame_policy(&identity)
            .expect("a recognized window has a frame policy");
        let resolved = resolve_composed_named_window_use(ast, composition, &identity, &policy)
            .expect("a composed named window use resolves");
        if composition.partition_by.is_empty()
            && composition.order_by.is_empty()
            && composition.frame.is_none()
        {
            return refuse(_unsupported_computation(
                ast,
                expression,
                &format!("{function_name} requires at least one window order field"),
                diagnostics,
                "PIE-S2103",
                None,
            ));
        }
        expression = _effective_named_window_expression(ast, &resolved)
            .expect("a named window use has an effective expression");
        resolved_named_use = Some(resolved);
    }

    let actual_arity = call_arguments(ast, expression).len();
    if navigation.is_some() && !(1..=3).contains(&actual_arity) {
        return refuse(_unsupported_computation(
            ast,
            expression,
            &format!("{function_name} requires one through three arguments"),
            diagnostics,
            "PIE-S2104",
            Some(&format!(
                "Invalid arguments for function {function_name}: expected 1 through 3, got \
                 {actual_arity}"
            )),
        ));
    }
    let expected_arity = if frame_value.is_some() {
        if function_name == "nth_value" { 2 } else { 1 }
    } else if navigation.is_none() {
        signature
            .as_ref()
            .expect("a ranking or distribution signature")
            .parameters
            .len()
    } else {
        actual_arity
    };
    if navigation.is_none() && actual_arity != expected_arity {
        return refuse(_unsupported_computation(
            ast,
            expression,
            &format!("{function_name} requires {expected_arity} arguments"),
            diagnostics,
            "PIE-S2104",
            Some(&format!(
                "Invalid arguments for function {function_name}: expected {expected_arity}, got \
                 {actual_arity}"
            )),
        ));
    }
    if let Some(failure) = admission_failure {
        return refuse(match &failure.code {
            None => computation_unsupported(ast, expression, &failure.reason),
            Some(code) => _unsupported_computation(
                ast,
                expression,
                &failure.reason,
                diagnostics,
                code,
                failure.message.as_deref(),
            ),
        });
    }

    if let Some(prepare_inputs) = prepare_inputs {
        prepare_inputs(ast, expression, value_types);
    }
    let semantic_input = input_schema.map_or_else(empty_schema, Arc::clone);
    let no_key_names: BTreeSet<String> = match key_lets {
        None => computed_let_names.clone(),
        Some(key_lets) => computed_let_names
            .difference(&computed_key_let_names(ast, key_lets))
            .cloned()
            .collect(),
    };
    let spec = ast.get(ast.get(expression).spec).clone();
    for &partition_expression in &spec.partition_by {
        if !_direct_field(ast, partition_expression, &no_key_names) {
            return refuse(_refused_key(
                ast,
                expression,
                "partition",
                Some(partition_expression),
                key_lets,
                diagnostics,
            ));
        }
    }
    if !spec.partition_by.is_empty() && semantic_input.is_unknown {
        return refuse(_unsupported_computation(
            ast,
            expression,
            "window input schema must be concrete",
            diagnostics,
            "PIE-S2103",
            None,
        ));
    }

    let diagnostics_before = diagnostics.len();
    let partition_bindings = bind_window_partition_fields(
        ast,
        &field_exprs(&spec.partition_by),
        &semantic_input,
        field_qualifier,
        value_types,
        diagnostics,
        bare_value_types,
        allow_qualified_fields,
    )
    .expect("direct partition fields bind or fail typed");
    let Some(partition_bindings) = partition_bindings else {
        let reason = "window partition field type must be concrete";
        if diagnostics.len() == diagnostics_before {
            return refuse(_unsupported_computation(
                ast,
                expression,
                reason,
                diagnostics,
                "PIE-S2103",
                None,
            ));
        }
        return refuse(computation_unsupported(ast, expression, reason));
    };
    if spec.order_by.is_empty() {
        return refuse(_unsupported_computation(
            ast,
            expression,
            &format!("{function_name} requires at least one window order field"),
            diagnostics,
            "PIE-S2103",
            None,
        ));
    }

    for &order_item in &spec.order_by {
        let key = ast.get(order_item).expression;
        if !_direct_field(ast, key, &no_key_names) {
            return refuse(_refused_key(
                ast,
                expression,
                "order",
                Some(key),
                key_lets,
                diagnostics,
            ));
        }
    }
    if semantic_input.is_unknown {
        return refuse(_unsupported_computation(
            ast,
            expression,
            "window input schema must be concrete",
            diagnostics,
            "PIE-S2103",
            None,
        ));
    }

    let diagnostics_before = diagnostics.len();
    let order_bindings = bind_window_order_fields(
        ast,
        &spec.order_by,
        &semantic_input,
        field_qualifier,
        value_types,
        diagnostics,
        bare_value_types,
        allow_qualified_fields,
    )
    .expect("direct order fields bind or fail typed");
    let Some(order_bindings) = order_bindings else {
        let reason = if spec.order_by.iter().any(|item| {
            ast.get(*item)
                .direction
                .as_deref()
                .is_some_and(|direction| !matches!(direction, "asc" | "desc"))
        }) {
            "window order direction must be omitted, asc, or desc"
        } else {
            "window order field type must be concrete"
        };
        if diagnostics.len() == diagnostics_before {
            return refuse(_unsupported_computation(
                ast,
                expression,
                reason,
                diagnostics,
                "PIE-S2103",
                None,
            ));
        }
        return refuse(computation_unsupported(ast, expression, reason));
    };

    let frame_validation =
        _validate_recognized_window_specification(ast, expression, resolved_named_use.as_ref());
    let frame_validation = match frame_validation {
        ValidationOutcome::WindowSpecificationValidationFailure(failure) => {
            let unit_name = ast
                .get(spec.frame)
                .unit
                .map_or_else(|| "window".to_owned(), |unit| unit.value().to_uppercase());
            let (reason, message) = if failure
                .issues
                .iter()
                .any(|issue| issue.kind == WindowValidationIssueKind::ExplicitFrameForbidden)
            {
                (
                    format!("explicit {unit_name} frame forbidden by function policy"),
                    format!(
                        "Invalid window frame for function {function_name}: explicit \
                         {unit_name} frame is not allowed"
                    ),
                )
            } else {
                (
                    "window frame validation failed".to_owned(),
                    format!("Invalid window frame for function {function_name}"),
                )
            };
            return refuse(_unsupported_computation(
                ast,
                expression,
                &reason,
                diagnostics,
                "PIE-S2104",
                Some(&message),
            ));
        }
        ValidationOutcome::ValidatedWindowSpecification(validated) => validated,
    };

    let analysis = |ast: &Ast,
                    result: Arc<WindowResultAvailability>,
                    ranking_advance_policy,
                    distribution_policy,
                    bucket_count,
                    navigation,
                    frame_value| {
        ComputationOutcome::WindowComputationAnalysis(
            checked(
                WindowComputationAnalysis {
                    expression,
                    result,
                    modifiers: Arc::clone(&modifiers),
                    ranking_advance_policy,
                    distribution_policy,
                    bucket_count,
                    partition_bindings: partition_bindings.clone(),
                    order_bindings: order_bindings.clone(),
                    validated_specification: Arc::clone(&frame_validation),
                    navigation,
                    frame_value,
                    resolved_named_use: resolved_named_use.clone(),
                },
                |analysis| analysis.__post_init__(ast),
            )
            .expect("a window computation analysis retains its semantics"),
        )
    };

    if frame_value.is_some() {
        return match analyze_frame_value_computation_arguments(
            ast,
            expression,
            &semantic_input,
            field_qualifier,
            value_types,
            diagnostics,
            &modifiers,
            bare_value_types,
            allow_qualified_fields,
            type_expansions,
            computed_let_names,
        ) {
            FrameValueOutcome::WindowComputationUnsupported(refused) => refuse(refused),
            FrameValueOutcome::FrameValueWindowComputation(result) => analysis(
                ast,
                Arc::clone(&result.result),
                None,
                None,
                None,
                None,
                Some(result),
            ),
        };
    }

    if navigation.is_some() {
        return match analyze_navigation_computation_arguments(
            ast,
            expression,
            &semantic_input,
            field_qualifier,
            value_types,
            diagnostics,
            &modifiers,
            bare_value_types,
            allow_qualified_fields,
            type_expansions,
            computed_let_names,
        ) {
            NavigationOutcome::WindowComputationUnsupported(refused) => refuse(refused),
            NavigationOutcome::NavigationWindowComputation(result) => analysis(
                ast,
                Arc::clone(&result.result),
                None,
                None,
                None,
                Some(result),
                None,
            ),
        };
    }

    let signature = signature.expect("a ranking or distribution signature");
    let result_formula = result_formula.expect("a ranking or distribution result formula");
    let mut bucket_count: Option<PyInt> = None;
    let mut signature_arguments = Vec::new();
    if distribution_policy == Some(DistributionWindowPolicy::BalancedBuckets) {
        let argument = call_arguments(ast, expression)[0];
        // A query parameter count (Int not null) is fixed only by its binding.
        let counted = _is_count_parameter(ast, argument);
        let literal = int_literal(ast, argument).filter(|value| *value > PyInt::from(0));
        if !counted && literal.is_none() {
            return refuse(_unsupported_computation(
                ast,
                expression,
                "ntile requires one positive integer literal",
                diagnostics,
                "PIE-S2104",
                Some(
                    "Invalid arguments for function ntile: expected one positive integer \
                     literal",
                ),
            ));
        }
        bucket_count = if counted { None } else { literal };
        signature_arguments.push(Some(Arc::clone(&_DISTRIBUTION_INT_RESULT_IDENTITY)));
    }
    let SignatureBindingResult::SignatureMatch(signature_match) =
        bind_signature(&signature, &signature_arguments)
    else {
        panic!("AssertionError: recognized window signature must bind");
    };
    let context = NullabilityEvaluationContext::new(
        vec![EffectiveNullability::NonNull; signature_arguments.len()],
        Vec::new(),
    )
    .expect("a recognized window nullability context is valid");
    let NullabilityEvaluationResult::NullabilityEvaluationMatch(nullability_match) =
        evaluate_signature_result_nullability(&result_formula, &context)
    else {
        panic!("AssertionError: recognized window nullability formula must evaluate");
    };
    let result_type = ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: signature_match.result_type.name.clone(),
            kind: signature_match.result_type.kind,
            definition: None,
        }),
        nullability: nullability_match.value,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    };
    if result_type.nullability != EffectiveNullability::NonNull {
        panic!("AssertionError: recognized window result must be non-null");
    }
    let result = checked(
        WindowResultAvailability {
            kind: WindowResultAvailabilityKind::Concrete,
            value_type: Some(Arc::new(result_type)),
            reason: None,
        },
        WindowResultAvailability::__post_init__,
    )
    .expect("a recognized window result is concrete");
    analysis(
        ast,
        result,
        if distribution_policy == Some(DistributionWindowPolicy::PercentRank) {
            Some(RankingAdvancePolicy::GappedPeerRank)
        } else {
            advance_policy
        },
        distribution_policy,
        bucket_count,
        None,
        None,
    )
}

/// py: `semantic/window_analysis.py:1492`
pub fn _window_expression_analysis_from_computation(
    ast: &Ast,
    occurrence: &Arc<WindowOccurrenceIdentity>,
    computation: &Arc<WindowComputationAnalysis>,
) -> Arc<WindowExpressionAnalysis> {
    let semantic_fact =
        occurrence_fact(ast, occurrence, computation.expression, &computation.result);
    let ranking_fact = computation.ranking_advance_policy.map(|advance_policy| {
        checked(
            RankingWindowSemanticFact {
                semantic_fact: Arc::clone(&semantic_fact),
                advance_policy,
            },
            |fact| fact.__post_init__(ast),
        )
        .expect("a ranking fact retains its occurrence")
    });
    let distribution_fact = computation.distribution_policy.map(|distribution_policy| {
        checked(
            DistributionWindowSemanticFact {
                semantic_fact: Arc::clone(&semantic_fact),
                distribution_policy,
                ranking_fact: ranking_fact.clone(),
                bucket_count: computation.bucket_count.clone(),
            },
            |fact| fact.__post_init__(ast),
        )
        .expect("a distribution fact retains its occurrence")
    });
    let navigation_fact = computation.navigation.as_ref().map(|navigation| {
        _navigation_semantic_fact_from_computation(ast, &semantic_fact, navigation)
    });
    let frame_value_fact = computation.frame_value.as_ref().map(|frame_value| {
        _frame_value_semantic_fact_from_computation(ast, &semantic_fact, frame_value)
    });
    checked(
        WindowExpressionAnalysis {
            semantic_fact: Arc::clone(&semantic_fact),
            ranking_fact,
            distribution_fact,
            partition_binding_fact: partition_binding_fact(
                ast,
                &semantic_fact,
                &computation.partition_bindings,
            ),
            order_binding_fact: order_binding_fact(
                ast,
                &semantic_fact,
                &computation.order_bindings,
            ),
            validated_specification: Arc::clone(&computation.validated_specification),
            navigation_fact,
            frame_value_fact,
            resolved_named_use: computation.resolved_named_use.clone(),
        },
        |analysis| analysis.__post_init__(ast),
    )
    .expect("a window expression analysis retains its computation")
}

/// The window's identity in `table`, when called by its plain registered name.
fn registered<'a, T>(
    ast: &Ast,
    expression: Id<WindowExpr>,
    table: &'a [T],
    identity: impl Fn(&T) -> &WindowFunctionIdentity,
) -> Option<&'a T> {
    let window = ast.get(expression);
    let NameOrDotted::NameExpr(callee) = ast.get(window.call).callee else {
        return None;
    };
    table
        .iter()
        .find(|row| window.identity == *identity(row) && ast.get(callee).name == identity(row).name)
}

/// py: `semantic/window_analysis.py:1555`
pub fn _ranking_policy(ast: &Ast, expression: Id<WindowExpr>) -> Option<RankingAdvancePolicy> {
    registered(ast, expression, &_RANKING_POLICIES, |row| &row.0).map(|row| row.1)
}

/// py: `semantic/window_analysis.py:1565`: reject forbidden placements without reopening the
/// relation context.
pub fn _relation_has_forbidden_window_placement(
    ast: &Ast,
    definition: &TableDefOrQueryDef,
    selected_window_item: Id<SelectItem>,
) -> bool {
    let mut expressions: Vec<Expr> = Vec::new();
    if let Some(clause) = *relation_field!(ast, definition, where_clause) {
        expressions.push(ast.get(clause).expression);
    }
    if let Some(clause) = *relation_field!(ast, definition, group_by_clause) {
        expressions.extend(
            ast.get(clause)
                .items
                .iter()
                .map(|item| match ast.get(*item).key {
                    NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
                    NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
                }),
        );
    }
    if let Some(clause) = *relation_field!(ast, definition, satisfying_clause) {
        expressions.push(ast.get(clause).expression);
    }
    if let Some(clause) = *relation_field!(ast, definition, let_clause) {
        expressions.extend(
            ast.get(clause)
                .bindings
                .iter()
                .map(|binding| ast.get(*binding).expression),
        );
    }
    if let Some(clause) = *relation_field!(ast, definition, order_by_clause) {
        expressions.extend(
            ast.get(clause)
                .items
                .iter()
                .map(|item| ast.get(*item).expression),
        );
    }
    expressions.extend(
        relation_field!(ast, definition, select_items)
            .iter()
            .filter(|item| **item != selected_window_item)
            .map(|item| ast.get(*item).expression)
            .filter(|expression| !matches!(expression, Expr::WindowExpr(_))),
    );
    expressions
        .into_iter()
        .any(|expression| _contains_window_expression(ast, expression))
}

/// py: `semantic/window_analysis.py:1592` (an explicit stack: the answer is the recursion's)
pub fn _contains_window_expression(ast: &Ast, expression: Expr) -> bool {
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if matches!(node, Expr::WindowExpr(_)) {
            return true;
        }
        pending.extend(child_expressions(ast, node));
    }
    false
}

/// py: `semantic/window_analysis.py:1600`
pub fn _distribution_definition(
    ast: &Ast,
    expression: Id<WindowExpr>,
) -> Option<DistributionDefinition> {
    registered(ast, expression, &_DISTRIBUTION_FUNCTIONS, |row| &row.0).cloned()
}

/// py: `semantic/window_analysis.py:1621`: whether a window specification item is a direct
/// field reference.
pub fn _direct_field(ast: &Ast, expression: Expr, computed_let_names: &BTreeSet<String>) -> bool {
    match expression {
        Expr::DottedNameExpr(_) => true,
        Expr::NameExpr(id) => !computed_let_names.contains(&ast.get(id).name),
        _ => false,
    }
}

/// py: `semantic/window_analysis.py:1631`: an aggregate window whose partition or order field
/// has no binding; one that no diagnostic explains is refused as every other window is.
pub fn _unbound_window_field(
    ast: &Ast,
    expression: Id<WindowExpr>,
    reason: &str,
    input_schema: &RowSchema,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    diagnostic_count: usize,
) -> Arc<WindowComputationUnsupported> {
    if diagnostics.len() > diagnostic_count {
        return computation_unsupported(ast, expression, reason);
    }
    _unsupported_computation(
        ast,
        expression,
        if input_schema.is_unknown {
            "window input schema must be concrete"
        } else {
            reason
        },
        diagnostics,
        "PIE-S2103",
        None,
    )
}

/// py: `semantic/window_analysis.py:1656` (Python's default `code` is `"PIE-S2103"`)
pub fn _unsupported_computation(
    ast: &Ast,
    expression: Id<WindowExpr>,
    reason: &str,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    code: &str,
    message: Option<&str>,
) -> Arc<WindowComputationUnsupported> {
    let call = window_call(ast, expression);
    let message = match message {
        Some(message) if !message.is_empty() => message.to_owned(),
        _ => {
            // A recognized window function refused for a structural reason.
            let name = _source_function_name(ast, call);
            let prefix = format!("{name} ");
            format!(
                "Unsupported window computation for function {name}: {}",
                reason.strip_prefix(&prefix).unwrap_or(reason)
            )
        }
    };
    _append_call_diagnostic(ast, diagnostics, call, code, &message);
    computation_unsupported(ast, expression, reason)
}

/// py: `semantic/window_analysis.py:1679`: refuse a PARTITION BY or ORDER BY key that is no
/// direct field. Where a key may name a computed `let` (`key_lets`), a value written in its
/// place that such a `let` could compute points to that `let`.
pub fn _refused_key(
    ast: &Ast,
    expression: Id<WindowExpr>,
    axis: &str,
    key: Option<Expr>,
    key_lets: Option<&LetMap>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) -> Arc<WindowComputationUnsupported> {
    let reason = format!("window {axis} expression must be a direct field");
    let message = match (key_lets, key) {
        (Some(key_lets), Some(key))
            if !matches!(key, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                && is_key_value(ast, key, key_lets, &BTreeSet::new()) =>
        {
            Some(format!(
                "Unsupported window computation for function {}: {reason}; compute it in a \
                 `let` and name that `let` in the window",
                _source_function_name(ast, window_call(ast, expression))
            ))
        }
        _ => None,
    };
    _unsupported_computation(
        ast,
        expression,
        &reason,
        diagnostics,
        "PIE-S2103",
        message.as_deref(),
    )
}

/// py: `semantic/window_analysis.py:1708`
pub fn _source_function_name(ast: &Ast, call: Id<CallExpr>) -> String {
    match ast.get(call).callee {
        NameOrDotted::NameExpr(id) => ast.get(id).name.clone(),
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.join("."),
    }
}

/// py: `semantic/window_analysis.py:1715`
pub fn _append_call_diagnostic(
    ast: &Ast,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    call: Id<CallExpr>,
    code: &str,
    message: &str,
) {
    diagnostics.push(Arc::new(crate::py::diagnostic(
        &ast.get(call).span,
        code,
        Severity::Error,
        message,
        None,
    )));
}

/// py: `semantic/window_analysis.py:1739`: translate typed named-window failures without
/// downstream policy noise.
pub fn named_window_resolution_diagnostics(
    ast: &Ast,
    failure: &ResolutionFailure,
) -> Vec<Arc<Diagnostic>> {
    let (query_name, issues) = match failure {
        ResolutionFailure::NamedWindowResolutionFailure(failure) => {
            (&failure.query_block.relation_name, &failure.issues)
        }
        ResolutionFailure::NamedWindowUseResolutionFailure(failure) => (
            &failure.namespace.query_block.relation_name,
            &failure.issues,
        ),
    };
    issues
        .iter()
        .map(|issue| _named_window_issue_diagnostic(ast, issue, query_name))
        .collect()
}

/// py: `semantic/window_analysis.py:1760`
pub fn _named_window_issue_diagnostic(
    ast: &Ast,
    issue: &NamedWindowResolutionIssue,
    query_name: &str,
) -> Arc<Diagnostic> {
    let name = &issue.name;
    let (code, message, span) = match issue.kind {
        NamedWindowResolutionIssueKind::DuplicateName => (
            "PIE-S2110",
            format!("Duplicate named window in query {query_name}: {name}"),
            &issue.occurrences[0].span,
        ),
        NamedWindowResolutionIssueKind::DanglingReference => (
            "PIE-S2111",
            format!("Unknown named window in query {query_name}: {name}"),
            &ast.get(issue.reference.expect("a dangling issue has its reference"))
                .span,
        ),
        NamedWindowResolutionIssueKind::Cycle => (
            "PIE-S2112",
            format!("Named window cycle in query {query_name}: {name}"),
            &issue.cycle[0].span,
        ),
        NamedWindowResolutionIssueKind::ComponentConflict => {
            let component = issue.component.expect("a conflict issue has its component");
            let span = match issue
                .owner
                .as_ref()
                .expect("a conflict issue has its owner")
            {
                IssueOwner::NamedWindowOccurrence(owner) => &owner.span,
                IssueOwner::WindowUseOccurrence(owner) => &owner.span,
            };
            (
                "PIE-S2113",
                format!(
                    "Named window {name} repeats inherited {} component",
                    component.value().to_uppercase()
                ),
                span,
            )
        }
    };
    Arc::new(crate::py::diagnostic(
        span,
        code,
        Severity::Error,
        message,
        None,
    ))
}
