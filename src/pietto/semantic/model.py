"""Readonly internal models produced by semantic analysis: values that callers
pass on, whose fields may change in any release, apart from
``SemanticResult``'s ``script``, ``model`` and ``diagnostics`` (see
``pietto.semantic``)."""

from __future__ import annotations

from dataclasses import dataclass, field
from enum import StrEnum
from types import MappingProxyType
from typing import TYPE_CHECKING, Mapping, TypeVar

from pietto.ast_nodes import (
    AnyExpr,
    AuthoredJoinKind,
    CallExpr,
    ComparisonExpr,
    Definition,
    DottedNameExpr,
    Expression,
    FieldDef,
    FromClause,
    JoinClause,
    JoinTraversalStep,
    LetBinding,
    LetClause,
    Node,
    QueryDef,
    RelationshipParameter,
    RelationshipTemplate,
    ShapeDef,
    SatisfyingClause,
    Script,
    SourceDef,
    TableDef,
    TypeExpr,
    WindowExpr,
    WindowUseKind,
)
from pietto.semantic.existence_generators import AnyUseInfo, AnyValueInfo
from pietto.errors import Diagnostic

if TYPE_CHECKING:
    from pietto.semantic.window_semantics import (
        AggregateWindowAnalysis,
        ResolvedNamedWindowNamespace,
        WindowExpressionAnalysis,
    )

_Key = TypeVar("_Key")
_Value = TypeVar("_Value")


class CheckMode(StrEnum):
    """Semantic checking modes supported by Pietto."""

    LOOSE = "loose"
    CHECKED = "checked"
    STRICT = "strict"


class TypeKind(StrEnum):
    """Kinds of type names recognized by minimal semantic resolution."""

    BUILTIN = "builtin"
    TYPE_ALIAS = "type_alias"
    ENUM = "enum"
    SHAPE = "shape"
    UNKNOWN = "unknown"


class EffectiveNullability(StrEnum):
    """Effective nullability recorded independently from parser syntax."""

    NON_NULL = "non_null"
    NULLABLE = "nullable"
    UNKNOWN = "unknown"


class ValueTypeKind(StrEnum):
    """Whether an expression value type is known or unavailable."""

    KNOWN = "known"
    UNKNOWN = "unknown"


@dataclass(frozen=True, slots=True)
class ResolvedType:
    """A resolved type name and its optional user declaration."""

    name: str
    kind: TypeKind
    definition: Node | None = None


@dataclass(frozen=True, slots=True)
class ValueType:
    """An expression's resolved type and effective nullability."""

    resolved_type: ResolvedType
    nullability: EffectiveNullability
    kind: ValueTypeKind = ValueTypeKind.KNOWN


@dataclass(frozen=True, slots=True)
class DecimalPrecisionScale:
    """Validated Decimal precision-scale facts for one type expression."""

    precision: int
    scale: int


def _readonly_mapping(
    values: Mapping[_Key, _Value] | None = None,
) -> Mapping[_Key, _Value]:
    """Copy values into an immutable public mapping."""

    return MappingProxyType(dict(values or {}))


@dataclass(frozen=True, slots=True)
class RowField:
    """A row field carrying resolved type and nullability information.

    ``elements`` holds the child fields of a project's collected relation
    field, which has no scalar type: only `len`, `sum` and `any` read it.
    """

    name: str
    resolved_type: ResolvedType
    nullability: EffectiveNullability
    definition: FieldDef | None = None
    elements: RowSchema | None = None


@dataclass(frozen=True, slots=True)
class RowSchema:
    """An ordered readonly row schema, optionally marked unknown.

    ``joined`` marks the input row of a single-file JOIN relation, whose keys
    are ``"<binding>.<field>"``.
    """

    fields: Mapping[str, RowField] = field(default_factory=lambda: _readonly_mapping())
    is_unknown: bool = False
    joined: bool = False

    def __post_init__(self) -> None:
        """Copy row fields into an immutable mapping."""

        object.__setattr__(self, "fields", _readonly_mapping(self.fields))


