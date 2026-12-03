"""Private semantic analysis for the bounded ranking and distribution subset."""

from __future__ import annotations

from collections.abc import Callable, Mapping
from dataclasses import dataclass
from typing import Literal, TypeGuard, cast, overload

from pietto._window_identity import WindowFunctionIdentity, WindowFunctionRole
from pietto.ast_nodes import (
    CallExpr,
    DottedNameExpr,
    Expression,
    LiteralExpr,
    NameExpr,
    Nullability,
    OrderItem,
    ParameterRefExpr,
    QueryDef,
    SelectItem,
    TableDef,
    TypeExpr,
    WindowExpr,
    WindowUseKind,
)
from pietto.errors import Diagnostic, Severity, SourceLocation
from pietto.semantic.aggregates import (
    child_expressions,
    contains_semantic_aggregate,
    deferred_argument_expression_diagnostic,
    has_unknown_field_reference,
    is_supported_semantic_aggregate_arity,
    nested_aggregate_diagnostic,
    nested_semantic_aggregate,
    semantic_aggregate_call_name,
)
from pietto.semantic.expressions import (
    LetValues,
    _aggregate_value_type,
    _call_argument_types,
    _canonical_resolved_type,
    _reads_erroneous_let,
    _reads_only_null,
    order_output_ambiguity_diagnostic,
)
from pietto.semantic.generic_compatibility import (
    ConcreteTypeExpression,
    GenericSignature,
    LogicalTypeIdentity,
    SignatureParameter,
    SignatureMatch,
    bind_signature,
)
from pietto.semantic.model import (
    EffectiveNullability,
    ResolvedType,
    RowSchema,
    TypeKind,
    ValueType,
    ValueTypeKind,
)
from pietto.semantic.nullability_formulas import (
    NonNullFormula,
    NullabilityEvaluationContext,
    NullabilityEvaluationMatch,
    SignatureResultFormula,
    evaluate_signature_result_nullability,
)
from pietto.semantic.window_semantics import (
    ComposedNamedWindowUse,
    DistributionWindowPolicy,
    DistributionWindowSemanticFact,
    FrameValueWindowComputation,
    NamedWindowResolutionFailure,
    NamedWindowResolutionIssue,
    NamedWindowResolutionIssueKind,
    NamedWindowUseResolutionFailure,
    NavigationWindowComputation,
    RankingAdvancePolicy,
    RankingWindowSemanticFact,
    ResolvedNamedWindowNamespace,
    ResolvedNamedWindowUse,
    ValidatedWindowSpecification,
    ValidatedFrame,
    WindowComputationAnalysis,
    AggregateWindowComputation,
    WindowOrderFieldBinding,
    WindowComputationUnsupported,
    WindowExpressionAnalysis,
    AggregateWindowAnalysis,
    WindowExpressionSemanticFact,
    WindowExpressionUnsupported,
    WindowFunctionFramePolicy,
    WindowFunctionFramePolicyKind,
    WindowOccurrenceIdentity,
    WindowOrderBindingFact,
    WindowPartitionBindingFact,
    WindowResultAvailability,
    WindowResultAvailabilityKind,
    WindowSpecificationValidationFailure,
    WindowValidationIssueKind,
    _effective_named_window_expression,
    authored_window_specification_from_ast,
    compose_named_window_use,
    resolve_authored_window_specification,
    resolve_composed_named_window_use,
    resolve_named_window_namespace,
    validate_resolved_window_specification,
)
from pietto.semantic.window_navigation_analysis import (
    _frame_value_semantic_fact_from_computation,
    _navigation_semantic_fact_from_computation,
    analyze_frame_value_computation_arguments,
    analyze_navigation_computation_arguments,
    frame_value_function,
    navigation_window_function_frame_policy,
    navigation_direction,
    resolve_window_function_modifiers,
    window_function_modifier_error,
)
from pietto.semantic.window_order_analysis import bind_window_order_fields
from pietto.semantic.window_partition_analysis import bind_window_partition_fields
from pietto.semantic.window_input_analysis import (
    WindowInputScopeKind,
    build_window_input_scope,
    computed_key_let_names,
    computed_let_names,
    is_key_value,
)

__all__: tuple[str, ...] = ()

_RANKING_RESULT_IDENTITY = LogicalTypeIdentity(
    name="Int",
    kind=TypeKind.BUILTIN,
)
_RANKING_SIGNATURE = GenericSignature(
    type_variables=(),
    parameters=(),
    result=ConcreteTypeExpression(logical_type=_RANKING_RESULT_IDENTITY),
)
_RANKING_RESULT_FORMULA = SignatureResultFormula(
    signature=_RANKING_SIGNATURE,
    nullability=NonNullFormula(),
)
_ROW_NUMBER_RESULT_IDENTITY = _RANKING_RESULT_IDENTITY
_ROW_NUMBER_SIGNATURE = _RANKING_SIGNATURE
_ROW_NUMBER_RESULT_FORMULA = _RANKING_RESULT_FORMULA

_DISTRIBUTION_FLOAT_RESULT_IDENTITY = LogicalTypeIdentity(
    name="Float",
    kind=TypeKind.BUILTIN,
)
_DISTRIBUTION_INT_RESULT_IDENTITY = _RANKING_RESULT_IDENTITY
_PERCENT_RANK_SIGNATURE = GenericSignature(
    type_variables=(),
    parameters=(),
    result=ConcreteTypeExpression(
        logical_type=_DISTRIBUTION_FLOAT_RESULT_IDENTITY,
    ),
)
_PERCENT_RANK_RESULT_FORMULA = SignatureResultFormula(
    signature=_PERCENT_RANK_SIGNATURE,
    nullability=NonNullFormula(),
)
_CUME_DIST_SIGNATURE = GenericSignature(
    type_variables=(),
    parameters=(),
    result=ConcreteTypeExpression(
        logical_type=_DISTRIBUTION_FLOAT_RESULT_IDENTITY,
    ),
)
_CUME_DIST_RESULT_FORMULA = SignatureResultFormula(
    signature=_CUME_DIST_SIGNATURE,
    nullability=NonNullFormula(),
)
_NTILE_SIGNATURE = GenericSignature(
    type_variables=(),
    parameters=(
        SignatureParameter(
            position=0,
            type_expression=ConcreteTypeExpression(
                logical_type=_DISTRIBUTION_INT_RESULT_IDENTITY,
            ),
        ),
    ),
    result=ConcreteTypeExpression(
        logical_type=_DISTRIBUTION_INT_RESULT_IDENTITY,
    ),
)
_NTILE_RESULT_FORMULA = SignatureResultFormula(
    signature=_NTILE_SIGNATURE,
    nullability=NonNullFormula(),
)

_RANKING_POLICIES = (
    (
        WindowFunctionIdentity(
            namespace=(),
            name="row_number",
            role=WindowFunctionRole.WINDOW_FUNCTION,
        ),
        RankingAdvancePolicy.PER_ROW,
    ),
    (
        WindowFunctionIdentity(
            namespace=(),
            name="rank",
            role=WindowFunctionRole.WINDOW_FUNCTION,
        ),
        RankingAdvancePolicy.GAPPED_PEER_RANK,
    ),
    (
        WindowFunctionIdentity(
            namespace=(),
            name="dense_rank",
            role=WindowFunctionRole.WINDOW_FUNCTION,
        ),
        RankingAdvancePolicy.DENSE_PEER_RANK,
    ),
)

_DISTRIBUTION_FUNCTIONS = (
    (
        WindowFunctionIdentity(
            namespace=(),
            name="percent_rank",
            role=WindowFunctionRole.WINDOW_FUNCTION,
        ),
        DistributionWindowPolicy.PERCENT_RANK,
        _PERCENT_RANK_SIGNATURE,
        _PERCENT_RANK_RESULT_FORMULA,
    ),
    (
        WindowFunctionIdentity(
            namespace=(),
            name="cume_dist",
            role=WindowFunctionRole.WINDOW_FUNCTION,
        ),
        DistributionWindowPolicy.CUMULATIVE_DISTRIBUTION,
        _CUME_DIST_SIGNATURE,
        _CUME_DIST_RESULT_FORMULA,
    ),
    (
        WindowFunctionIdentity(
            namespace=(),
            name="ntile",
            role=WindowFunctionRole.WINDOW_FUNCTION,
        ),
        DistributionWindowPolicy.BALANCED_BUCKETS,
        _NTILE_SIGNATURE,
        _NTILE_RESULT_FORMULA,
    ),
)


def builtin_window_function_frame_policy(
    identity: WindowFunctionIdentity,
) -> WindowFunctionFramePolicy | None:
    """Return exact current builtin metadata policy or fail closed when absent."""

    if type(identity) is not WindowFunctionIdentity:
        raise TypeError("builtin frame policy lookup requires an exact identity")
    matches = tuple(
        WindowFunctionFramePolicy(
            identity=definition[0],
            kind=WindowFunctionFramePolicyKind.FRAME_INSENSITIVE_EXPLICIT_FORBIDDEN,
        )
        for definition in (*_RANKING_POLICIES, *_DISTRIBUTION_FUNCTIONS)
        if definition[0] == identity
    )
    navigation_policy = navigation_window_function_frame_policy(identity)
    if navigation_policy is not None:
        matches = (*matches, navigation_policy)
    if (
        identity.namespace == ()
        and identity.role is WindowFunctionRole.WINDOW_FUNCTION
        and identity.name in {"sum", "count", "avg", "min", "max"}
    ):
        matches = (
            *matches,
            WindowFunctionFramePolicy(
                identity=identity,
                kind=WindowFunctionFramePolicyKind.FRAME_SENSITIVE,
            ),
        )
    if len(matches) > 1:
        raise ValueError("builtin frame policy identity must be unique")
    return matches[0] if matches else None


def _validate_recognized_window_specification(
    expression: WindowExpr,
    *,
    named_use: ResolvedNamedWindowUse | None = None,
) -> ValidatedWindowSpecification | WindowSpecificationValidationFailure:
    """Run the published authored, resolved, and validated frame stages."""

    policy = builtin_window_function_frame_policy(expression.identity)
    if policy is None:
        raise AssertionError("recognized window identity requires frame policy")
    if named_use is None:
        authored = authored_window_specification_from_ast(expression.spec)
        resolved = resolve_authored_window_specification(
            authored,
            frame_applicability=policy.required_frame_applicability,
        )
    else:
        resolved = named_use.resolved
    return validate_resolved_window_specification(
        resolved,
        function_identity=expression.identity,
        function_policy=policy,
        argument_expressions=expression.call.arguments,
    )


@overload
def analyze_window_expression(
    *,
    definition: TableDef | QueryDef,
    item: SelectItem,
    selected_output_ordinal: int,
    source_id: str,
    input_schema: RowSchema,
    field_qualifier: str,
    value_types: dict[Expression, ValueType],
    diagnostics: list[Diagnostic],
    let_value_types: Mapping[str, ValueType] | None = None,
    let_expressions: Mapping[str, Expression] | None = None,
    named_window_namespace: ResolvedNamedWindowNamespace | None = None,
    type_expansions: Mapping[TypeExpr, ResolvedType] | None = None,
    let_extrema: bool = True,
    allow_hidden: bool = False,
    allow_aggregate_windows: Literal[False] = False,
) -> WindowExpressionAnalysis | WindowExpressionUnsupported: ...


@overload
def analyze_window_expression(
    *,
    definition: TableDef | QueryDef,
    item: SelectItem,
    selected_output_ordinal: int,
    source_id: str,
    input_schema: RowSchema,
    field_qualifier: str,
    value_types: dict[Expression, ValueType],
    diagnostics: list[Diagnostic],
    let_value_types: Mapping[str, ValueType] | None = None,
    let_expressions: Mapping[str, Expression] | None = None,
    named_window_namespace: ResolvedNamedWindowNamespace | None = None,
    type_expansions: Mapping[TypeExpr, ResolvedType] | None = None,
    let_extrema: bool = True,
    allow_hidden: bool = False,
    allow_aggregate_windows: bool = False,
    direct_aggregate_arguments: bool = False,
) -> (
    WindowExpressionAnalysis | AggregateWindowAnalysis | WindowExpressionUnsupported
): ...


def analyze_window_expression(
    *,
    definition: TableDef | QueryDef,
    item: SelectItem,
    selected_output_ordinal: int,
    source_id: str,
    input_schema: RowSchema,
    field_qualifier: str,
    value_types: dict[Expression, ValueType],
    diagnostics: list[Diagnostic],
    let_value_types: Mapping[str, ValueType] | None = None,
    let_expressions: Mapping[str, Expression] | None = None,
    named_window_namespace: ResolvedNamedWindowNamespace | None = None,
    type_expansions: Mapping[TypeExpr, ResolvedType] | None = None,
    let_extrema: bool = True,
    allow_hidden: bool = False,
    allow_aggregate_windows: bool = False,
    direct_aggregate_arguments: bool = False,
) -> WindowExpressionAnalysis | AggregateWindowAnalysis | WindowExpressionUnsupported:
    """Analyze one direct selected recognized window expression transiently.

    Without ``let_extrema``, as in a single file, a grouped input's `min` and
    `max` read no `let:` name but a whole one of a type they take, as in its
    output schema. With ``direct_aggregate_arguments``, as in a project, an
    aggregate window reads only direct fields.
    """

    return _analyze_recognized_window_expression(
        definition=definition,
        item=item,
        selected_output_ordinal=selected_output_ordinal,
        source_id=source_id,
        input_schema=input_schema,
        field_qualifier=field_qualifier,
        value_types=value_types,
        diagnostics=diagnostics,
        let_value_types=let_value_types,
        let_expressions=let_expressions,
        named_window_namespace=named_window_namespace,
        type_expansions=type_expansions,
        let_extrema=let_extrema,
        allow_hidden=allow_hidden,
        allow_aggregate_windows=allow_aggregate_windows,
        direct_aggregate_arguments=direct_aggregate_arguments,
    )


def _window_name_reads(
    expression: WindowExpr, named_composition: ComposedNamedWindowUse | None
) -> list[NameExpr]:
    """Each bare name the window reads, in source order."""

    spec = expression.spec if named_composition is None else named_composition
    pending: list[Expression] = [
        *reversed(
            (
                *expression.call.arguments,
                *spec.partition_by,
                *(item.expression for item in spec.order_by),
            )
        )
    ]
    found: list[NameExpr] = []
    while pending:
        node = pending.pop()
        if type(node) is NameExpr:
            found.append(node)
        else:
            pending.extend(reversed(tuple(child_expressions(node))))
    return found


_WINDOW_AGGREGATE_NAMES = frozenset({"sum", "count", "avg", "min", "max"})


@dataclass(frozen=True, slots=True, kw_only=True)
class _WindowComputationAdmissionFailure:
    reason: str
    code: str | None = "PIE-S2103"
    message: str | None = None