@dataclass(frozen=True, slots=True)
class RelationshipSemanticEndpointInfo:
    """One relationship endpoint resolved to an existing relation definition."""

    local_name: str
    relation_name: str
    relation: SourceDef | TableDef | QueryDef


@dataclass(frozen=True, slots=True)
class RelationshipSemanticInfo:
    """One validated relationship preserving source-ordered endpoints."""

    name: str
    endpoints: tuple[
        RelationshipSemanticEndpointInfo,
        RelationshipSemanticEndpointInfo,
    ]


@dataclass(frozen=True, slots=True)
class RelationshipTemplateInfo:
    """One checked predicate and the exact declared shapes of its parameters."""

    declaration: RelationshipTemplate
    parameter_shapes: tuple[ShapeDef, ...]


@dataclass(frozen=True, slots=True)
class RelationshipArgumentInfo:
    """One formal parameter bound to an exact existing query input occurrence."""

    parameter: RelationshipParameter
    argument: Expression
    occurrence: Node
    relation: SourceDef | TableDef | QueryDef
    shape: ShapeDef


@dataclass(frozen=True, slots=True)
class RelationshipCallInfo:
    """One predicate use, retained separately from its ordinary scalar expansion."""

    template: RelationshipTemplateInfo
    call: CallExpr
    owner: TableDef | QueryDef
    context: Node
    ordinal: int
    arguments: tuple[RelationshipArgumentInfo, ...]
    expanded: Expression
    mandatory_equalities: tuple[ComparisonExpr, ...]


@dataclass(frozen=True, slots=True)
class SatisfyingResultPredicateInfo:
    """Validated result-predicate facts for one relation ``satisfying:`` clause."""

    clause: SatisfyingClause
    output_expressions: Mapping[str, Expression]
    expression_value_types: Mapping[Expression, ValueType]

    def __post_init__(self) -> None:
        """Copy satisfying predicate facts into immutable mappings."""

        object.__setattr__(
            self,
            "output_expressions",
            _readonly_mapping(self.output_expressions),
        )
        object.__setattr__(
            self,
            "expression_value_types",
            _readonly_mapping(self.expression_value_types),
        )


@dataclass(frozen=True, slots=True)
class LetScopeSemanticInfo:
    """Validated relation-local let binding facts for later compiler stages."""

    clause: LetClause
    bindings: tuple[LetBinding, ...]
    value_types: Mapping[str, ValueType]

    def __post_init__(self) -> None:
        """Copy let binding facts into immutable containers."""

        object.__setattr__(self, "bindings", tuple(self.bindings))
        object.__setattr__(self, "value_types", _readonly_mapping(self.value_types))


@dataclass(frozen=True, slots=True)
class JoinFieldRef:
    """One field of one input occurrence of a JOIN relation."""

    input: int  # input ordinal: 0 = FROM, k = target of JOIN k
    field: str  # field name in that input's row


@dataclass(frozen=True, slots=True)
class JoinInputInfo:
    """One input occurrence of a JOIN relation: the FROM input or a JOIN target."""

    ordinal: int
    binding: str  # FROM: the relation name; JOIN: the `as` name
    relation: SourceDef | TableDef | QueryDef
    clause: JoinClause | None  # None for the FROM input
    visible: bool  # False for SEMI and ANTI targets


@dataclass(frozen=True, slots=True)
class JoinEqualityInfo:
    """One relationship equality of a JOIN, oriented source side first."""

    left: JoinFieldRef  # source side (input < target)
    right: JoinFieldRef  # target side
    left_type: ValueType  # source field type, nullability before this JOIN
    right_type: ValueType  # target field type, its schema's nullability
    comparison: ComparisonExpr  # the relationship conjunct, declared order
    left_operand: DottedNameExpr  # the conjunct operand of the source side
    right_operand: DottedNameExpr  # the conjunct operand of the target side