# A QUALIFY window of a query with aggregates and no GROUP BY, in a single
# file or a project.
_NO_GROUP_HIDDEN_WINDOW = _WindowComputationAdmissionFailure(
    reason="a query with aggregates and no GROUP BY admits no hidden QUALIFY window"
)


def _analyze_recognized_window_expression(
    *,
    definition: TableDef | QueryDef,
    item: SelectItem,
    selected_output_ordinal: int,
    source_id: str,
    input_schema: RowSchema,
    field_qualifier: str,
    value_types: dict[Expression, ValueType],
    diagnostics: list[Diagnostic],
    let_value_types: Mapping[str, ValueType] | None,
    let_expressions: Mapping[str, Expression] | None,
    named_window_namespace: ResolvedNamedWindowNamespace | None = None,
    type_expansions: Mapping[TypeExpr, ResolvedType] | None = None,
    let_extrema: bool = True,
    allow_hidden: bool = False,
    allow_aggregate_windows: bool = False,
    direct_aggregate_arguments: bool = False,
) -> WindowExpressionAnalysis | AggregateWindowAnalysis | WindowExpressionUnsupported:
    """Keep the selected-output API as a compatibility wrapper."""

    if type(definition) not in {TableDef, QueryDef}:
        raise TypeError("definition must be an exact TableDef or QueryDef")
    if type(item) is not SelectItem:
        raise TypeError("item must be an exact SelectItem")
    if type(item.expression) is not WindowExpr:
        raise TypeError("item expression must be an exact WindowExpr")
    if type(input_schema) is not RowSchema:
        raise TypeError("input_schema must be an exact RowSchema")
    if type(field_qualifier) is not str:
        raise TypeError("field_qualifier must be an exact string")
    if not isinstance(value_types, dict):
        raise TypeError("value_types must be a dict")
    if type(diagnostics) is not list:
        raise TypeError("diagnostics must be an exact list")

    source_expression = item.expression
    occurrence = WindowOccurrenceIdentity(
        source_id=source_id,
        relation_name=definition.name,
        selected_output_ordinal=selected_output_ordinal,
        span=source_expression.span,
    )
    if source_expression.call.aggregate_order_by:
        _append_call_diagnostic(
            diagnostics,
            source_expression.call,
            code="PIE-S2104",
            message="Internal ORDER BY is only supported by string_agg",
        )
        return WindowExpressionUnsupported(
            occurrence=occurrence,
            expression=source_expression,
            identity=source_expression.identity,
            reason="internal aggregate ORDER BY is not supported in a window",
        )
    named_composition: ComposedNamedWindowUse | None = None
    if source_expression.use_kind is not WindowUseKind.INLINE:
        namespace = (
            resolve_named_window_namespace(definition)
            if named_window_namespace is None
            else named_window_namespace
        )
        if (
            type(namespace) is ResolvedNamedWindowNamespace
            and namespace.definition is not definition
        ):
            raise ValueError("named window namespace must retain its exact relation")
        if type(namespace) is NamedWindowResolutionFailure:
            diagnostics.extend(named_window_resolution_diagnostics(namespace))
            return WindowExpressionUnsupported(
                occurrence=occurrence,
                expression=source_expression,
                identity=source_expression.identity,
                reason="named-window declaration namespace resolution failed",
            )
        assert type(namespace) is ResolvedNamedWindowNamespace
        composition = compose_named_window_use(
            namespace,
            source_expression,
            selected_output_ordinal=selected_output_ordinal,
        )
        if type(composition) is NamedWindowUseResolutionFailure:
            diagnostics.extend(named_window_resolution_diagnostics(composition))
            return WindowExpressionUnsupported(
                occurrence=occurrence,
                expression=source_expression,
                identity=source_expression.identity,
                reason="named-window use resolution failed",
            )
        assert type(composition) is ComposedNamedWindowUse
        named_composition = composition

    admission: _WindowComputationAdmissionFailure | None = None
    input_scope = None
    if item.alias is None and not allow_hidden:
        admission = _WindowComputationAdmissionFailure(
            reason=(
                f"{source_expression.identity.name} requires a direct selected "
                "output alias"
            )
        )
    elif _relation_has_forbidden_window_placement(definition, item):
        admission = _WindowComputationAdmissionFailure(
            reason="window expression appears outside one direct selected output"
        )
    elif (
        let_value_types is None
        and let_expressions is None
        and (
            definition.group_by_clause is not None
            or definition.satisfying_clause is not None
            or definition.let_clause is not None
            or any(
                contains_semantic_aggregate(selected.expression)
                for selected in definition.select_items
            )
        )
    ):
        admission = _WindowComputationAdmissionFailure(
            reason="relation context requires canonical window input scope facts"
        )
    elif definition.group_by_clause is None and any(
        contains_semantic_aggregate(selected.expression)
        for selected in definition.select_items
    ):
        # A selected window here is the mixed projection PIE-S2312 reports.
        admission = (
            _NO_GROUP_HIDDEN_WINDOW
            if item.alias is None and allow_hidden
            else _WindowComputationAdmissionFailure(
                reason=(
                    "no-group aggregate context does not admit "
                    f"{source_expression.identity.name}"
                ),
                code=None,
            )
        )
    else:
        input_scope = build_window_input_scope(
            definition=definition,
            input_schema=input_schema,
            field_qualifier=field_qualifier,
            value_types=value_types,
            let_value_types=let_value_types,
            let_expressions=let_expressions,
            type_expansions=type_expansions,
            let_extrema=let_extrema,
        )
        if (
            input_scope.kind is WindowInputScopeKind.GROUPED_RESULT
            and not input_scope.has_valid_group_aggregate
        ):
            admission = _WindowComputationAdmissionFailure(
                reason=(
                    f"grouped context does not admit {source_expression.identity.name}"
                ),
                code=None,
            )
        elif input_scope.ambiguous_names:
            ambiguous = dict(input_scope.ambiguous_names)
            reads = [
                node
                for node in _window_name_reads(source_expression, named_composition)
                if node.name in ambiguous
            ]
            if reads:
                for node in reads:
                    # Windows that share a named window read its names once.
                    diagnostic = order_output_ambiguity_diagnostic(
                        node, ambiguous[node.name], readable=False
                    )
                    if diagnostic not in diagnostics:
                        diagnostics.append(diagnostic)
                admission = _WindowComputationAdmissionFailure(
                    reason="window reads a name an output and an input field share",
                    code=None,
                )

    # A key may name a computed `let` only over a row that is no JOIN row.
    key_lets = (
        let_expressions or {}
        if input_scope is not None
        and input_scope.kind is WindowInputScopeKind.ROW
        and not input_scope.row_schema.joined
        else None
    )
    if (
        semantic_aggregate_call_name(source_expression.call) in _WINDOW_AGGREGATE_NAMES
        and allow_aggregate_windows
    ):
        aggregate_analysis = _analyze_aggregate_window_computation(
            expression=source_expression,
            input_schema=input_schema
            if input_scope is None
            else input_scope.row_schema,
            field_qualifier=field_qualifier,
            value_types=value_types,
            diagnostics=diagnostics,
            aggregate_bare_value_types=(
                let_value_types
                if input_scope is None or input_scope.kind is WindowInputScopeKind.ROW
                else input_scope.bare_value_types
            ),
            let_expressions=(
                let_expressions
                if input_scope is None or input_scope.kind is WindowInputScopeKind.ROW
                else None
            ),
            allow_qualified_fields=(
                True if input_scope is None else input_scope.allows_qualified_fields
            ),
            window_bare_value_types=(
                let_value_types if input_scope is None else input_scope.bare_value_types
            ),
            named_composition=named_composition,
            type_expansions=type_expansions,
            admission_failure=admission,
            direct_arguments=direct_aggregate_arguments,
            key_lets=key_lets,
        )
        if isinstance(aggregate_analysis, WindowComputationUnsupported):
            return WindowExpressionUnsupported(
                occurrence=occurrence,
                expression=aggregate_analysis.expression,
                identity=aggregate_analysis.identity,
                reason=aggregate_analysis.reason,
            )
        return _aggregate_window_analysis(occurrence, aggregate_analysis)

    computation = analyze_window_computation(
        expression=source_expression,
        input_schema=(input_schema if input_scope is None else input_scope.row_schema),
        field_qualifier=field_qualifier,
        value_types=value_types,
        diagnostics=diagnostics,
        bare_value_types=(
            let_value_types if input_scope is None else input_scope.bare_value_types
        ),
        allow_qualified_fields=(
            True if input_scope is None else input_scope.allows_qualified_fields
        ),
        named_composition=named_composition,
        admission_failure=admission,
        type_expansions=type_expansions,
        computed_let_names=computed_let_names(let_expressions or {}),
        key_lets=key_lets,
        aggregate_windows_admitted=allow_aggregate_windows,
    )
    if type(computation) is WindowComputationUnsupported:
        return WindowExpressionUnsupported(
            occurrence=occurrence,
            expression=computation.expression,
            identity=computation.identity,
            reason=computation.reason,
        )
    assert type(computation) is WindowComputationAnalysis
    return _window_expression_analysis_from_computation(occurrence, computation)


def _aggregate_window_analysis(
    occurrence: WindowOccurrenceIdentity, computation: AggregateWindowComputation
) -> AggregateWindowAnalysis:
    """One selected occurrence of an occurrence-neutral aggregate window."""

    fact = WindowExpressionSemanticFact(
        occurrence=occurrence,
        expression=computation.expression,
        identity=computation.expression.identity,
        result=computation.result,
    )
    return AggregateWindowAnalysis(
        semantic_fact=fact,
        partition_binding_fact=WindowPartitionBindingFact(
            semantic_fact=fact, bindings=computation.partition_bindings
        ),
        order_binding_fact=(
            WindowOrderBindingFact(
                semantic_fact=fact, bindings=computation.order_bindings
            )
            if computation.order_bindings
            else None
        ),
        validated_specification=computation.validated_specification,
        argument_types=computation.argument_types,
        resolved_named_use=computation.resolved_named_use,
    )


def _analyze_aggregate_window_computation(
    *,
    expression: WindowExpr,
    input_schema: RowSchema,
    field_qualifier: str,
    value_types: dict[Expression, ValueType],
    diagnostics: list[Diagnostic],
    aggregate_bare_value_types: Mapping[str, ValueType] | None,
    let_expressions: Mapping[str, Expression] | None,
    allow_qualified_fields: bool,
    window_bare_value_types: Mapping[str, ValueType] | None,
    named_composition: ComposedNamedWindowUse | None,
    type_expansions: Mapping[TypeExpr, ResolvedType] | None,
    admission_failure: _WindowComputationAdmissionFailure | None,
    direct_arguments: bool = False,
    computed: frozenset[str] | None = None,
    prepare_inputs: Callable[[WindowExpr], None] | None = None,
    key_lets: Mapping[str, Expression] | None = None,
    erroneous_lets: frozenset[str] = frozenset(),
) -> AggregateWindowComputation | WindowComputationUnsupported:
    """Admit one aggregate using the ordinary aggregate signature contract.

    ``computed`` names the `let:` bindings whose value is no field, when no
    ``let_expressions`` give them; ``prepare_inputs`` sees the effective
    expression of an admitted shape, as `analyze_window_computation` does;
    ``key_lets`` and ``erroneous_lets`` as for ``analyze_window_computation``.
    """

    name = semantic_aggregate_call_name(expression.call)
    if expression.call.aggregate_order_by:
        return _unsupported_computation(
            expression=expression,
            reason="internal aggregate ORDER BY is not supported in a window",
            diagnostics=diagnostics,
            code="PIE-S2104",
            message="Internal ORDER BY is only supported by string_agg",
        )
    if name == "string_agg":
        return _unsupported_computation(
            expression=expression,
            reason="string_agg is not supported as a window function",
            diagnostics=diagnostics,
            code="PIE-S2104",
            message="Invalid window function string_agg",
        )
    assert name in {"sum", "count", "avg", "min", "max"}
    if admission_failure is not None:
        return (
            _unsupported_computation(
                expression=expression,
                reason=admission_failure.reason,
                diagnostics=diagnostics,
                code=admission_failure.code,
                message=admission_failure.message,
            )
            if admission_failure.code is not None
            else WindowComputationUnsupported(
                expression=expression,
                identity=expression.identity,
                reason=admission_failure.reason,
            )
        )
    if not is_supported_semantic_aggregate_arity(name, len(expression.call.arguments)):
        return _unsupported_computation(
            expression=expression,
            reason=f"{name} has unsupported argument arity",
            diagnostics=diagnostics,
            code="PIE-S2104",
            message=f"Invalid arguments for function {name}",
        )
    resolved_named_use: ResolvedNamedWindowUse | None = None
    if named_composition is not None:
        policy = builtin_window_function_frame_policy(expression.identity)
        assert policy is not None
        resolved_named_use = resolve_composed_named_window_use(
            named_composition,
            function_identity=expression.identity,
            function_policy=policy,
        )
        expression = _effective_named_window_expression(resolved_named_use)
    modifier_error = window_function_modifier_error(expression)
    if modifier_error is not None:
        return _unsupported_computation(
            expression=expression,
            reason=modifier_error,
            diagnostics=diagnostics,
            code="PIE-S2104",
            message=f"Invalid modifiers for function {name}: {modifier_error}",
        )
    # A `let:` name whose value is no field is no direct field either.
    if computed is None:
        computed = computed_let_names(let_expressions or {})
    if prepare_inputs is not None:
        prepare_inputs(expression)
    # The ordinary aggregate argument rules hold in a window too.
    nested = nested_semantic_aggregate(expression.call)
    if nested is not None:
        diagnostics.append(nested_aggregate_diagnostic(nested))
        return WindowComputationUnsupported(
            expression=expression,
            identity=expression.identity,
            reason=f"{name} argument nests an aggregate",
        )
    argument_diagnostic_count = len(diagnostics)
    argument_types, _ = _call_argument_types(
        expression.call,
        input_schema,
        value_types,
        diagnostics,
        report_unknown_name=True,
        field_qualifier=field_qualifier,
        allow_aggregate_projection=True,
        bare_value_types=aggregate_bare_value_types,
        bare_value_expressions=let_expressions,
        suppressed_unknown_names=set(erroneous_lets) or None,
        type_expansions=type_expansions,
        relation_columns=None,
    )
    if any(item.kind is ValueTypeKind.UNKNOWN for item in argument_types):
        argument = expression.call.arguments[0] if expression.call.arguments else None
        explained = len(
            diagnostics
        ) > argument_diagnostic_count or _reads_erroneous_let(
            expression.call,
            input_schema,
            let_expressions or {},
            (let_expressions.erroneous if type(let_expressions) is LetValues else set())
            | erroneous_lets,
        )
        if explained:
            return WindowComputationUnsupported(
                expression=expression,
                identity=expression.identity,
                reason=f"{name} argument type is unavailable",
            )
        elif (
            argument is not None
            and has_unknown_field_reference(argument, value_types)
            and not _reads_only_null(argument, let_expressions or {})
        ):
            # As every window over a row or a field of unknown type.
            return _unsupported_computation(
                expression=expression,
                reason="window input schema must be concrete"
                if input_schema.is_unknown
                else f"{name} argument type must be concrete",
                diagnostics=diagnostics,
            )
        else:
            diagnostics.append(
                deferred_argument_expression_diagnostic(expression.call, hint=False)
            )
            return WindowComputationUnsupported(
                expression=expression,
                identity=expression.identity,
                reason=f"{name} argument is no admitted aggregate argument",
            )
    else:
        result_type = _aggregate_value_type(
            expression.call,
            argument_types,
            let_expansions=let_expressions,
            row_schema=input_schema,
            type_expansions=type_expansions,
            window=True,
        )
        # A window counts a value of a built-in type only, not a shape's.
        if any(
            (canonical := _canonical_resolved_type(item, type_expansions)) is not None
            and canonical.kind is TypeKind.SHAPE
            for item in argument_types
        ):
            result_type = None
    if result_type is None:
        return _unsupported_computation(
            expression=expression,
            reason=f"{name} has unsupported result contract",
            diagnostics=diagnostics,
            code="PIE-S2104",
            message=f"Invalid arguments for function {name}",
        )
    # A project's window reads each argument as one input column, once the
    # ordinary aggregate argument rules admit it.
    if direct_arguments and not all(
        _direct_field(argument, computed) for argument in expression.call.arguments
    ):
        return _unsupported_computation(
            expression=expression,
            reason=f"{name} argument must be a direct field in a project",
            diagnostics=diagnostics,
        )
    partition_expressions = expression.spec.partition_by
    # A key may name a computed `let` value where ``key_lets`` admit it; an
    # argument may not.
    computed_keys = computed - (
        frozenset() if key_lets is None else computed_key_let_names(key_lets)
    )
    for item in partition_expressions:
        if not _direct_field(item, computed_keys):
            return _refused_key(expression, "partition", item, key_lets, diagnostics)
    binding_diagnostic_count = len(diagnostics)
    partition_bindings = bind_window_partition_fields(
        partition_expressions=cast(
            tuple[NameExpr | DottedNameExpr, ...], partition_expressions
        ),
        input_schema=input_schema,
        field_qualifier=field_qualifier,
        value_types=value_types,
        diagnostics=diagnostics,
        bare_value_types=window_bare_value_types,
        allow_qualified_fields=allow_qualified_fields,
    )
    if partition_bindings is None:
        return _unbound_window_field(
            expression,
            "window partition field type must be concrete",
            input_schema,
            diagnostics,
            binding_diagnostic_count,
        )
    order_bindings: tuple[WindowOrderFieldBinding, ...] = ()
    if expression.spec.order_by:
        for item in expression.spec.order_by:
            if type(item) is not OrderItem or not _direct_field(
                item.expression, computed_keys
            ):
                return _refused_key(
                    expression,
                    "order",
                    getattr(item, "expression", None),
                    key_lets,
                    diagnostics,
                )
        binding_diagnostic_count = len(diagnostics)
        bindings = bind_window_order_fields(
            order_items=expression.spec.order_by,
            input_schema=input_schema,
            field_qualifier=field_qualifier,
            value_types=value_types,
            diagnostics=diagnostics,
            bare_value_types=window_bare_value_types,
            allow_qualified_fields=allow_qualified_fields,
        )
        if bindings is None:
            return _unbound_window_field(
                expression,
                "window order field type must be concrete",
                input_schema,
                diagnostics,
                binding_diagnostic_count,
            )
        order_bindings = bindings
    validation = _validate_recognized_window_specification(
        expression, named_use=resolved_named_use
    )
    if type(validation) is WindowSpecificationValidationFailure:
        return _unsupported_computation(
            expression=expression,
            reason="window frame validation failed",
            diagnostics=diagnostics,
            code="PIE-S2104",
            message=f"Invalid window frame for function {name}",
        )
    assert type(validation) is ValidatedWindowSpecification
    assert type(validation.frame) is ValidatedFrame
    return AggregateWindowComputation(
        expression=expression,
        result=WindowResultAvailability(
            kind=WindowResultAvailabilityKind.CONCRETE, value_type=result_type
        ),
        partition_bindings=partition_bindings,
        order_bindings=order_bindings,
        validated_specification=validation,
        argument_types=tuple(argument_types),
        resolved_named_use=resolved_named_use,
    )