@dataclass(frozen=True, slots=True)
class JoinInfo:
    """One resolved JOIN clause of a JOIN relation."""

    ordinal: int  # 1-based, source order
    clause: JoinClause
    kind: AuthoredJoinKind
    mode: str  # "M1" | "M2" | "M3" | "M4" | "M5"
    source_input: int  # resolved source occurrence (< target_input)
    source_inferred: bool  # True when `from` was omitted
    target_input: int  # == ordinal in the MVP
    relationship: str | None  # M1, M2, M4: the relationship name
    step: JoinTraversalStep | None  # M2, M4: the `via` step
    equalities: tuple[JoinEqualityInfo, ...]  # oriented source = target; () for M3, M5
    condition: Expression | None  # M3, M4: clause.on_clause.expression (typed)
    null_extends: tuple[int, ...]  # inputs this JOIN null-extends, ascending
    latest: JoinFieldRef | None = None  # an asof JOIN: its joined time field


@dataclass(frozen=True, slots=True)
class RelationJoinsInfo:
    """The resolved JOIN facts of one JOIN-clean single-file relation."""

    inputs: tuple[JoinInputInfo, ...]
    joins: tuple[JoinInfo, ...]
    row_schema: RowSchema  # the tail row: joined=True, keys "binding.field"
    # every resolved NameExpr/DottedNameExpr
    field_reads: Mapping[Expression, JoinFieldRef]

    def __post_init__(self) -> None:
        """Copy the resolved field reads into an immutable mapping."""

        object.__setattr__(self, "field_reads", _readonly_mapping(self.field_reads))


@dataclass(frozen=True, slots=True)
class AnyFieldReadInfo:
    """One read bound to its exact local or captured input occurrence."""

    occurrence: FromClause | JoinClause | AnyExpr
    relation: SourceDef | TableDef | QueryDef
    binding: str
    field_name: str
    value_type: ValueType


@dataclass(frozen=True, slots=True)
class AnyValueSemanticInfo:
    """A checked correlated EXISTS value; it introduces no outer row factor."""

    use: AnyValueInfo
    iterator: SourceDef | TableDef | QueryDef
    input_schema: RowSchema
    predicate: Expression
    field_reads: Mapping[Expression, AnyFieldReadInfo]
    captures: tuple[AnyFieldReadInfo, ...]
    nested_values: tuple[AnyExpr, ...]

    def __post_init__(self) -> None:
        object.__setattr__(self, "field_reads", _readonly_mapping(self.field_reads))