def analyze_window_computation(
    *,
    expression: WindowExpr,
    input_schema: RowSchema | None,
    field_qualifier: str,
    value_types: dict[Expression, ValueType],
    diagnostics: list[Diagnostic],
    bare_value_types: Mapping[str, ValueType] | None = None,
    allow_qualified_fields: bool = True,
    named_composition: ComposedNamedWindowUse | None = None,
    admission_failure: _WindowComputationAdmissionFailure | None = None,
    prepare_inputs: Callable[[WindowExpr], None] | None = None,
    type_expansions: Mapping[TypeExpr, ResolvedType] | None = None,
    computed_let_names: frozenset[str] = frozenset(),
    key_lets: Mapping[str, Expression] | None = None,
    aggregate_windows_admitted: bool = False,
    let_value_types: Mapping[str, ValueType] | None = None,
    let_expressions: Mapping[str, Expression] | None = None,
    erroneous_lets: frozenset[str] = frozenset(),
) -> (
    WindowComputationAnalysis
    | AggregateWindowComputation
    | WindowComputationUnsupported
):
    """Analyze one window computation without selected-output identity.

    A PARTITION BY or ORDER BY name in ``computed_let_names`` (the `let:`
    names whose value is not a field reference) is no direct field, as its
    value written in its place is not, unless ``key_lets`` (the `let:`
    values of a scope whose keys may name a computed `let`, a ROW scope that
    binds them and is no JOIN row) admit it (``computed_key_let_names``). Only
    where aggregate windows are admitted (``aggregate_windows_admitted``) is
    an aggregate window analyzed, as a project's hidden or joined window,
    reading direct fields only; and only where this relation context admits
    windows (no ``admission_failure``) does a refused aggregate window name
    the admitted ones. An aggregate window's argument that reads a name in
    ``erroneous_lets`` (`let:` bindings that are no value and that no
    ``let_expressions`` give, a project JOIN relation's refused ones) is
    refused without an error of its own, as a read of an erroneous binding
    is.
    """

    if type(expression) is not WindowExpr:
        raise TypeError("window computation requires an exact WindowExpr")
    if input_schema is not None and type(input_schema) is not RowSchema:
        raise TypeError("window computation input schema must be exact or absent")
    if type(field_qualifier) is not str:
        raise TypeError("window computation qualifier must be an exact string")
    if not isinstance(value_types, dict):
        raise TypeError("window computation value_types must be a dict")
    if type(diagnostics) is not list:
        raise TypeError("window computation diagnostics must be an exact list")
    if type(allow_qualified_fields) is not bool:
        raise TypeError("window computation qualifier policy must be exact")
    if named_composition is not None and (
        type(named_composition) is not ComposedNamedWindowUse
        or named_composition.expression is not expression
    ):
        raise ValueError("named computation must retain its exact composition")
    if admission_failure is not None and type(admission_failure) is not (
        _WindowComputationAdmissionFailure
    ):
        raise TypeError("window computation admission failure must be exact")
    if prepare_inputs is not None and not callable(prepare_inputs):
        raise TypeError("window computation input preparation must be callable")
    if type(computed_let_names) is not frozenset:
        raise TypeError("window computation computed let names must be a frozenset")
    if type(aggregate_windows_admitted) is not bool:
        raise TypeError("window computation aggregate-window admission must be exact")
    if (
        aggregate_windows_admitted
        and semantic_aggregate_call_name(expression.call) in _WINDOW_AGGREGATE_NAMES
    ):
        return _analyze_aggregate_window_computation(
            expression=expression,
            input_schema=RowSchema() if input_schema is None else input_schema,
            field_qualifier=field_qualifier,
            value_types=value_types,
            diagnostics=diagnostics,
            # A ROW scope's `let:` types and values, as for a selected window.
            aggregate_bare_value_types=(
                bare_value_types if let_value_types is None else let_value_types
            ),
            let_expressions=let_expressions,
            allow_qualified_fields=allow_qualified_fields,
            window_bare_value_types=bare_value_types,
            named_composition=named_composition,
            type_expansions=type_expansions,
            admission_failure=admission_failure,
            direct_arguments=True,
            computed=computed_let_names,
            prepare_inputs=prepare_inputs,
            key_lets=key_lets,
            erroneous_lets=erroneous_lets,
        )

    advance_policy = _ranking_policy(expression)
    distribution_definition = _distribution_definition(expression)
    navigation = navigation_direction(expression)
    frame_value = frame_value_function(expression)
    if (
        advance_policy is None
        and distribution_definition is None
        and navigation is None
        and frame_value is None
    ):
        aggregate_name = semantic_aggregate_call_name(expression.call)
        return _unsupported_computation(
            expression=expression,
            reason="unsupported window function identity",
            diagnostics=diagnostics,
            message=(
                f"Unknown function: {_source_function_name(expression.call)}"
                if aggregate_name is None
                else f"Aggregate window functions are not implemented: {aggregate_name}"
                + (
                    "; window aggregates are sum, count, avg, min and max"
                    if aggregate_windows_admitted
                    and admission_failure is None
                    and aggregate_name not in _WINDOW_AGGREGATE_NAMES
                    else ""
                )
            ),
        )

    function_name = expression.identity.name
    try:
        modifiers = resolve_window_function_modifiers(expression)
    except ValueError as error:
        return _unsupported_computation(
            expression=expression,
            reason=str(error),
            diagnostics=diagnostics,
            code="PIE-S2104",
            message=f"Invalid modifiers for function {function_name}: {error}",
        )

    if navigation is not None or frame_value is not None:
        signature = None
        result_formula = None
        distribution_policy = None
    elif advance_policy is not None:
        signature = _RANKING_SIGNATURE
        result_formula = _RANKING_RESULT_FORMULA
        distribution_policy = None
    else:
        assert distribution_definition is not None
        _, distribution_policy, signature, result_formula = distribution_definition

    resolved_named_use: ResolvedNamedWindowUse | None = None
    if named_composition is not None:
        policy = builtin_window_function_frame_policy(expression.identity)
        assert policy is not None
        resolved_named_use = resolve_composed_named_window_use(
            named_composition,
            function_identity=expression.identity,
            function_policy=policy,
        )
        if not (
            named_composition.partition_by
            or named_composition.order_by
            or named_composition.frame is not None
        ):
            return _unsupported_computation(
                expression=expression,
                reason=f"{function_name} requires at least one window order field",
                diagnostics=diagnostics,
            )
        expression = _effective_named_window_expression(resolved_named_use)

    actual_arity = len(expression.call.arguments)
    if navigation is not None and actual_arity not in {1, 2, 3}:
        return _unsupported_computation(
            expression=expression,
            reason=f"{function_name} requires one through three arguments",
            diagnostics=diagnostics,
            code="PIE-S2104",
            message=(
                f"Invalid arguments for function {function_name}: expected 1 through "
                f"3, got {actual_arity}"
            ),
        )
    if frame_value is not None:
        expected_arity = 2 if function_name == "nth_value" else 1
    elif navigation is None:
        assert signature is not None
        expected_arity = len(signature.parameters)
    else:
        expected_arity = actual_arity
    if navigation is None and actual_arity != expected_arity:
        return _unsupported_computation(
            expression=expression,
            reason=f"{function_name} requires {expected_arity} arguments",
            diagnostics=diagnostics,
            code="PIE-S2104",
            message=(
                f"Invalid arguments for function {function_name}: expected "
                f"{expected_arity}, got {actual_arity}"
            ),
        )
    if admission_failure is not None:
        if admission_failure.code is None:
            return WindowComputationUnsupported(
                expression=expression,
                identity=expression.identity,
                reason=admission_failure.reason,
            )
        return _unsupported_computation(
            expression=expression,
            reason=admission_failure.reason,
            diagnostics=diagnostics,
            code=admission_failure.code,
            message=admission_failure.message,
        )

    if prepare_inputs is not None:
        prepare_inputs(expression)
    semantic_input = RowSchema() if input_schema is None else input_schema
    no_key_names = computed_let_names - (
        frozenset() if key_lets is None else computed_key_let_names(key_lets)
    )
    direct_partition_expressions: list[NameExpr | DottedNameExpr] = []
    for partition_expression in expression.spec.partition_by:
        if _direct_field(partition_expression, no_key_names):
            direct_partition_expressions.append(partition_expression)
        else:
            return _refused_key(
                expression, "partition", partition_expression, key_lets, diagnostics
            )
    if direct_partition_expressions and semantic_input.is_unknown:
        return _unsupported_computation(
            expression=expression,
            reason="window input schema must be concrete",
            diagnostics=diagnostics,
        )

    diagnostics_before = len(diagnostics)
    partition_bindings = bind_window_partition_fields(
        partition_expressions=tuple(direct_partition_expressions),
        input_schema=semantic_input,
        field_qualifier=field_qualifier,
        value_types=value_types,
        diagnostics=diagnostics,
        bare_value_types=bare_value_types,
        allow_qualified_fields=allow_qualified_fields,
    )
    if partition_bindings is None:
        reason = "window partition field type must be concrete"
        if len(diagnostics) == diagnostics_before:
            return _unsupported_computation(
                expression=expression, reason=reason, diagnostics=diagnostics
            )
        return WindowComputationUnsupported(
            expression=expression,
            identity=expression.identity,
            reason=reason,
        )
    if not expression.spec.order_by:
        return _unsupported_computation(
            expression=expression,
            reason=f"{function_name} requires at least one window order field",
            diagnostics=diagnostics,
        )

    direct_order_items: list[OrderItem] = []
    for order_item in expression.spec.order_by:
        if type(order_item) is not OrderItem or not _direct_field(
            order_item.expression, no_key_names
        ):
            return _refused_key(
                expression,
                "order",
                getattr(order_item, "expression", None),
                key_lets,
                diagnostics,
            )
        direct_order_items.append(order_item)
    if semantic_input.is_unknown:
        return _unsupported_computation(
            expression=expression,
            reason="window input schema must be concrete",
            diagnostics=diagnostics,
        )

    diagnostics_before = len(diagnostics)
    order_bindings = bind_window_order_fields(
        order_items=tuple(direct_order_items),
        input_schema=semantic_input,
        field_qualifier=field_qualifier,
        value_types=value_types,
        diagnostics=diagnostics,
        bare_value_types=bare_value_types,
        allow_qualified_fields=allow_qualified_fields,
    )
    if order_bindings is None:
        reason = (
            "window order direction must be omitted, asc, or desc"
            if any(
                item.direction is not None
                and (
                    type(item.direction) is not str
                    or item.direction not in ("asc", "desc")
                )
                for item in direct_order_items
            )
            else "window order field type must be concrete"
        )
        if len(diagnostics) == diagnostics_before:
            return _unsupported_computation(
                expression=expression, reason=reason, diagnostics=diagnostics
            )
        return WindowComputationUnsupported(
            expression=expression,
            identity=expression.identity,
            reason=reason,
        )

    frame_validation = _validate_recognized_window_specification(
        expression,
        named_use=resolved_named_use,
    )
    if type(frame_validation) is WindowSpecificationValidationFailure:
        issue_kinds = tuple(issue.kind for issue in frame_validation.issues)
        unit = expression.spec.frame.unit
        unit_name = "window" if unit is None else unit.value.upper()
        if WindowValidationIssueKind.EXPLICIT_FRAME_FORBIDDEN in issue_kinds:
            reason = f"explicit {unit_name} frame forbidden by function policy"
            message = (
                f"Invalid window frame for function {function_name}: explicit "
                f"{unit_name} frame is not allowed"
            )
        else:
            reason = "window frame validation failed"
            message = f"Invalid window frame for function {function_name}"
        return _unsupported_computation(
            expression=expression,
            reason=reason,
            diagnostics=diagnostics,
            code="PIE-S2104",
            message=message,
        )
    assert type(frame_validation) is ValidatedWindowSpecification

    if frame_value is not None:
        frame_value_result = analyze_frame_value_computation_arguments(
            expression=expression,
            input_schema=semantic_input,
            field_qualifier=field_qualifier,
            value_types=value_types,
            diagnostics=diagnostics,
            modifiers=modifiers,
            bare_value_types=bare_value_types,
            allow_qualified_fields=allow_qualified_fields,
            type_expansions=type_expansions,
            computed_let_names=computed_let_names,
        )
        if type(frame_value_result) is WindowComputationUnsupported:
            return frame_value_result
        assert type(frame_value_result) is FrameValueWindowComputation
        return WindowComputationAnalysis(
            expression=expression,
            result=frame_value_result.result,
            modifiers=modifiers,
            ranking_advance_policy=None,
            distribution_policy=None,
            bucket_count=None,
            partition_bindings=partition_bindings,
            order_bindings=order_bindings,
            validated_specification=frame_validation,
            frame_value=frame_value_result,
            resolved_named_use=resolved_named_use,
        )

    if navigation is not None:
        navigation_result = analyze_navigation_computation_arguments(
            expression=expression,
            input_schema=semantic_input,
            field_qualifier=field_qualifier,
            value_types=value_types,
            diagnostics=diagnostics,
            modifiers=modifiers,
            bare_value_types=bare_value_types,
            allow_qualified_fields=allow_qualified_fields,
            type_expansions=type_expansions,
            computed_let_names=computed_let_names,
        )
        if type(navigation_result) is WindowComputationUnsupported:
            return navigation_result
        assert type(navigation_result) is NavigationWindowComputation
        return WindowComputationAnalysis(
            expression=expression,
            result=navigation_result.result,
            modifiers=modifiers,
            ranking_advance_policy=None,
            distribution_policy=None,
            bucket_count=None,
            partition_bindings=partition_bindings,
            order_bindings=order_bindings,
            validated_specification=frame_validation,
            navigation=navigation_result,
            resolved_named_use=resolved_named_use,
        )

    assert signature is not None
    assert result_formula is not None
    bucket_count: int | None = None
    signature_arguments: tuple[LogicalTypeIdentity, ...] = ()
    if distribution_policy is DistributionWindowPolicy.BALANCED_BUCKETS:
        argument = expression.call.arguments[0]
        # A query parameter count (Int not null) is fixed only by its binding.
        counted = (
            type(argument) is ParameterRefExpr
            and argument.type_name == "Int"
            and argument.nullability is Nullability.NOT_NULL
        )
        if not counted and (
            type(argument) is not LiteralExpr
            or type(argument.value) is not int
            or argument.value <= 0
        ):
            return _unsupported_computation(
                expression=expression,
                reason="ntile requires one positive integer literal",
                diagnostics=diagnostics,
                code="PIE-S2104",
                message=(
                    "Invalid arguments for function ntile: expected one positive "
                    "integer literal"
                ),
            )
        bucket_count = None if counted else cast(int, cast(LiteralExpr, argument).value)
        signature_arguments = (_DISTRIBUTION_INT_RESULT_IDENTITY,)
    signature_match = bind_signature(signature, signature_arguments)
    if type(signature_match) is not SignatureMatch:
        raise AssertionError("recognized window signature must bind")
    nullability_match = evaluate_signature_result_nullability(
        result_formula,
        NullabilityEvaluationContext(
            argument_nullabilities=tuple(
                EffectiveNullability.NON_NULL for _ in signature_arguments
            ),
            omitted_positions=(),
        ),
    )
    if type(nullability_match) is not NullabilityEvaluationMatch:
        raise AssertionError("recognized window nullability formula must evaluate")
    result_type = ValueType(
        resolved_type=ResolvedType(
            name=signature_match.result_type.name,
            kind=signature_match.result_type.kind,
        ),
        nullability=nullability_match.value,
    )
    if result_type.nullability is not EffectiveNullability.NON_NULL:
        raise AssertionError("recognized window result must be non-null")
    result = WindowResultAvailability(
        kind=WindowResultAvailabilityKind.CONCRETE,
        value_type=result_type,
    )
    return WindowComputationAnalysis(
        expression=expression,
        result=result,
        modifiers=modifiers,
        ranking_advance_policy=(
            RankingAdvancePolicy.GAPPED_PEER_RANK
            if distribution_policy is DistributionWindowPolicy.PERCENT_RANK
            else advance_policy
        ),
        distribution_policy=distribution_policy,
        bucket_count=bucket_count,
        partition_bindings=partition_bindings,
        order_bindings=order_bindings,
        validated_specification=frame_validation,
        resolved_named_use=resolved_named_use,
    )


def _window_expression_analysis_from_computation(
    occurrence: WindowOccurrenceIdentity,
    computation: WindowComputationAnalysis,
) -> WindowExpressionAnalysis:
    semantic_fact = WindowExpressionSemanticFact(
        occurrence=occurrence,
        expression=computation.expression,
        identity=computation.expression.identity,
        result=computation.result,
    )
    ranking_fact = (
        None
        if computation.ranking_advance_policy is None
        else RankingWindowSemanticFact(
            semantic_fact=semantic_fact,
            advance_policy=computation.ranking_advance_policy,
        )
    )
    distribution_fact = (
        None
        if computation.distribution_policy is None
        else DistributionWindowSemanticFact(
            semantic_fact=semantic_fact,
            distribution_policy=computation.distribution_policy,
            ranking_fact=ranking_fact,
            bucket_count=computation.bucket_count,
        )
    )
    navigation_fact = (
        None
        if computation.navigation is None
        else _navigation_semantic_fact_from_computation(
            semantic_fact,
            computation.navigation,
        )
    )
    frame_value_fact = (
        None
        if computation.frame_value is None
        else _frame_value_semantic_fact_from_computation(
            semantic_fact,
            computation.frame_value,
        )
    )
    return WindowExpressionAnalysis(
        semantic_fact=semantic_fact,
        ranking_fact=ranking_fact,
        distribution_fact=distribution_fact,
        partition_binding_fact=WindowPartitionBindingFact(
            semantic_fact=semantic_fact,
            bindings=computation.partition_bindings,
        ),
        order_binding_fact=WindowOrderBindingFact(
            semantic_fact=semantic_fact,
            bindings=computation.order_bindings,
        ),
        validated_specification=computation.validated_specification,
        navigation_fact=navigation_fact,
        frame_value_fact=frame_value_fact,
        resolved_named_use=computation.resolved_named_use,
    )