@dataclass(frozen=True, slots=True)
class SemanticModel:
    """Readonly semantic state built incrementally across Phase 2."""

    mode: CheckMode
    type_symbols: Mapping[str, Definition] = field(
        default_factory=lambda: _readonly_mapping()
    )
    callable_symbols: Mapping[str, Definition] = field(
        default_factory=lambda: _readonly_mapping()
    )
    relation_symbols: Mapping[str, Definition] = field(
        default_factory=lambda: _readonly_mapping()
    )
    type_resolutions: Mapping[TypeExpr, ResolvedType] = field(
        default_factory=lambda: _readonly_mapping()
    )
    type_expansions: Mapping[TypeExpr, ResolvedType] = field(
        default_factory=lambda: _readonly_mapping()
    )
    type_nullability: Mapping[TypeExpr, EffectiveNullability] = field(
        default_factory=lambda: _readonly_mapping()
    )
    decimal_precision_scales: Mapping[TypeExpr, DecimalPrecisionScale] = field(
        default_factory=lambda: _readonly_mapping()
    )
    decimal_expression_precision_scales: Mapping[
        Expression,
        DecimalPrecisionScale,
    ] = field(default_factory=lambda: _readonly_mapping())
    source_row_schemas: Mapping[SourceDef, RowSchema] = field(
        default_factory=lambda: _readonly_mapping()
    )
    from_resolutions: Mapping[
        FromClause,
        SourceDef | TableDef | QueryDef,
    ] = field(default_factory=lambda: _readonly_mapping())
    relation_row_schemas: Mapping[TableDef | QueryDef, RowSchema] = field(
        default_factory=lambda: _readonly_mapping()
    )
    expression_value_types: Mapping[Expression, ValueType] = field(
        default_factory=lambda: _readonly_mapping()
    )
    window_expression_analyses: Mapping[
        WindowExpr,
        WindowExpressionAnalysis,
    ] = field(default_factory=lambda: _readonly_mapping())
    aggregate_window_analyses: Mapping[
        WindowExpr,
        AggregateWindowAnalysis,
    ] = field(default_factory=lambda: _readonly_mapping())
    named_window_namespaces: Mapping[
        TableDef | QueryDef,
        ResolvedNamedWindowNamespace,
    ] = field(default_factory=lambda: _readonly_mapping())
    result_predicates: Mapping[
        TableDef | QueryDef,
        SatisfyingResultPredicateInfo,
    ] = field(default_factory=lambda: _readonly_mapping())
    let_scopes: Mapping[
        TableDef | QueryDef,
        LetScopeSemanticInfo,
    ] = field(default_factory=lambda: _readonly_mapping())
    relation_joins: Mapping[
        TableDef | QueryDef,
        RelationJoinsInfo,
    ] = field(default_factory=lambda: _readonly_mapping())
    relationships: tuple[RelationshipSemanticInfo, ...] = ()
    relationship_templates: tuple[RelationshipTemplateInfo, ...] = ()
    relationship_calls: tuple[RelationshipCallInfo, ...] = ()
    existence_generators: tuple[AnyUseInfo, ...] = ()
    any_values: Mapping[AnyExpr, AnyValueSemanticInfo] = field(
        default_factory=lambda: _readonly_mapping()
    )

    def __post_init__(self) -> None:
        """Copy public mapping inputs into immutable mappings."""

        object.__setattr__(self, "type_symbols", _readonly_mapping(self.type_symbols))
        object.__setattr__(
            self,
            "callable_symbols",
            _readonly_mapping(self.callable_symbols),
        )
        object.__setattr__(
            self,
            "relation_symbols",
            _readonly_mapping(self.relation_symbols),
        )
        object.__setattr__(
            self,
            "type_resolutions",
            _readonly_mapping(self.type_resolutions),
        )
        object.__setattr__(
            self,
            "type_expansions",
            _readonly_mapping(self.type_expansions),
        )
        object.__setattr__(
            self,
            "type_nullability",
            _readonly_mapping(self.type_nullability),
        )
        object.__setattr__(
            self,
            "decimal_precision_scales",
            _readonly_mapping(self.decimal_precision_scales),
        )
        object.__setattr__(
            self,
            "decimal_expression_precision_scales",
            _readonly_mapping(self.decimal_expression_precision_scales),
        )
        object.__setattr__(
            self,
            "source_row_schemas",
            _readonly_mapping(self.source_row_schemas),
        )
        object.__setattr__(
            self,
            "from_resolutions",
            _readonly_mapping(self.from_resolutions),
        )
        object.__setattr__(
            self,
            "relation_row_schemas",
            _readonly_mapping(self.relation_row_schemas),
        )
        object.__setattr__(
            self,
            "expression_value_types",
            _readonly_mapping(self.expression_value_types),
        )
        from pietto.semantic.window_semantics import (
            AggregateWindowAnalysis,
            ResolvedNamedWindowNamespace,
            WindowExpressionAnalysis,
        )

        window_analysis_items = tuple(self.window_expression_analyses.items())
        if any(
            type(expression) is not WindowExpr
            or type(analysis) is not WindowExpressionAnalysis
            for expression, analysis in window_analysis_items
        ):
            raise TypeError("window expression analyses must be exact")
        aggregate_window_analysis_items = tuple(self.aggregate_window_analyses.items())
        if any(
            type(expression) is not WindowExpr
            or type(analysis) is not AggregateWindowAnalysis
            for expression, analysis in aggregate_window_analysis_items
        ):
            raise TypeError("aggregate window analyses must be exact")
        if {expression for expression, _ in window_analysis_items} & {
            expression for expression, _ in aggregate_window_analysis_items
        }:
            raise ValueError("a window expression cannot have two analysis families")
        all_window_analysis_items = (
            *window_analysis_items,
            *aggregate_window_analysis_items,
        )
        for expression, analysis in all_window_analysis_items:
            semantic_fact = analysis.semantic_fact
            semantic_expression = semantic_fact.expression
            if (
                semantic_fact.identity != expression.identity
                or semantic_fact.occurrence.span != expression.span
                or semantic_expression.call is not expression.call
                or semantic_expression.nth_direction is not expression.nth_direction
                or semantic_expression.null_treatment is not expression.null_treatment
            ):
                raise ValueError(
                    "window analysis mapping must retain its exact source use"
                )
            if analysis.authored_expression is not expression:
                raise ValueError(
                    "window analysis mapping must retain its exact authored key"
                )
            if expression.use_kind is WindowUseKind.INLINE:
                if semantic_expression is not expression:
                    raise ValueError(
                        "inline window analysis mapping must retain its exact key"
                    )
            else:
                authored = analysis.validated_specification.resolved.authored
                if (
                    authored.span != expression.span
                    or authored.partition_by is not expression.spec.partition_by
                    or authored.order_by is not expression.spec.order_by
                    or authored.frame is not expression.spec.frame
                ):
                    raise ValueError(
                        "named window analysis mapping must retain local authorship"
                    )
            if (
                self.expression_value_types.get(expression)
                is not semantic_fact.result.value_type
            ):
                raise ValueError(
                    "window analysis mapping must retain its exact result type"
                )
        object.__setattr__(
            self,
            "window_expression_analyses",
            _readonly_mapping(self.window_expression_analyses),
        )
        object.__setattr__(
            self,
            "aggregate_window_analyses",
            _readonly_mapping(self.aggregate_window_analyses),
        )
        named_window_namespace_items = tuple(self.named_window_namespaces.items())
        if any(
            type(definition) not in {TableDef, QueryDef}
            or type(namespace) is not ResolvedNamedWindowNamespace
            or namespace.definition is not definition
            or not definition.named_windows
            for definition, namespace in named_window_namespace_items
        ):
            raise TypeError("named window namespaces must retain exact relation owners")
        for expression, analysis in all_window_analysis_items:
            named = analysis.resolved_named_use
            if named is not None and (
                self.named_window_namespaces.get(named.composed.namespace.definition)
                is not named.composed.namespace
            ):
                raise ValueError(
                    "named window analysis must share its exact persisted namespace"
                )
        object.__setattr__(
            self,
            "named_window_namespaces",
            _readonly_mapping(self.named_window_namespaces),
        )
        object.__setattr__(
            self,
            "result_predicates",
            _readonly_mapping(self.result_predicates),
        )
        object.__setattr__(self, "let_scopes", _readonly_mapping(self.let_scopes))
        object.__setattr__(self, "any_values", _readonly_mapping(self.any_values))
        object.__setattr__(
            self,
            "relation_joins",
            _readonly_mapping(self.relation_joins),
        )

    def decimal_precision_scale_for(
        self,
        type_expr: TypeExpr,
    ) -> DecimalPrecisionScale | None:
        """Return validated Decimal precision-scale facts for a type expression."""

        return self.decimal_precision_scales.get(type_expr)

    def decimal_expression_precision_scale_for(
        self,
        expression: Expression,
    ) -> DecimalPrecisionScale | None:
        """Return private Decimal precision-scale facts for a safe expression."""

        return self.decimal_expression_precision_scales.get(expression)


@dataclass(frozen=True, slots=True)
class SemanticResult:
    """A semantic model and its ordered diagnostics.

    ``script`` is the analyzed script, which the model's facts describe:
    the input with every ``def`` call inlined. Later readers such as IR
    lowering take it instead of the parsed script. It is not part of the
    result's value.
    """

    model: SemanticModel
    diagnostics: tuple[Diagnostic, ...]
    script: Script | None = field(default=None, compare=False, repr=False)