def _ranking_policy(expression: WindowExpr) -> RankingAdvancePolicy | None:
    callee = expression.call.callee
    if type(callee) is not NameExpr:
        return None
    for identity, advance_policy in _RANKING_POLICIES:
        if expression.identity == identity and callee.name == identity.name:
            return advance_policy
    return None


def _relation_has_forbidden_window_placement(
    definition: TableDef | QueryDef,
    selected_window_item: SelectItem,
) -> bool:
    """Reject forbidden placements without reopening the relation context."""

    expressions: list[Expression] = []
    if definition.where_clause is not None:
        expressions.append(definition.where_clause.expression)
    if definition.group_by_clause is not None:
        expressions.extend(item.key for item in definition.group_by_clause.items)
    if definition.satisfying_clause is not None:
        expressions.append(definition.satisfying_clause.expression)
    if definition.let_clause is not None:
        expressions.extend(
            binding.expression for binding in definition.let_clause.bindings
        )
    if definition.order_by_clause is not None:
        expressions.extend(item.expression for item in definition.order_by_clause.items)
    expressions.extend(
        item.expression
        for item in definition.select_items
        if item is not selected_window_item and type(item.expression) is not WindowExpr
    )
    return any(_contains_window_expression(expression) for expression in expressions)


def _contains_window_expression(expression: Expression) -> bool:
    if type(expression) is WindowExpr:
        return True
    return any(
        _contains_window_expression(child) for child in child_expressions(expression)
    )


def _distribution_definition(
    expression: WindowExpr,
) -> (
    tuple[
        WindowFunctionIdentity,
        DistributionWindowPolicy,
        GenericSignature,
        SignatureResultFormula,
    ]
    | None
):
    callee = expression.call.callee
    if type(callee) is not NameExpr:
        return None
    for definition in _DISTRIBUTION_FUNCTIONS:
        identity = definition[0]
        if expression.identity == identity and callee.name == identity.name:
            return definition
    return None


def _direct_field(
    expression: Expression, computed_let_names: frozenset[str]
) -> TypeGuard[NameExpr | DottedNameExpr]:
    """Whether a window specification item is a direct field reference."""

    return type(expression) is DottedNameExpr or (
        type(expression) is NameExpr and expression.name not in computed_let_names
    )


def _unbound_window_field(
    expression: WindowExpr,
    reason: str,
    input_schema: RowSchema,
    diagnostics: list[Diagnostic],
    diagnostic_count: int,
) -> WindowComputationUnsupported:
    """An aggregate window whose partition or order field has no binding;
    one that no diagnostic explains is refused as every other window is."""

    if len(diagnostics) > diagnostic_count:
        return WindowComputationUnsupported(
            expression=expression,
            identity=expression.identity,
            reason=reason,
        )
    return _unsupported_computation(
        expression=expression,
        reason="window input schema must be concrete"
        if input_schema.is_unknown
        else reason,
        diagnostics=diagnostics,
    )


def _unsupported_computation(
    *,
    expression: WindowExpr,
    reason: str,
    diagnostics: list[Diagnostic],
    code: str = "PIE-S2103",
    message: str | None = None,
) -> WindowComputationUnsupported:
    if not message:
        # A recognized window function refused for a structural reason.
        name = _source_function_name(expression.call)
        message = (
            f"Unsupported window computation for function {name}: "
            f"{reason.removeprefix(f'{name} ')}"
        )
    _append_call_diagnostic(diagnostics, expression.call, code=code, message=message)
    return WindowComputationUnsupported(
        expression=expression,
        identity=expression.identity,
        reason=reason,
    )


def _refused_key(
    expression: WindowExpr,
    axis: str,
    key: object,
    key_lets: Mapping[str, Expression] | None,
    diagnostics: list[Diagnostic],
) -> WindowComputationUnsupported:
    """Refuse a PARTITION BY or ORDER BY key that is no direct field. Where a
    key may name a computed `let` (``key_lets``), a value written in its place
    that such a `let` could compute points to that `let`."""

    reason = f"window {axis} expression must be a direct field"
    message = None
    if (
        key_lets is not None
        and isinstance(key, Expression)
        and type(key) not in {NameExpr, DottedNameExpr}
        and is_key_value(key, key_lets)
    ):
        message = (
            "Unsupported window computation for function "
            f"{_source_function_name(expression.call)}: {reason}; compute it "
            "in a `let` and name that `let` in the window"
        )
    return _unsupported_computation(
        expression=expression, reason=reason, diagnostics=diagnostics, message=message
    )


def _source_function_name(call: CallExpr) -> str:
    if type(call.callee) is NameExpr:
        return call.callee.name
    assert isinstance(call.callee, DottedNameExpr)
    return ".".join(call.callee.parts)


def _append_call_diagnostic(
    diagnostics: list[Diagnostic],
    call: CallExpr,
    *,
    code: str,
    message: str,
) -> None:
    span = call.span
    diagnostics.append(
        Diagnostic(
            code=code,
            severity=Severity.ERROR,
            message=message,
            location=SourceLocation(
                path=span.path,
                line=span.line,
                column=span.column,
                end_line=span.end_line,
                end_column=span.end_column,
            ),
        )
    )


def named_window_resolution_diagnostics(
    failure: NamedWindowResolutionFailure | NamedWindowUseResolutionFailure,
) -> tuple[Diagnostic, ...]:
    """Translate typed named-window failures without downstream policy noise."""

    if type(failure) not in {
        NamedWindowResolutionFailure,
        NamedWindowUseResolutionFailure,
    }:
        raise TypeError("named-window diagnostics require an exact failure")
    if type(failure) is NamedWindowResolutionFailure:
        query_name = failure.query_block.relation_name
    else:
        assert type(failure) is NamedWindowUseResolutionFailure
        query_name = failure.namespace.query_block.relation_name
    return tuple(
        _named_window_issue_diagnostic(issue, query_name=query_name)
        for issue in failure.issues
    )


def _named_window_issue_diagnostic(
    issue: NamedWindowResolutionIssue,
    *,
    query_name: str,
) -> Diagnostic:
    if issue.kind is NamedWindowResolutionIssueKind.DUPLICATE_NAME:
        code = "PIE-S2110"
        message = f"Duplicate named window in query {query_name}: {issue.name}"
        span = issue.occurrences[0].span
    elif issue.kind is NamedWindowResolutionIssueKind.DANGLING_REFERENCE:
        code = "PIE-S2111"
        message = f"Unknown named window in query {query_name}: {issue.name}"
        assert issue.reference is not None
        span = issue.reference.span
    elif issue.kind is NamedWindowResolutionIssueKind.CYCLE:
        code = "PIE-S2112"
        message = f"Named window cycle in query {query_name}: {issue.name}"
        span = issue.cycle[0].span
    else:
        code = "PIE-S2113"
        assert issue.component is not None
        message = (
            f"Named window {issue.name} repeats inherited "
            f"{issue.component.value.upper()} component"
        )
        assert issue.owner is not None
        span = issue.owner.span
    return Diagnostic(
        code=code,
        severity=Severity.ERROR,
        message=message,
        location=SourceLocation(
            path=span.path,
            line=span.line,
            column=span.column,
            end_line=span.end_line,
            end_column=span.end_column,
        ),
    )
