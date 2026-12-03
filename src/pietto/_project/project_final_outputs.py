"""Private Phase-63 final semantic outputs and completion overlay."""

from __future__ import annotations

from pietto._flat_relational_admission import syntax_diagnostics

from collections.abc import Callable, Collection, Iterable, Mapping, Sequence
from dataclasses import InitVar, dataclass, field, replace
from enum import StrEnum
from types import MappingProxyType
from typing import cast

from pietto._project.aggregate_grouped_clause_facts import (
    ProjectAggregateGroupedClauseReadiness,
    ProjectAggregateGroupedClauseReadinessStatus,
    ProjectRelationClauseDependencyFact,
    ProjectRelationClauseDependencyKind,
    _effective_field_let_expression,
    build_project_aggregate_grouped_clause_readiness,
    group_key_links,
    with_single_file_grouping_diagnostics,
)
from pietto._project.let_scope_facts import (
    ProjectLetScopeFactsStatus,
    ProjectRelationLetScopeFacts,
    build_project_relation_let_scope_facts,
    checked_let_values,
)
from pietto._project.project_relationship_predicates import (
    ProjectRelationshipPredicateCatalog,
    ProjectRelationshipPredicateExpression,
    bind_project_no_join_relationship_predicates,
    project_owner_has_relationship_calls,
    select_project_predicate_expression,
)
from pietto._project.model import (
    ProjectRelationRowSchemaReason,
    ProjectRelationRowSchemaState,
    ProjectRelationRowSchemaStatus,
    ProjectRowField,
    ProjectRowFieldNullability,
    ProjectRowFieldProvenance,
    ProjectRowFieldProvenanceKind,
    ProjectRowResultRole,
    ProjectRowSchema,
    ProjectSymbol,
    SCALAR_RESOLVED_TYPE_KINDS,
    _project_direct_relation_row_schema,
    _project_relation_row_schema_state_from_result,
    project_collect_output_field,
)
from pietto._project.module_attribution import (
    ProjectModuleRowFieldIdentity,
    ProjectModuleRowFieldKind,
    _declaration_identity,
)
from pietto._project.module_catalog import ProjectDeclarationOccurrence
from pietto._project.module_resolution import ProjectTypeSourceResolutionSet
from pietto._project.module_semantic_fact_preservation import (
    ProjectModuleCandidateBucketStatus,
    ProjectModuleCollectReadFact,
    ProjectModuleNestedCarryFact,
    ProjectModuleOrderReferenceFact,
    ProjectModuleClauseDependencyFact,
    ProjectModuleFactOccurrenceRole,
    ProjectModuleRelationSemanticFacts,
    ProjectModuleSelectFact,
    ProjectModuleWindowOutputFact,
    _clause_dependency_facts,
    _expression_reference_facts,
    _computed_group_keys,
    _order_expression_reference_facts,
    _project_symbol_for_resolution,
    _window_output_facts,
    _window_project_targets,
    nested_collect_origin,
    nested_reference_facts,
    with_nested_references,
)
from pietto._project.project_completion import (
    ProjectCompletion,
    ProjectCompletionDependency,
    ProjectEffectiveOutputEntry,
    ProjectEffectiveOutputTerminal,
    ProjectEffectiveOutputTerminalReason,
    ProjectExistingEffectiveOutput,
    build_project_joined_completion,
)
from pietto._project.existence_values import (
    any_value_origins,
    expression_has_any_values,
    ProjectAnyField,
    ProjectAnyLetValue,
    ProjectAnyValue,
    analyze_any_values,
    validate_any_values,
)
from pietto._project.project_current_joins import ProjectCurrentJoinRegion
from pietto._project.project_join_conditions import (
    ProjectJoinCondition,
    ProjectJoinConditionSet,
    ProjectJoinConditionCompletion,
    rebuild_project_join_condition,
)
from pietto._project.project_current_join_inputs import (
    ProjectCurrentInputAuthority,
    ProjectCurrentInputField,
    ProjectCurrentSourceField,
    ProjectCurrentBindingInput,
    ProjectCurrentJoinInputScope,
    ProjectCurrentPreMatchInputs,
    ProjectCurrentMaterializedInput,
    ProjectCurrentJoinInputFailure,
)
from pietto._project.project_ir_construction import ProjectIRAllocationState
from pietto._project.module_carrier import ProjectCompilationMode
from pietto._project.project_query_block import (
    ProjectConcreteQueryBlock,
    ProjectCurrentJoinedRowSource,
    ProjectQueryBlockOwnerBridge,
)
from pietto._project.project_joined_row_semantics import (
    ProjectConcreteJoinedRowSemantics,
    ProjectNonConcreteJoinedRowSemantics,
    _canonical_field,
)
from pietto._project.project_ir_relational_properties import (
    ProjectIRProvidedIntrinsicGrain,
    ProjectIROutputRelationalProperties,
    ProjectIROutputValueClass,
    ProjectIROutputFieldOccurrence,
    _field_occurrences,
    grouped_key_classes,
    limit_at_most_one,
    with_at_most_one_row,
    with_distinct_row_key,
    _singleton_classes,
    _projection_classes_from_sources,
    _image_keys_and_fds,
    _compile_output_fd_index,
    _key_fds,
    ProjectIROutputValueClassSet,
    ProjectIROutputDeterminationStatus,
    ProjectIROutputDeterminationResult,
    strictly_determines_output,
    transfer_set_properties,
    distinct_output_grain,
)
from pietto._project.project_ir import (
    ProjectIRPlanNodeOccurrence,
    ProjectIRRelationAnchor,
)
from pietto._project.project_ir_operators import ProjectIRLogicalOperatorKind
from pietto._project.project_ir_evaluation_context import (
    ProjectIRGroupedEvaluationContext,
)
from pietto._project.project_grain import (
    ProjectDistinctGrainOrigin,
    ProjectSetGrainOrigin,
    ProjectGrainOriginAuthority,
    ProjectGrainBasisState,
    ProjectGrainDomainFactor,
    ProjectGroupedGrainFactorIdentity,
    ProjectGrainDependencyFact,
)
from pietto._project.project_values import ProjectValuesColumn, ProjectValuesRelation
from pietto._project.project_table_function import ProjectTableFunctionRelation
from pietto._project.project_unnest import ProjectUnnestColumn, ProjectUnnestRelation
from pietto._project.project_set_operations import (
    ProjectSetInputScope,
    ProjectSetOperandUse,
    ProjectSetOperation,
    ProjectSetColumn,
    ProjectSetFailure,
    ProjectSetFailureReason,
    set_diagnostic,
)
from pietto._project.project_row_equivalence import (
    ProjectRowEquivalence,
    ProjectRowEquivalenceInput,
    ProjectRowEquivalenceField,
    compatible_row_types,
)
from pietto._project.project_relationship_uses import ProjectJoinUseState
from pietto._project.project_joined_aggregation import (
    ProjectConcreteJoinedAggregation,
    ProjectJoinedAggregateIssue,
    ProjectJoinedAggregationMode,
    ProjectJoinedAggregateOccurrence,
    ProjectJoinedComputedGroupKeyOccurrence,
    ProjectJoinedGroupKeyOccurrence,
    ProjectJoinedSelectedOutputIssueKind,
    ProjectJoinedStageOutputOccurrence,
    ProjectJoinedStageOutputRole,
    ProjectNonConcreteJoinedAggregation,
    _mode,
)
from pietto._project.project_joined_qualify import (
    ProjectConcreteJoinedQualify,
    ProjectJoinedQualifyResult,
    ProjectJoinedQualifySet,
    ProjectNonConcreteJoinedQualify,
    _ProjectQualifyPredicateAnalysis,
    _ProjectQualifyPredicateNonConcreteReason,
    _analyze_qualify_predicate,
    _qualify_operands,
    _qualify_reference_diagnostic,
    build_project_joined_tail,
)
from pietto._project.project_joined_row_filter import (
    ProjectConcreteJoinedRowFilter,
    ProjectJoinedRowFilterSet,
    ProjectNonConcreteJoinedRowFilter,
    build_project_joined_row_filter,
    ProjectJoinedRowRetentionEffect,
    _SQL_ROW_RETENTION_EFFECTS,
)
from pietto._project.project_joined_windows import (
    ProjectJoinedWindowInputBinding,
    ProjectSelectedWindowResultBinding,
)
from pietto._project.project_scalar_bindings import (
    ProjectJoinedScalarBindingEnvironment,
    resolve_project_joined_scalar_reference,
)
from pietto._project.project_scalar_namespaces import (
    ProjectConcreteJoinedNamespaceExpression,
    ProjectJoinedLetReferenceResolution,
    ProjectJoinedNamespaceExpressionResult,
    ProjectJoinedScalarNamespace,
    ProjectNonConcreteJoinedLetNamespaces,
    ProjectNonConcreteJoinedNamespaceExpression,
    analyze_project_joined_namespace_expression,
    resolve_project_joined_namespace_reference,
)
from pietto._project.project_scalar_references import (
    ProjectScalarReferenceOccurrence,
    ProjectScalarReferenceResolution,
    ProjectScalarEnvironmentField,
    _source_field_parts,
)
from pietto._project.row_expression_schema import (
    _project_nullability,
    _project_resolved_type,
)
from pietto._project.row_expression_type_facts import (
    admits_nested_carry,
    is_nested_relation_field,
    nested_distinct_diagnostic,
    nested_reference_diagnostic,
    nested_set_operand_diagnostic,
    scalar_field_reference_leaves,
    project_row_field_to_semantic_value_type,
    project_row_schema_to_semantic_row_schema,
    reads_collected_list,
    without_nested_window_refusal,
)
from pietto.ast_nodes import (
    AnyExpr,
    CallExpr,
    CapturedFieldExpr,
    CollectRelationExpr,
    RelationExistsExpr,
    RelationMembershipExpr,
    RelationScalarExpr,
    DistinctClause,
    SetRelationDef,
    TableFunctionRelationDef,
    UnnestRelationDef,
    ValuesRelationDef,
    SetOperationKind,
    SetOperationQuantifier,
    AuthoredJoinKind,
    DottedNameExpr,
    Expression,
    LimitClause,
    LiteralExpr,
    NameExpr,
    OrderByClause,
    OrderItem,
    QualifyClause,
    QueryDef,
    Script,
    SelectItem,
    SourceDef,
    TableDef,
    WindowExpr,
    WindowUseKind,
)
from pietto.errors import Diagnostic, Severity, SourceLocation
from pietto.semantic import predicate_checks as semantic_predicates
from pietto.semantic.aggregates import (
    child_expressions,
    contains_semantic_aggregate,
    invalid_context_diagnostic,
)
from pietto.semantic.analyzer import _diagnostic_order
from pietto.semantic.expressions import (
    _UNKNOWN_VALUE_TYPE,
    _is_bare_constant,
    _order_key_diagnostic,
    _window_expressions,
    _window_literal_range_diagnostics,
    append_order_key_diagnostics,
    append_qualify_diagnostics,
    infer_row_expression,
    let_value,
    order_output_ambiguity,
    order_output_ambiguity_diagnostic,
    unknown_explained,
)
from pietto._project.row_expression_type_facts import (
    scalar_read_types_within,
    add_shape_typed_diagnostics,
)
from pietto.semantic.group_by import (
    _grouped_order_by_unsupported_diagnostic,
    _non_grouped_projection_diagnostic,
    _scalar_grouped_projection_diagnostic,
)
from pietto.semantic.model import (
    CheckMode,
    RowField,
    RowSchema,
    TypeKind,
    ValueType,
    ValueTypeKind,
)
from pietto.semantic.relation_schemas import (
    _duplicate_projection_diagnostic,
    _projection_output_name,
    _unnamed_projection_diagnostic,
)
from pietto.semantic.relation_limits import MAX_RELATION_LIMIT, check_relation_limits
from pietto.semantic.satisfying import no_group_satisfying_diagnostic
from pietto.semantic.window_analysis import (
    _NO_GROUP_HIDDEN_WINDOW,
    analyze_window_computation,
    analyze_window_expression,
)
from pietto.semantic.window_input_analysis import (
    WindowInputBinding,
    WindowInputOriginKind,
    WindowInputScope,
    WindowInputScopeKind,
    build_window_input_scope,
    computed_let_names,
)
from pietto.semantic.window_semantics import (
    NamedWindowResolutionFailure,
    ResolvedNamedWindowNamespace,
    AggregateWindowComputation,
    WindowComputationAnalysis,
    WindowComputationUnsupported,
)

from pietto._project.window_semantics import (
    WindowDependencyRole,
    window_dependency_sources,
)
from pietto.ast_nodes import LetBinding

__all__: tuple[str, ...] = ()

# A hidden window's concrete kernel result: a window function's, or an
# aggregate's over a window.
_CONCRETE_COMPUTATIONS = frozenset(
    {WindowComputationAnalysis, AggregateWindowComputation}
)

_DerivedRelation = TableDef | QueryDef


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectDistinctFullRowUniqueness:
    """NULL-equal full-row uniqueness; neither a smaller key nor cardinality."""

    distinct: ProjectDistinct = field(repr=False)
    nulls_equal: bool = field(default=True, init=False)

    @property
    def fields(self) -> tuple[ProjectCompletedOutputField, ...]:
        return self.distinct.fields

    @property
    def equivalence(self) -> ProjectRowEquivalence:
        return self.distinct.equivalence


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectDistinct:
    """One authored quotient; repeated operators retain separate authority."""

    owner: ProjectDeclarationOccurrence = field(repr=False)
    clause: DistinctClause
    root: ProjectFinalOutputRoot = field(repr=False)
    fields: tuple[ProjectCompletedOutputField, ...] = field(repr=False)
    types: ProjectTypeSourceResolutionSet = field(repr=False)
    equivalence: ProjectRowEquivalence = field(init=False, repr=False)
    ordering: ProjectRelationOrdering | None = field(repr=False)
    order_proofs: tuple[object, ...] = field(repr=False)
    input_domain: ProjectCompletedRowDomain = field(repr=False)
    global_input: bool
    origin: ProjectDistinctGrainOrigin = field(init=False)
    uniqueness: ProjectDistinctFullRowUniqueness = field(init=False)

    def __post_init__(self) -> None:
        object.__setattr__(
            self,
            "equivalence",
            ProjectRowEquivalence(fields=self.fields, types=self.types),
        )
        definition = self.owner.definition
        if (
            not isinstance(definition, (TableDef, QueryDef))
            or definition.distinct_clause is not self.clause
            or type(self.equivalence) is not ProjectRowEquivalence
            or self.equivalence.fields is not self.fields
            or not self.equivalence.supported
            or len(self.fields) != len(definition.select_items)
            or any(item.owner is not self.owner for item in self.fields)
            or type(self.global_input) is not bool
        ):
            raise ValueError("DISTINCT requires exact authored visible-row authority.")
        if type(self.root) is ProjectConcreteJoinedQualify:
            base_entry = self.root.window_stage.input_aggregation.input_filter.entry
        elif type(self.root) is ProjectConcreteNoJoinReplay:
            base_entry = self.root.base_entry
        else:
            raise TypeError("DISTINCT requires an exact completed projection root.")
        _validate_projection_domain(
            self.owner, base_entry, self.root, self.input_domain
        )
        if any(
            not _completed_field_source_is_rooted(item.source, self.root)
            for item in self.fields
        ):
            raise ValueError("DISTINCT field sources must retain their exact root.")
        if (definition.order_by_clause is None) != (self.ordering is None) or (
            self.ordering is not None
            and (
                self.ordering.owner is not self.owner
                or self.ordering.clause is not definition.order_by_clause
                or any(
                    not _relation_order_source_is_rooted(item.source, self.root)
                    for item in self.ordering.items
                )
            )
        ):
            raise ValueError("DISTINCT ORDER requires exact authored/source roots.")
        _validate_distinct_projection(self.root, self.fields)
        if self.global_input != _distinct_global_input(self.root, self.input_domain):
            raise ValueError("DISTINCT requires exact input cardinality evidence.")
        _validate_distinct_order_proofs(self)
        object.__setattr__(self, "origin", ProjectDistinctGrainOrigin(witness=self))
        object.__setattr__(
            self, "uniqueness", ProjectDistinctFullRowUniqueness(distinct=self)
        )


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectDistinctUnsupported:
    """Complete offending-field evidence with no quotient or uniqueness proof."""

    equivalence: ProjectRowEquivalence
    diagnostics: tuple[Diagnostic, ...] = field(init=False)

    def __post_init__(self) -> None:
        if self.equivalence.supported:
            raise ValueError(
                "Unsupported DISTINCT requires unsupported field evidence."
            )
        diagnostics = []
        for evidence in self.equivalence.evidence:
            if evidence.reason is None:
                continue
            selected = evidence.selected
            if not isinstance(selected, ProjectCompletedOutputField):
                raise TypeError(
                    "SELECT DISTINCT diagnostics require selected field evidence."
                )
            expression = selected.item.expression
            if is_nested_relation_field(selected.field):
                # A collected relation has no equality (PIE-S2805), and its
                # type has no public name.
                diagnostics.append(
                    nested_distinct_diagnostic(expression)
                    if type(expression) is CollectRelationExpr
                    else nested_reference_diagnostic(
                        expression, _derived_definition(selected.owner)
                    )
                )
                continue
            span = expression.span
            diagnostics.append(
                Diagnostic(
                    code="PIE-S2339",
                    severity=Severity.ERROR,
                    message=f"DISTINCT field '{selected.output_name}' of type '{selected.field.resolved_type.name}' has unsupported row equivalence: {evidence.reason.value}.",
                    location=SourceLocation(
                        path=span.path,
                        line=span.line,
                        column=span.column,
                        end_line=span.end_line,
                        end_column=span.end_column,
                    ),
                )
            )
        object.__setattr__(self, "diagnostics", tuple(diagnostics))


class ProjectCompletedRowDomainKind(StrEnum):
    """Semantic result-row postures without a new normative grain graph."""

    PRESERVED = "preserved"
    GROUPED = "grouped"
    GLOBAL = "global"
    DISTINCT = "distinct"
    SET = "set"
    VALUES = "values"


type ProjectPreservedRowDomainAuthority = (
    ProjectIRProvidedIntrinsicGrain | ProjectCompletedRowDomain
)
type ProjectGroupedRowDomainBasis = (
    ProjectJoinedGroupKeyOccurrence
    | ProjectJoinedComputedGroupKeyOccurrence
    | ProjectRelationClauseDependencyFact
)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedRowDomain:
    """One explicit final semantic row-domain posture."""

    kind: ProjectCompletedRowDomainKind
    distinct: ProjectDistinct | None = field(default=None, repr=False)
    set_origin: ProjectSetGrainOrigin | None = field(default=None, repr=False)
    preserved: ProjectPreservedRowDomainAuthority | None = field(
        default=None,
        repr=False,
        compare=False,
        hash=False,
    )
    grouped_basis: tuple[ProjectGroupedRowDomainBasis, ...] = field(
        default=(),
        repr=False,
        compare=False,
        hash=False,
    )

    def __post_init__(self) -> None:
        if type(self.kind) is not ProjectCompletedRowDomainKind:
            raise TypeError("Completed row domain requires an exact posture.")
        if type(self.grouped_basis) is not tuple or any(
            type(item)
            not in {
                ProjectJoinedGroupKeyOccurrence,
                ProjectJoinedComputedGroupKeyOccurrence,
                ProjectRelationClauseDependencyFact,
            }
            for item in self.grouped_basis
        ):
            raise TypeError("Grouped row-domain basis must retain exact occurrences.")
        if self.kind is ProjectCompletedRowDomainKind.SET:
            if (
                type(self.set_origin) is not ProjectSetGrainOrigin
                or self.distinct is not None
                or self.preserved is not None
                or self.grouped_basis
            ):
                raise ValueError("Set row domain requires exact operation provenance.")
            return
        if self.set_origin is not None:
            raise ValueError("Non-set row domains cannot carry a set origin.")
        if self.kind is ProjectCompletedRowDomainKind.VALUES:
            if (
                self.distinct is not None
                or self.preserved is not None
                or self.grouped_basis
            ):
                raise ValueError("VALUES row domain has no inherited row authority.")
            return
        if self.distinct is not None:
            expected = (
                ProjectCompletedRowDomainKind.GLOBAL
                if self.distinct.global_input
                else ProjectCompletedRowDomainKind.DISTINCT
            )
            if (
                self.kind is not expected
                or self.preserved is not None
                or self.grouped_basis
            ):
                raise ValueError(
                    "DISTINCT row domain requires its exact quotient witness."
                )
            return
        if self.kind is ProjectCompletedRowDomainKind.DISTINCT:
            raise ValueError("DISTINCT row domain requires an authored witness.")
        if self.kind is ProjectCompletedRowDomainKind.PRESERVED:
            if (
                type(self.preserved)
                not in {
                    ProjectIRProvidedIntrinsicGrain,
                    ProjectCompletedRowDomain,
                }
                or self.grouped_basis
            ):
                raise ValueError("Preserved row domain requires one exact authority.")
        elif self.kind is ProjectCompletedRowDomainKind.GROUPED:
            if self.preserved is not None or not self.grouped_basis:
                raise ValueError(
                    "Grouped row domain requires exact group-key evidence."
                )
        elif self.preserved is not None or self.grouped_basis:
            raise ValueError("GLOBAL row domain has no inherited or grouped factors.")


class ProjectNoJoinScalarStatus(StrEnum):
    """Availability of one replayed no-JOIN scalar expression."""

    CONCRETE = "concrete"
    TYPE_NON_CONCRETE = "type_non_concrete"


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNoJoinScalarExpression:
    """One no-JOIN expression analyzed once through the existing scalar kernel."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    input_schema: ProjectRowSchema = field(
        repr=False,
        compare=False,
        hash=False,
    )
    let_scope: ProjectRelationLetScopeFacts = field(
        repr=False,
        compare=False,
        hash=False,
    )
    expression: Expression = field(repr=False, compare=False, hash=False)
    status: ProjectNoJoinScalarStatus
    value_type: ValueType | None = None
    value_types: Mapping[Expression, ValueType] = field(
        default_factory=dict,
        repr=False,
        compare=False,
        hash=False,
    )
    diagnostics: tuple[Diagnostic, ...] = ()
    existence_values: tuple[ProjectAnyValue, ...] = ()
    predicate_expression: ProjectRelationshipPredicateExpression | None = field(
        default=None, repr=False
    )

    @property
    def normalized_expression(self) -> Expression:
        record = self.predicate_expression
        if record is None:
            return self.expression
        if record.owner is not self.owner or record.authored is not self.expression:
            raise ValueError(
                "No-JOIN predicate normalization requires exact authored ownership."
            )
        return record.expression

    def __post_init__(self) -> None:
        validate_any_values(
            self.owner, self.normalized_expression, self.existence_values
        )
        if (
            type(self.owner) is not ProjectDeclarationOccurrence
            or type(self.input_schema) is not ProjectRowSchema
            or type(self.let_scope) is not (ProjectRelationLetScopeFacts)
        ):
            raise TypeError("No-JOIN scalar analysis requires exact replay roots.")
        if (
            not isinstance(self.expression, Expression)
            or type(self.status) is not ProjectNoJoinScalarStatus
        ):
            raise TypeError("No-JOIN scalar analysis requires exact expression state.")
        if type(self.diagnostics) is not tuple or any(
            type(diagnostic) is not Diagnostic for diagnostic in self.diagnostics
        ):
            raise TypeError("No-JOIN scalar diagnostics must be exact.")
        normalized = self.normalized_expression
        value_types = MappingProxyType(dict(self.value_types))
        object.__setattr__(self, "value_types", value_types)
        if self.status is ProjectNoJoinScalarStatus.CONCRETE:
            valid = (
                type(self.value_type) is ValueType
                and self.value_type.kind is ValueTypeKind.KNOWN
                and value_types.get(self.expression) is self.value_type
                and value_types.get(normalized) is self.value_type
                and not any(
                    diagnostic.severity is Severity.ERROR
                    for diagnostic in self.diagnostics
                )
            )
        else:
            valid = type(self.value_type) is ValueType and (
                self.value_type.kind is ValueTypeKind.UNKNOWN
                or any(
                    diagnostic.severity is Severity.ERROR
                    for diagnostic in self.diagnostics
                )
            )
        if not valid:
            raise ValueError("No-JOIN scalar status lost its causal evidence.")


class ProjectNoJoinWhereKind(StrEnum):
    ABSENT = "absent"
    AUTHORED_WHERE = "authored_where"


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectConcreteNoJoinWhere:
    """One absent or known-Bool no-JOIN WHERE replay."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    kind: ProjectNoJoinWhereKind
    expression_analysis: ProjectNoJoinScalarExpression | None = field(
        default=None,
        repr=False,
        compare=False,
        hash=False,
    )
    diagnostics: tuple[Diagnostic, ...] = ()
    retention_effects: tuple[ProjectJoinedRowRetentionEffect, ...] = ()

    def __post_init__(self) -> None:
        definition = _derived_definition(self.owner)
        if type(self.kind) is not ProjectNoJoinWhereKind:
            raise TypeError("No-JOIN WHERE requires an exact kind.")
        if self.kind is ProjectNoJoinWhereKind.ABSENT:
            if definition.where_clause is not None or any(
                (
                    self.expression_analysis is not None,
                    self.diagnostics,
                    self.retention_effects,
                )
            ):
                raise ValueError("Absent no-JOIN WHERE cannot manufacture evidence.")
            return
        analysis = self.expression_analysis
        if (
            definition.where_clause is None
            or type(analysis) is not ProjectNoJoinScalarExpression
            or analysis.expression is not definition.where_clause.expression
            or analysis.status is not ProjectNoJoinScalarStatus.CONCRETE
            or analysis.value_type is None
            or analysis.value_type.resolved_type.name != "Bool"
            or self.diagnostics != analysis.diagnostics
            or any(
                diagnostic.severity is Severity.ERROR for diagnostic in self.diagnostics
            )
            or self.retention_effects is not _SQL_ROW_RETENTION_EFFECTS
        ):
            raise ValueError("Authored no-JOIN WHERE requires exact Bool authority.")


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNoJoinGroupedOutput:
    """One exact current helper-owned grouped/global selected result."""

    readiness: ProjectAggregateGroupedClauseReadiness = field(
        repr=False,
        compare=False,
        hash=False,
    )
    select_fact: ProjectModuleSelectFact = field(
        repr=False,
        compare=False,
        hash=False,
    )
    field: ProjectRowField

    def __post_init__(self) -> None:
        schema = self.readiness.finalization.state.schema
        if (
            type(self.readiness) is not ProjectAggregateGroupedClauseReadiness
            or type(self.select_fact) is not ProjectModuleSelectFact
            or type(self.field) is not ProjectRowField
            or schema is None
            or self.select_fact.output_name is None
            or schema.fields.get(self.select_fact.output_name) is not self.field
            or self.field.result_role
            not in {
                ProjectRowResultRole.GROUP_KEY,
                ProjectRowResultRole.AGGREGATE_RESULT,
            }
        ):
            raise ValueError("No-JOIN grouped output requires exact helper authority.")


@dataclass(frozen=True, slots=True, kw_only=True, eq=False, repr=False)
class ProjectNoJoinWindowInput:
    """Construction-time correspondence shared by hidden inputs and outer QUALIFY."""

    owner: ProjectDeclarationOccurrence
    scope: WindowInputScope
    input_schema: ProjectRowSchema
    let_scope: ProjectRelationLetScopeFacts
    base_schema: ProjectRowSchema
    targets: tuple[ProjectRowField | LetBinding | SelectItem, ...]

    def __post_init__(self) -> None:
        if (
            type(self.owner) is not ProjectDeclarationOccurrence
            or type(self.scope) is not WindowInputScope
            or type(self.input_schema) is not ProjectRowSchema
            or type(self.let_scope) is not ProjectRelationLetScopeFacts
            or type(self.base_schema) is not ProjectRowSchema
            or self.let_scope.definition is not self.owner.definition
            or self.let_scope.input_schema is not self.input_schema
            or type(self.targets) is not tuple
            or len(self.targets) != len(self.scope.bindings)
        ):
            raise ValueError(
                "No-JOIN window input requires its exact construction roots."
            )
        for binding, target in zip(self.scope.bindings, self.targets, strict=True):
            if binding.origin is WindowInputOriginKind.UPSTREAM_FIELD:
                members = self.input_schema.fields.values()
            elif binding.origin is WindowInputOriginKind.LET_BINDING:
                members = self.let_scope.bindings
            else:
                members = _derived_definition(self.owner).select_items
            if not any(target is member for member in members):
                raise ValueError("No-JOIN window target is outside its Project input.")


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNoJoinHiddenWindowInputUse:
    """One preparation lookup, including a retained unresolved attempt."""

    context: ProjectNoJoinWindowInput = field(repr=False)
    hidden: WindowExpr = field(repr=False)
    expression: Expression = field(repr=False)
    role: WindowDependencyRole
    global_ordinal: int
    role_ordinal: int
    binding: WindowInputBinding | None = field(repr=False)
    target: ProjectRowField | LetBinding | SelectItem | None = field(repr=False)

    def __post_init__(self) -> None:
        if (
            type(self.context) is not ProjectNoJoinWindowInput
            or type(self.hidden) is not WindowExpr
            or type(self.role) is not WindowDependencyRole
            or type(self.global_ordinal) is not int
            or self.global_ordinal < 0
            or type(self.role_ordinal) is not int
            or self.role_ordinal < 0
        ):
            raise ValueError(
                "Hidden window input use requires exact roots and ordinals."
            )
        if self.role is WindowDependencyRole.RELATION_INPUT:
            if (
                self.expression is not self.hidden.call
                or self.binding is not None
                or self.target is not None
            ):
                raise ValueError(
                    "Hidden relation membership cannot invent a field binding."
                )
        elif type(self.expression) not in {NameExpr, DottedNameExpr}:
            raise ValueError("Hidden field preparation requires a direct reference.")
        elif self.binding is None:
            if self.target is not None:
                raise ValueError(
                    "An unresolved hidden input cannot have a Project target."
                )
        else:
            matches = tuple(
                target
                for binding, target in zip(
                    self.context.scope.bindings, self.context.targets, strict=True
                )
                if binding is self.binding
            )
            if len(matches) != 1 or matches[0] is not self.target:
                raise ValueError(
                    "Hidden binding requires its original Project correspondence."
                )


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNoJoinHiddenWindowComputation:
    """One occurrence-neutral hidden inline window attempt."""

    scope: WindowInputScope = field(repr=False, compare=False, hash=False)
    expression: WindowExpr = field(repr=False, compare=False, hash=False)
    analysis: (
        WindowComputationAnalysis
        | AggregateWindowComputation
        | WindowComputationUnsupported
        | None
    )
    value_types: Mapping[Expression, ValueType] = field(
        default_factory=dict,
        repr=False,
        compare=False,
        hash=False,
    )
    diagnostics: tuple[Diagnostic, ...] = ()

    input_context: ProjectNoJoinWindowInput | None = field(
        default=None, init=False, repr=False
    )
    input_uses: tuple[ProjectNoJoinHiddenWindowInputUse, ...] | None = field(
        default=None, init=False, repr=False
    )
    _construction: InitVar[
        tuple[
            ProjectNoJoinWindowInput,
            tuple[ProjectNoJoinHiddenWindowInputUse, ...] | None,
        ]
        | None
    ] = None

    def __post_init__(self, _construction) -> None:
        if type(self.scope) is not WindowInputScope or type(self.expression) is not (
            WindowExpr
        ):
            raise TypeError("Hidden replay window requires exact scope and AST.")
        if type(self.analysis) not in {
            WindowComputationAnalysis,
            AggregateWindowComputation,
            WindowComputationUnsupported,
            type(None),
        }:
            raise TypeError("Hidden replay window requires a closed kernel result.")
        if type(self.diagnostics) is not tuple or any(
            type(diagnostic) is not Diagnostic for diagnostic in self.diagnostics
        ):
            raise TypeError("Hidden replay diagnostics must be exact.")
        object.__setattr__(
            self,
            "value_types",
            MappingProxyType(dict(self.value_types)),
        )
        if self.expression.use_kind is not WindowUseKind.INLINE:
            if self.analysis is not None or self.value_types or self.diagnostics:
                raise ValueError("Hidden named window rejection cannot invent a site.")
        elif self.analysis is None:
            raise ValueError("Hidden inline window requires a kernel result.")
        elif isinstance(
            self.analysis, (WindowComputationAnalysis, AggregateWindowComputation)
        ) and (
            self.analysis.expression is not self.expression
            or self.analysis.result.value_type is None
        ):
            raise ValueError("Concrete hidden window lost its exact result type.")

        if _construction is not None:
            context, uses = _construction
            if context.scope is not self.scope or (
                uses is not None
                and (
                    type(uses) is not tuple
                    or any(
                        use.context is not context
                        or use.hidden is not self.expression
                        or use.global_ordinal != i
                        or type(use.global_ordinal) is not int
                        for i, use in enumerate(uses)
                    )
                )
            ):
                raise ValueError(
                    "Hidden preparation must retain its original scope and use."
                )
            object.__setattr__(self, "input_context", context)
            object.__setattr__(self, "input_uses", uses)

    @property
    def value_type(self) -> ValueType | None:
        if not isinstance(
            self.analysis, (WindowComputationAnalysis, AggregateWindowComputation)
        ):
            return None
        return self.analysis.result.value_type


type ProjectNoJoinQualifyCandidate = WindowInputBinding | ProjectModuleWindowOutputFact


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNoJoinQualifyReferenceResolution:
    """One no-JOIN QUALIFY reference and its complete cross-domain bucket."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    scope: WindowInputScope = field(repr=False, compare=False, hash=False)
    selected_windows: tuple[ProjectModuleWindowOutputFact, ...] = field(
        repr=False,
        compare=False,
        hash=False,
    )
    expression: NameExpr | DottedNameExpr = field(
        repr=False,
        compare=False,
        hash=False,
    )
    candidates: tuple[ProjectNoJoinQualifyCandidate, ...]
    status: ProjectModuleCandidateBucketStatus = field(init=False)
    target: ProjectNoJoinQualifyCandidate | None = field(init=False)

    def __post_init__(self) -> None:
        if (
            type(self.owner) is not ProjectDeclarationOccurrence
            or type(self.scope) is not WindowInputScope
            or type(self.expression)
            not in {
                NameExpr,
                DottedNameExpr,
            }
        ):
            raise TypeError("No-JOIN QUALIFY resolution requires exact roots.")
        if type(self.selected_windows) is not tuple or any(
            type(item) is not ProjectModuleWindowOutputFact
            for item in self.selected_windows
        ):
            raise TypeError("Selected replay windows must be exact occurrences.")
        if self.candidates != _no_join_qualify_candidates(
            self.owner,
            self.scope,
            self.selected_windows,
            self.expression,
        ):
            raise ValueError("No-JOIN QUALIFY candidates must be complete and ordered.")
        status = (
            ProjectModuleCandidateBucketStatus.ABSENT
            if not self.candidates
            else (
                ProjectModuleCandidateBucketStatus.CONCRETE
                if len(self.candidates) == 1
                else ProjectModuleCandidateBucketStatus.AMBIGUOUS
            )
        )
        object.__setattr__(self, "status", status)
        object.__setattr__(
            self,
            "target",
            self.candidates[0] if len(self.candidates) == 1 else None,
        )


class ProjectNoJoinQualifyKind(StrEnum):
    ABSENT = "absent"
    AUTHORED_QUALIFY = "authored_qualify"


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNoJoinQualify:
    """One replayed no-JOIN QUALIFY result delegated to the shared kernel."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    kind: ProjectNoJoinQualifyKind
    mode: ProjectJoinedAggregationMode
    scope: WindowInputScope = field(repr=False, compare=False, hash=False)
    selected_windows: tuple[ProjectModuleWindowOutputFact, ...]
    clause: QualifyClause | None = field(default=None, repr=False, compare=False)
    references: tuple[ProjectNoJoinQualifyReferenceResolution, ...] = ()
    hidden_attempts: tuple[ProjectNoJoinHiddenWindowComputation, ...] = ()
    predicate: _ProjectQualifyPredicateAnalysis | None = field(
        default=None,
        repr=False,
        compare=False,
        hash=False,
    )

    input_context: ProjectNoJoinWindowInput | None = field(
        default=None, init=False, repr=False
    )
    _construction: InitVar[ProjectNoJoinWindowInput | None] = None

    def __post_init__(self, _construction) -> None:
        if _construction is not None:
            if (
                _construction.owner is not self.owner
                or _construction.scope is not self.scope
            ):
                raise ValueError(
                    "QUALIFY input correspondence requires its original scope."
                )
            object.__setattr__(self, "input_context", _construction)
        definition = _derived_definition(self.owner)
        if (
            type(self.kind) is not ProjectNoJoinQualifyKind
            or type(self.mode) is not ProjectJoinedAggregationMode
            or type(self.scope) is not WindowInputScope
        ):
            raise TypeError("No-JOIN QUALIFY requires exact replay authority.")
        if type(self.selected_windows) is not tuple or any(
            type(item) is not ProjectModuleWindowOutputFact
            for item in self.selected_windows
        ):
            raise TypeError("No-JOIN QUALIFY windows must be exact.")
        expected_scope_kind = (
            WindowInputScopeKind.ROW
            if self.mode is ProjectJoinedAggregationMode.ABSENT
            else WindowInputScopeKind.GROUPED_RESULT
        )
        if self.scope.kind is not expected_scope_kind or (
            self.mode is ProjectJoinedAggregationMode.GLOBAL and self.selected_windows
        ):
            raise ValueError("No-JOIN QUALIFY scope must match its exact stage mode.")
        if self.kind is ProjectNoJoinQualifyKind.ABSENT:
            if any(
                (
                    definition.qualify_clause is not None,
                    self.clause is not None,
                    self.references,
                    self.hidden_attempts,
                    self.predicate is not None,
                )
            ):
                raise ValueError("Absent no-JOIN QUALIFY cannot manufacture evidence.")
            return
        if (
            type(self.clause) is not QualifyClause
            or self.clause is not definition.qualify_clause
            or type(self.predicate) is not _ProjectQualifyPredicateAnalysis
            or self.predicate.clause is not self.clause
        ):
            raise ValueError("Authored no-JOIN QUALIFY requires the shared kernel.")
        operands = _qualify_operands(self.clause.expression)
        reference_operands = tuple(
            operand
            for operand in operands
            if type(operand) in {NameExpr, DottedNameExpr}
        )
        hidden_operands = tuple(
            operand for operand in operands if type(operand) is WindowExpr
        )
        if len(self.references) != len(reference_operands) or any(
            resolution.expression is not expression
            or resolution.owner is not self.owner
            or resolution.scope is not self.scope
            or resolution.selected_windows is not self.selected_windows
            for resolution, expression in zip(
                self.references,
                reference_operands,
                strict=True,
            )
        ):
            raise ValueError("No-JOIN QUALIFY references lost source order.")
        if len(self.hidden_attempts) != len(hidden_operands) or any(
            attempt.expression is not expression or attempt.scope is not self.scope
            for attempt, expression in zip(
                self.hidden_attempts,
                hidden_operands,
                strict=True,
            )
        ):
            raise ValueError("No-JOIN hidden windows lost source order.")
        _validate_no_join_qualify_predicate(self)

    @property
    def concrete(self) -> bool:
        return self.predicate is None or self.predicate.reason is None


type ProjectCompletedOutputSource = (
    ProjectConcreteJoinedNamespaceExpression
    | ProjectJoinedStageOutputOccurrence
    | ProjectSelectedWindowResultBinding
    | ProjectNoJoinScalarExpression
    | ProjectNoJoinGroupedOutput
    | ProjectModuleWindowOutputFact
    | ProjectModuleCollectReadFact
    | ProjectModuleNestedCarryFact
)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedOutputField:
    """One final selected occurrence with canonical module field identity."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    select_fact: ProjectModuleSelectFact = field(
        repr=False,
        compare=False,
        hash=False,
    )
    selected_output_ordinal: int
    item: SelectItem = field(repr=False, compare=False, hash=False)
    output_name: str
    identity: ProjectModuleRowFieldIdentity
    source: ProjectCompletedOutputSource = field(
        repr=False,
        compare=False,
        hash=False,
    )
    type_sources: tuple[ProjectRowEquivalenceField, ...] = field(default=(), repr=False)
    field: ProjectRowField
    result_role: ProjectRowResultRole

    def __post_init__(self) -> None:
        definition = _derived_definition(self.owner)
        canonical_owner = _declaration_identity(self.owner)
        if (
            type(self.select_fact) is not ProjectModuleSelectFact
            or self.select_fact.owner is not self.owner
            or type(self.selected_output_ordinal) is not int
            or self.selected_output_ordinal < 0
            or self.selected_output_ordinal >= len(definition.select_items)
            or definition.select_items[self.selected_output_ordinal] is not self.item
            or self.select_fact.selected_output_ordinal != self.selected_output_ordinal
            or self.select_fact.item is not self.item
            or self.select_fact.output_name != self.output_name
            or type(self.output_name) is not str
            or not self.output_name
        ):
            raise ValueError(
                "Completed field requires exact selected occurrence authority."
            )
        if (
            type(self.identity) is not ProjectModuleRowFieldIdentity
            or self.identity.owner != canonical_owner
            or self.identity.kind is not ProjectModuleRowFieldKind.RELATION_OUTPUT
            or self.identity.field_position != self.selected_output_ordinal
            or self.identity.name != self.output_name
            or type(self.field) is not ProjectRowField
            or self.field.name != self.output_name
            or type(self.result_role) is not ProjectRowResultRole
            or self.field.result_role is not self.result_role
        ):
            raise ValueError(
                "Completed field requires canonical identity and row facts."
            )
        if type(self.source) not in {
            ProjectConcreteJoinedNamespaceExpression,
            ProjectJoinedStageOutputOccurrence,
            ProjectSelectedWindowResultBinding,
            ProjectNoJoinScalarExpression,
            ProjectNoJoinGroupedOutput,
            ProjectModuleWindowOutputFact,
            ProjectModuleCollectReadFact,
            ProjectModuleNestedCarryFact,
        }:
            raise TypeError(
                "Completed field source must be one closed exact authority."
            )
        _validate_completed_field_source(self)
        if type(self.type_sources) is not tuple or any(
            type(source) is not ProjectRowEquivalenceField
            for source in self.type_sources
        ):
            raise TypeError("SELECT field type images require exact parent evidence.")


class ProjectRelationOrderDirection(StrEnum):
    ASC = "asc"
    DESC = "desc"


type ProjectRelationOrderSource = (
    ProjectConcreteJoinedNamespaceExpression
    | ProjectJoinedWindowInputBinding
    | ProjectSelectedWindowResultBinding
    | ProjectNoJoinScalarExpression
    | ProjectModuleClauseDependencyFact
    | ProjectModuleWindowOutputFact
)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectRelationOrderItem:
    """One source-ordered relation key with exact effective direction."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    clause: OrderByClause = field(repr=False, compare=False, hash=False)
    source_ordinal: int
    item: OrderItem = field(repr=False, compare=False, hash=False)
    expression: Expression = field(repr=False, compare=False, hash=False)
    direction: ProjectRelationOrderDirection
    value_type: ValueType
    source: ProjectRelationOrderSource = field(
        repr=False,
        compare=False,
        hash=False,
    )

    def __post_init__(self) -> None:
        definition = _derived_definition(self.owner)
        if (
            definition.order_by_clause is not self.clause
            or type(self.source_ordinal) is not int
            or self.source_ordinal < 0
            or self.source_ordinal >= len(self.clause.items)
            or self.clause.items[self.source_ordinal] is not self.item
            or self.item.expression is not self.expression
            or type(self.direction) is not ProjectRelationOrderDirection
            or self.direction
            is not ProjectRelationOrderDirection(
                "asc" if self.item.direction is None else self.item.direction
            )
            or type(self.value_type) is not ValueType
            or self.value_type.kind is not ValueTypeKind.KNOWN
        ):
            raise ValueError("Relation order item lost exact source/type authority.")
        if type(self.source) not in {
            ProjectConcreteJoinedNamespaceExpression,
            ProjectJoinedWindowInputBinding,
            ProjectSelectedWindowResultBinding,
            ProjectNoJoinScalarExpression,
            ProjectModuleClauseDependencyFact,
            ProjectModuleWindowOutputFact,
        }:
            raise TypeError(
                "Relation order source must be an exact admitted authority."
            )
        _validate_relation_order_source(self)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectRelationOrderInput:
    """One ORDER occurrence and its original resolution, prepared upstream once."""

    item: ProjectRelationOrderItem
    expression: Expression
    position: int
    resolution: (
        ProjectModuleOrderReferenceFact
        | ProjectScalarReferenceResolution
        | ProjectJoinedLetReferenceResolution
        | ProjectModuleClauseDependencyFact
        | ProjectModuleWindowOutputFact
        | ProjectJoinedWindowInputBinding
        | ProjectSelectedWindowResultBinding
    ) = field(repr=False)
    target: object = field(repr=False)
    determination_target: object = field(repr=False)
    value_type: ValueType


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectRelationOrdering:
    """The first final relation-order authority, distinct from window ordering."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    clause: OrderByClause = field(repr=False, compare=False, hash=False)
    items: tuple[ProjectRelationOrderItem, ...]
    prepared_inputs: InitVar[
        tuple[tuple[ProjectRelationOrderInput, ...], ...] | None
    ] = None
    inputs: tuple[tuple[ProjectRelationOrderInput, ...], ...] | None = field(
        default=None, init=False, repr=False
    )

    def __post_init__(self, prepared_inputs=None) -> None:
        definition = _derived_definition(self.owner)
        if (
            definition.order_by_clause is not self.clause
            or type(self.items) is not tuple
            or len(self.items) != len(self.clause.items)
            or any(
                result.owner is not self.owner
                or result.clause is not self.clause
                or result.source_ordinal != ordinal
                or result.item is not item
                for ordinal, (result, item) in enumerate(
                    zip(self.items, self.clause.items, strict=True)
                )
            )
        ):
            raise ValueError("Relation ordering must retain complete source order.")
        if prepared_inputs is not None:
            if (
                type(prepared_inputs) is not tuple
                or len(prepared_inputs) != len(self.items)
                or any(
                    type(uses) is not tuple
                    or any(
                        type(use) is not ProjectRelationOrderInput
                        or use.item is not item
                        or type(use.position) is not int
                        or use.position != position
                        for position, use in enumerate(uses)
                    )
                    for item, uses in zip(self.items, prepared_inputs, strict=True)
                )
            ):
                raise ValueError(
                    "ORDER inputs require complete exact item correspondence."
                )
            object.__setattr__(self, "inputs", prepared_inputs)


class ProjectRelationOrderingNonConcreteReason(StrEnum):
    EXPRESSION_NON_CONCRETE = "expression_non_concrete"
    GROUPED_ORDER_UNSUPPORTED = "grouped_order_unsupported"
    GLOBAL_ORDER_UNSUPPORTED = "global_order_unsupported"
    DISTINCT_ORDER_NOT_DETERMINED = "distinct_order_not_determined"
    # A key named alone that is both an input field and a SELECT output of
    # another value; also reported where no other ORDER result is checked.
    OUTPUT_NAME_AMBIGUOUS = "output_name_ambiguous"
    # An operator or function refuses a field of a shape, as in a single file
    # (`home + 1`); also reported where no other ORDER result is checked.
    SHAPE_OPERAND = "shape_operand"
    # A key that reads a name the relation does not have, or that is a bare
    # constant, as in a single file; also reported where no other ORDER
    # result is checked.
    KEY_UNRESOLVED = "key_unresolved"


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNonConcreteRelationOrdering:
    """One all-or-none relation ORDER blocker."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    clause: OrderByClause = field(repr=False, compare=False, hash=False)
    reason: ProjectRelationOrderingNonConcreteReason
    blocker: object = field(repr=False, compare=False, hash=False)
    diagnostics: tuple[Diagnostic, ...] = ()

    def __post_init__(self) -> None:
        if (
            _derived_definition(self.owner).order_by_clause is not self.clause
            or type(self.reason) is not ProjectRelationOrderingNonConcreteReason
        ):
            raise ValueError("Relation ORDER terminal requires exact authored roots.")
        if type(self.diagnostics) is not tuple or any(
            type(item) is not Diagnostic for item in self.diagnostics
        ):
            raise TypeError("Relation ORDER diagnostics must be exact.")


type ProjectRelationOrderingResult = (
    ProjectRelationOrdering | ProjectNonConcreteRelationOrdering | None
)

# The ORDER BY results a check reports of every relation without JOIN inputs,
# also where it checks no other ORDER BY result.
CHECKED_ORDER_REASONS = frozenset(
    {
        ProjectRelationOrderingNonConcreteReason.OUTPUT_NAME_AMBIGUOUS,
        ProjectRelationOrderingNonConcreteReason.SHAPE_OPERAND,
        ProjectRelationOrderingNonConcreteReason.KEY_UNRESOLVED,
    }
)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectRelationLimit:
    """One exact valid static limit and row-count upper bound."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    clause: LimitClause = field(repr=False, compare=False, hash=False)
    literal: LiteralExpr = field(repr=False, compare=False, hash=False)
    value: int
    row_count_upper_bound: int = field(init=False)

    def __post_init__(self) -> None:
        definition = _derived_definition(self.owner)
        if (
            definition.limit_clause is not self.clause
            or self.clause.expression is not self.literal
            or type(self.literal.value) is not int
            or type(self.value) is not int
            or self.value != self.literal.value
            or not 0 <= self.value <= MAX_RELATION_LIMIT
        ):
            raise ValueError("Relation limit must retain one valid exact literal.")
        object.__setattr__(self, "row_count_upper_bound", self.value)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNonConcreteRelationLimit:
    """One invalid authored limit with only PIE-S2307 authority."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    clause: LimitClause = field(repr=False, compare=False, hash=False)
    diagnostics: tuple[Diagnostic, ...]

    def __post_init__(self) -> None:
        if _derived_definition(self.owner).limit_clause is not self.clause or (
            len(self.diagnostics) != 1
            or self.diagnostics[0].code != "PIE-S2307"
            or self.diagnostics[0].severity is not Severity.ERROR
        ):
            raise ValueError("Invalid relation limit requires exact PIE-S2307 only.")


type ProjectRelationLimitResult = (
    ProjectRelationLimit | ProjectNonConcreteRelationLimit | None
)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNoJoinReplayRoot:
    """One owner-local no-JOIN replay identity retained by the overlay."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    base_entry: ProjectEffectiveOutputEntry = field(
        repr=False,
        compare=False,
        hash=False,
    )
    upstream_entry: ProjectConcreteEffectiveOutputEntry = field(
        repr=False,
        compare=False,
        hash=False,
    )
    semantic_facts: ProjectModuleRelationSemanticFacts = field(
        repr=False,
        compare=False,
        hash=False,
    )
    blocker: object | None = field(default=None, repr=False, compare=False, hash=False)

    def __post_init__(self) -> None:
        definition = _derived_definition(self.owner)
        resolution = self.semantic_facts.resolution
        if definition.join_clauses:
            raise ValueError("No-JOIN replay root cannot reopen authored JOIN.")
        if (
            type(self.base_entry)
            not in {ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal}
            or self.base_entry.owner is not self.owner
            or type(self.upstream_entry)
            not in {
                ProjectExistingEffectiveOutput,
                ProjectCompletedEffectiveOutput,
                ProjectCompletedSetOutput,
                ProjectCompletedValuesOutput,
            }
            or type(self.semantic_facts) is not ProjectModuleRelationSemanticFacts
            or self.semantic_facts.owner is not self.owner
            or resolution is None
            or len(self.base_entry.dependencies) != 1
            or self.base_entry.dependencies[0].evidence is not resolution
            or self.base_entry.dependencies[0].target is not self.upstream_entry.owner
        ):
            raise ValueError("No-JOIN replay root requires exact retained authority.")


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectConcreteNoJoinReplay:
    """Exact pre-final semantic authority for one replayed no-JOIN relation."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    replay_root: ProjectNoJoinReplayRoot = field(
        repr=False,
        compare=False,
        hash=False,
    )
    base_entry: ProjectEffectiveOutputEntry = field(
        repr=False,
        compare=False,
        hash=False,
    )
    upstream_entry: ProjectConcreteEffectiveOutputEntry = field(
        repr=False,
        compare=False,
        hash=False,
    )
    semantic_facts: ProjectModuleRelationSemanticFacts = field(
        repr=False,
        compare=False,
        hash=False,
    )
    input_schema: ProjectRowSchema = field(
        repr=False,
        compare=False,
        hash=False,
    )
    let_scope: ProjectRelationLetScopeFacts
    where: ProjectConcreteNoJoinWhere
    mode: ProjectJoinedAggregationMode
    aggregate_readiness: ProjectAggregateGroupedClauseReadiness | None
    base_state: ProjectRelationRowSchemaState
    window_state: ProjectRelationRowSchemaState
    window_outputs: tuple[ProjectModuleWindowOutputFact, ...]
    window_scope: WindowInputScope
    clause_dependencies: tuple[ProjectModuleClauseDependencyFact, ...]
    qualify: ProjectNoJoinQualify
    predicate_expressions: tuple[ProjectRelationshipPredicateExpression, ...] = ()

    def __post_init__(self) -> None:
        definition = _derived_definition(self.owner)
        contexts = (
            *(
                definition.let_clause.bindings
                if definition.let_clause is not None
                else ()
            ),
            *(
                (definition.where_clause,)
                if definition.where_clause is not None
                else ()
            ),
            *definition.select_items,
        )
        if self.predicate_expressions and (
            len(self.predicate_expressions) != len(contexts)
            or any(
                record.owner is not self.owner
                or record.context is not context
                or record.authored is not context.expression
                for record, context in zip(
                    self.predicate_expressions, contexts, strict=True
                )
            )
        ):
            raise ValueError(
                "No-JOIN predicate inventory requires complete exact clause ownership."
            )
        if (
            type(self.replay_root) is not ProjectNoJoinReplayRoot
            or self.replay_root.owner is not self.owner
            or self.replay_root.base_entry is not self.base_entry
            or self.replay_root.upstream_entry is not self.upstream_entry
            or self.replay_root.semantic_facts is not self.semantic_facts
            or self.replay_root.blocker is not None
            or _entry_schema(self.upstream_entry) is not self.input_schema
            or type(self.input_schema) is not ProjectRowSchema
            or self.input_schema.is_unknown
            or type(self.let_scope) is not ProjectRelationLetScopeFacts
            or self.let_scope.status
            not in {
                ProjectLetScopeFactsStatus.ABSENT,
                ProjectLetScopeFactsStatus.CONCRETE,
            }
            or type(self.where) is not ProjectConcreteNoJoinWhere
            or self.where.owner is not self.owner
            or type(self.mode) is not ProjectJoinedAggregationMode
            or type(self.base_state) is not ProjectRelationRowSchemaState
            or self.base_state.status is not ProjectRelationRowSchemaStatus.CONCRETE
            or type(self.window_state) is not ProjectRelationRowSchemaState
            or self.window_state.status is not ProjectRelationRowSchemaStatus.CONCRETE
            or type(self.window_scope) is not WindowInputScope
            or type(self.qualify) is not ProjectNoJoinQualify
            or self.qualify.owner is not self.owner
            or self.qualify.mode is not self.mode
            or self.qualify.scope is not self.window_scope
            or self.qualify.selected_windows is not self.window_outputs
            or not self.qualify.concrete
        ):
            raise ValueError("Concrete no-JOIN replay requires every closed stage.")
        bindings = (
            () if definition.let_clause is None else definition.let_clause.bindings
        )
        normalized = (
            tuple(
                record.expression
                for record in self.predicate_expressions[: len(bindings)]
            )
            if self.predicate_expressions
            else tuple(binding.expression for binding in bindings)
        )
        if (
            self.let_scope.definition is not definition
            or self.let_scope.clause is not definition.let_clause
            or self.let_scope.input_schema is not self.input_schema
            or len(self.let_scope.bindings) != len(bindings)
            or any(
                actual is not authored
                for actual, authored in zip(
                    self.let_scope.bindings, bindings, strict=True
                )
            )
            or tuple(self.let_scope.binding_expressions)
            != tuple(binding.name for binding in bindings)
            or any(
                self.let_scope.binding_expressions[binding.name] is not expression
                for binding, expression in zip(bindings, normalized, strict=True)
            )
        ):
            raise ValueError(
                "No-JOIN replay requires complete exact LET normalization."
            )
        expected_windows = tuple(
            item
            for item in definition.select_items
            if type(item.expression) is WindowExpr
        )
        if len(self.window_outputs) != len(expected_windows) or any(
            output.owner is not self.owner
            or output.item is not item
            or output.status is not ProjectModuleCandidateBucketStatus.CONCRETE
            for output, item in zip(
                self.window_outputs,
                expected_windows,
                strict=True,
            )
        ):
            raise ValueError("No-JOIN replay windows must be complete and concrete.")
        if type(self.clause_dependencies) is not tuple or any(
            type(item) is not ProjectModuleClauseDependencyFact
            or item.owner is not self.owner
            for item in self.clause_dependencies
        ):
            raise ValueError("No-JOIN replay clause facts require the exact owner.")
        if self.mode is ProjectJoinedAggregationMode.ABSENT:
            if self.aggregate_readiness is not None:
                raise ValueError("Absent aggregation cannot retain grouped readiness.")
        elif (
            type(self.aggregate_readiness) is not ProjectAggregateGroupedClauseReadiness
            or self.aggregate_readiness.definition is not definition
            or self.aggregate_readiness.finalization.state is not self.base_state
        ):
            raise ValueError("Aggregate replay requires exact current readiness.")


type ProjectFinalOutputRoot = ProjectConcreteJoinedQualify | ProjectConcreteNoJoinReplay


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedEffectiveOutput:
    """One all-or-none Phase-63 semantic effective output, with no Project IR."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    base_entry: ProjectEffectiveOutputEntry = field(
        repr=False,
        compare=False,
        hash=False,
    )
    root: ProjectFinalOutputRoot = field(repr=False, compare=False, hash=False)
    fields: tuple[ProjectCompletedOutputField, ...]
    schema: ProjectRowSchema
    row_domain: ProjectCompletedRowDomain
    ordering: ProjectRelationOrdering | None
    limit: ProjectRelationLimit | None
    dependencies: tuple[ProjectCompletionDependency, ...]

    def __post_init__(self) -> None:
        definition = _derived_definition(self.owner)
        if (
            type(self.base_entry)
            not in {ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal}
            or self.base_entry.owner is not self.owner
            or type(self.root)
            not in {ProjectConcreteJoinedQualify, ProjectConcreteNoJoinReplay}
            or type(self.schema) is not ProjectRowSchema
            or self.schema.is_unknown
            or type(self.row_domain) is not ProjectCompletedRowDomain
            or self.dependencies is not self.base_entry.dependencies
        ):
            raise ValueError(
                "Completed effective output requires exact base authority."
            )
        if (
            type(self.fields) is not tuple
            or len(self.fields) != len(definition.select_items)
            or any(
                output.owner is not self.owner
                or output.selected_output_ordinal != ordinal
                or output.item is not item
                for ordinal, (output, item) in enumerate(
                    zip(self.fields, definition.select_items, strict=True)
                )
            )
        ):
            raise ValueError("Completed effective output must cover every select once.")
        if tuple(self.schema.fields) != tuple(
            output.output_name for output in self.fields
        ) or any(
            self.schema.fields[output.output_name] is not output.field
            for output in self.fields
        ):
            raise ValueError("Final schema must project the exact ordered field tuple.")
        if (definition.order_by_clause is None) is not (self.ordering is None) or (
            self.ordering is not None and self.ordering.owner is not self.owner
        ):
            raise ValueError("Final relation ordering must match exact authorship.")
        if (definition.limit_clause is None) is not (self.limit is None) or (
            self.limit is not None and self.limit.owner is not self.owner
        ):
            raise ValueError("Final relation limit must match exact authorship.")
        _validate_completed_output_root(self)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedSetOutputField:
    """A canonical non-SELECT field with complete positional operand provenance."""

    root: ProjectSetOperation = field(repr=False)
    source: ProjectSetColumn = field(repr=False)
    output_position: int
    owner: ProjectDeclarationOccurrence = field(init=False)
    output_name: str = field(init=False)
    identity: ProjectModuleRowFieldIdentity = field(init=False)
    field: ProjectRowField = field(init=False)

    def __post_init__(self) -> None:
        if (
            type(self.output_position) is not int
            or not 0 <= self.output_position < len(self.root.columns)
            or self.root.columns[self.output_position] is not self.source
        ):
            raise ValueError("Set field requires its exact operation column.")
        first = self.source.inputs[0].selected
        if not isinstance(first, ProjectRowEquivalenceInput):
            raise TypeError("Set label requires the first completed operand field.")
        object.__setattr__(self, "owner", self.root.owner)
        object.__setattr__(self, "output_name", first.identity.name)
        object.__setattr__(
            self,
            "identity",
            _completed_field_identity(
                self.owner, self.output_position, self.output_name
            ),
        )
        object.__setattr__(
            self,
            "field",
            ProjectRowField(
                name=self.output_name,
                resolved_type=self.source.resolved_type,
                nullability=self.source.nullability,
                result_role=ProjectRowResultRole.ORDINARY_ROW_VALUE,
            ),
        )

    @property
    def type_sources(self) -> tuple[ProjectRowEquivalenceField, ...]:
        return self.source.inputs


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectSetFullRowUniqueness:
    output: ProjectCompletedSetOutput = field(repr=False)
    nulls_equal: bool = field(default=True, init=False)

    def __post_init__(self) -> None:
        if (
            not self.output.root.full_row_unique
            or not self.output.root.requires_equivalence
        ):
            raise ValueError("Set uniqueness requires an exact DISTINCT set operator.")

    @property
    def fields(self) -> tuple[ProjectCompletedSetOutputField, ...]:
        return self.output.fields


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedSetOutput:
    """The non-SELECT variant in the canonical effective-output ledger."""

    root: ProjectSetOperation = field(repr=False)
    fields: tuple[ProjectCompletedSetOutputField, ...] = field(init=False)
    schema: ProjectRowSchema = field(init=False)
    row_domain: ProjectCompletedRowDomain = field(init=False)
    uniqueness: ProjectSetFullRowUniqueness | None = field(init=False)
    ordering: None = field(default=None, init=False)
    limit: None = field(default=None, init=False)

    def __post_init__(self) -> None:
        if type(self.root) is not ProjectSetOperation:
            raise TypeError(
                "Completed set output requires its exact semantic operation."
            )
        fields = tuple(
            ProjectCompletedSetOutputField(
                root=self.root, source=column, output_position=i
            )
            for i, column in enumerate(self.root.columns)
        )
        object.__setattr__(self, "fields", fields)
        object.__setattr__(
            self,
            "schema",
            ProjectRowSchema(fields={f.output_name: f.field for f in fields}),
        )
        origin = ProjectSetGrainOrigin(
            witness=self.root,
            input_domains=tuple(
                _entry_row_domain(use.authority.entry) for use in self.root.uses
            ),
        )
        object.__setattr__(
            self,
            "row_domain",
            ProjectCompletedRowDomain(
                kind=ProjectCompletedRowDomainKind.SET, set_origin=origin
            ),
        )
        object.__setattr__(
            self,
            "uniqueness",
            ProjectSetFullRowUniqueness(output=self)
            if self.root.full_row_unique
            else None,
        )
        self.validate()

    @property
    def owner(self) -> ProjectDeclarationOccurrence:
        return self.root.owner

    @property
    def base_entry(self) -> ProjectEffectiveOutputEntry:
        return self.root.scope.base_entry

    @property
    def dependencies(self) -> tuple[ProjectCompletionDependency, ...]:
        return self.base_entry.dependencies

    def validate(self) -> None:
        if len(self.fields) != len(self.root.columns) or any(
            f.root is not self.root
            or f.source is not column
            or f.output_position != i
            or f.owner is not self.owner
            or self.schema.fields.get(f.output_name) is not f.field
            or f.field.resolved_type is not column.resolved_type
            or f.field.nullability is not column.nullability
            or f.field.result_role is not ProjectRowResultRole.ORDINARY_ROW_VALUE
            for i, (f, column) in enumerate(
                zip(self.fields, self.root.columns, strict=True)
            )
        ):
            raise ValueError(
                "Completed set output lost exact source/field/type mappings."
            )
        if tuple(self.schema.fields) != tuple(f.output_name for f in self.fields):
            raise ValueError(
                "Set output labels must retain first-operand positional order."
            )
        origin = self.row_domain.set_origin
        if (
            origin is None
            or origin.witness is not self.root
            or not _same_objects(
                origin.input_domains,
                tuple(_entry_row_domain(use.authority.entry) for use in self.root.uses),
            )
        ):
            raise ValueError("Set output lost its exact row-domain provenance.")
        if self.uniqueness is not None and self.uniqueness.output is not self:
            raise ValueError("Set uniqueness cannot be grafted from another output.")


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedValuesOutputField:
    """One typed VALUES header column, or one Unnest element field, as a
    canonical non-SELECT field."""

    owner: ProjectDeclarationOccurrence = field(repr=False)
    source: ProjectValuesColumn | ProjectUnnestColumn = field(repr=False)
    output_name: str = field(init=False)
    identity: ProjectModuleRowFieldIdentity = field(init=False)
    field: ProjectRowField = field(init=False)

    def __post_init__(self) -> None:
        if type(self.source) not in {ProjectValuesColumn, ProjectUnnestColumn}:
            raise TypeError("VALUES field requires its exact header column.")
        object.__setattr__(self, "output_name", self.source.name)
        object.__setattr__(
            self,
            "identity",
            _completed_field_identity(
                self.owner, self.source.position, self.source.name
            ),
        )
        object.__setattr__(self, "field", self.source.field)

    @property
    def output_position(self) -> int:
        return self.source.position

    @property
    def type_sources(self) -> tuple[ProjectRowEquivalenceField, ...]:
        return ()


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectValuesGrainOrigin(ProjectGrainOriginAuthority):
    """VALUES, generated series or Unnest element rows have no row identity
    of their own."""

    witness: (
        ProjectValuesRelation | ProjectTableFunctionRelation | ProjectUnnestRelation
    ) = field(repr=False)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedValuesOutput:
    """The zero-input typed variant in the canonical effective-output ledger.

    It reads no completed relation: its schema is a VALUES header and its
    rows fixed literal tuples, or its root is one bounded table-function
    input whose one ``Int not null`` column is its binding, or one Unnest
    occurrence whose element fields its input fact types. An Unnest's rows
    depend on each row of its source binding, which that fact records
    (D-S05-1) and no completion dependency does; lowering it is S06's, never
    as VALUES. It has no dependencies, keys, functional dependencies or
    grain.
    """

    base_entry: ProjectEffectiveOutputTerminal = field(repr=False)
    root: (
        ProjectValuesRelation | ProjectTableFunctionRelation | ProjectUnnestRelation
    ) = field(repr=False)
    fields: tuple[ProjectCompletedValuesOutputField, ...] = field(init=False)
    schema: ProjectRowSchema = field(init=False)
    row_domain: ProjectCompletedRowDomain = field(init=False)
    origin: ProjectValuesGrainOrigin = field(init=False, repr=False)
    uniqueness: None = field(default=None, init=False)
    ordering: None = field(default=None, init=False)
    limit: None = field(default=None, init=False)

    def __post_init__(self) -> None:
        if (
            type(self.base_entry) is not ProjectEffectiveOutputTerminal
            or type(self.root)
            not in {
                ProjectValuesRelation,
                ProjectTableFunctionRelation,
                ProjectUnnestRelation,
            }
            or self.root.definition is not self.base_entry.owner.definition
            or self.root.diagnostics
        ):
            raise TypeError("Completed VALUES output requires its exact typed body.")
        fields = tuple(
            ProjectCompletedValuesOutputField(owner=self.owner, source=column)
            for column in self.root.columns
        )
        if self.root.schema is None:
            raise ValueError("Completed VALUES output requires its typed schema.")
        object.__setattr__(self, "fields", fields)
        object.__setattr__(self, "schema", self.root.schema)
        object.__setattr__(
            self,
            "row_domain",
            ProjectCompletedRowDomain(kind=ProjectCompletedRowDomainKind.VALUES),
        )
        object.__setattr__(self, "origin", ProjectValuesGrainOrigin(witness=self.root))
        self.validate()

    @property
    def owner(self) -> ProjectDeclarationOccurrence:
        return self.base_entry.owner

    @property
    def dependencies(self) -> tuple[ProjectCompletionDependency, ...]:
        return self.base_entry.dependencies

    def validate(self) -> None:
        if (
            self.base_entry.dependencies
            or not isinstance(
                self.owner.definition,
                (ValuesRelationDef, TableFunctionRelationDef, UnnestRelationDef),
            )
            or len(self.fields) != len(self.root.columns)
            or any(
                f.owner is not self.owner
                or f.source is not column
                or self.schema.fields.get(f.output_name) is not f.field
                or f.field is not column.field
                for f, column in zip(self.fields, self.root.columns, strict=True)
            )
            or tuple(self.schema.fields) != tuple(f.output_name for f in self.fields)
            or self.row_domain.kind is not ProjectCompletedRowDomainKind.VALUES
            or self.origin.witness is not self.root
            or isinstance(self.root, ProjectUnnestRelation)
            and tuple(f.identity for f in self.fields) != self.root.fact.element_fields
        ):
            raise ValueError("Completed VALUES output lost its exact typed header.")


class ProjectEffectiveOutputCompletionTerminalReason(StrEnum):
    CURRENT_JOIN_CONDITION_NON_CONCRETE = "current_join_condition_non_concrete"
    CURRENT_JOIN_INPUT_NON_CONCRETE = "current_join_input_non_concrete"
    CURRENT_JOIN_TAIL_NON_CONCRETE = "current_join_tail_non_concrete"
    JOINED_QUALIFY_NON_CONCRETE = "joined_qualify_non_concrete"
    UPSTREAM_EFFECTIVE_OUTPUT_NON_CONCRETE = "upstream_effective_output_non_concrete"
    LET_NON_CONCRETE = "let_non_concrete"
    WHERE_NON_CONCRETE = "where_non_concrete"
    AGGREGATION_NON_CONCRETE = "aggregation_non_concrete"
    WINDOW_NON_CONCRETE = "window_non_concrete"
    QUALIFY_NON_CONCRETE = "qualify_non_concrete"
    PROJECTION_NON_CONCRETE = "projection_non_concrete"
    ORDER_NON_CONCRETE = "order_non_concrete"
    LIMIT_NON_CONCRETE = "limit_non_concrete"
    DISTINCT_NON_CONCRETE = "distinct_non_concrete"
    SET_NON_CONCRETE = "set_non_concrete"


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectEffectiveOutputCompletionTerminal:
    """One typed new causal terminal with no partial final output."""

    owner: ProjectDeclarationOccurrence = field(
        repr=False,
        compare=False,
        hash=False,
    )
    base_entry: ProjectEffectiveOutputEntry = field(
        repr=False,
        compare=False,
        hash=False,
    )
    reason: ProjectEffectiveOutputCompletionTerminalReason
    blocker: object = field(repr=False, compare=False, hash=False)
    dependencies: tuple[ProjectCompletionDependency, ...]
    joined_qualify: ProjectJoinedQualifyResult | None = field(
        default=None,
        repr=False,
        compare=False,
        hash=False,
    )
    replay_root: ProjectNoJoinReplayRoot | None = field(
        default=None,
        repr=False,
        compare=False,
        hash=False,
    )
    upstream_entry: ProjectEffectiveOutputCompletionEntry | None = field(
        default=None,
        repr=False,
        compare=False,
        hash=False,
    )
    diagnostics: tuple[Diagnostic, ...] = ()
    current_region: ProjectCurrentJoinRegion | None = field(default=None, repr=False)
    current_inputs: ProjectCurrentJoinInputScope | None = field(
        default=None, repr=False
    )
    output: None = field(init=False, default=None)

    def __post_init__(self) -> None:
        if (
            type(self.base_entry)
            not in {ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal}
            or self.base_entry.owner is not self.owner
            or type(self.reason) is not ProjectEffectiveOutputCompletionTerminalReason
            or self.dependencies is not self.base_entry.dependencies
        ):
            raise ValueError("Completion terminal requires exact base authority.")
        if type(self.diagnostics) is not tuple or any(
            type(item) is not Diagnostic for item in self.diagnostics
        ):
            raise TypeError("Completion terminal diagnostics must be exact.")
        if (
            self.reason
            is ProjectEffectiveOutputCompletionTerminalReason.SET_NON_CONCRETE
        ):
            if (
                not isinstance(self.owner.definition, SetRelationDef)
                or type(self.blocker) is not ProjectSetFailure
                or self.blocker.scope.base_entry is not self.base_entry
                or self.diagnostics is not self.blocker.diagnostics
                or any(
                    (
                        self.joined_qualify is not None,
                        self.replay_root is not None,
                        self.upstream_entry is not None,
                        self.current_region is not None,
                        self.current_inputs is not None,
                    )
                )
            ):
                raise ValueError(
                    "Set terminal requires its exact failure scope and no partial output."
                )
            return
        if self.current_region is not None:
            _validate_current_terminal(self)
            return
        if self.current_inputs is not None:
            if (
                self.current_inputs.ledger.owner is not self.owner
                or self.joined_qualify is not None
                or self.replay_root is not None
                or self.upstream_entry is not None
            ):
                raise ValueError(
                    "Current input terminal requires its exact complete blocker scope."
                )
            if (
                self.reason
                is ProjectEffectiveOutputCompletionTerminalReason.CURRENT_JOIN_INPUT_NON_CONCRETE
            ):
                valid = (
                    type(self.blocker) is ProjectCurrentJoinInputFailure
                    and self.blocker.scope is self.current_inputs
                )
            else:
                valid = (
                    self.reason
                    is ProjectEffectiveOutputCompletionTerminalReason.CURRENT_JOIN_CONDITION_NON_CONCRETE
                    and type(self.blocker) is tuple
                    and bool(self.blocker)
                    and all(
                        type(item) is ProjectJoinCondition
                        and not item.ready
                        and item.ledger is self.current_inputs.ledger
                        for item in self.blocker
                    )
                )
            if not valid:
                raise ValueError(
                    "Current terminal must retain its exact input/condition failure."
                )
            return
        joined_tail = type(self.base_entry) is ProjectEffectiveOutputTerminal and (
            self.base_entry.reason
            is ProjectEffectiveOutputTerminalReason.JOINED_TAIL_PENDING
        )
        if joined_tail:
            result = self.joined_qualify
            if type(result) not in {
                ProjectConcreteJoinedQualify,
                ProjectNonConcreteJoinedQualify,
            }:
                raise ValueError(
                    "Joined completion terminal requires an exact Slice-11 result."
                )
            result = cast(ProjectJoinedQualifyResult, result)
            if (
                _joined_result_owner(result) is not self.owner
                or self.replay_root is not None
                or self.upstream_entry is not None
            ):
                raise ValueError(
                    "Joined completion terminal requires an exact Slice-11 result."
                )
            if self.reason is (
                ProjectEffectiveOutputCompletionTerminalReason.JOINED_QUALIFY_NON_CONCRETE
            ):
                if (
                    type(result) is not ProjectNonConcreteJoinedQualify
                    or self.blocker is not result
                ):
                    raise ValueError(
                        "Joined terminal requires its exact Slice-11 blocker."
                    )
            elif type(
                result
            ) is not ProjectConcreteJoinedQualify or self.reason not in {
                ProjectEffectiveOutputCompletionTerminalReason.DISTINCT_NON_CONCRETE,
                ProjectEffectiveOutputCompletionTerminalReason.PROJECTION_NON_CONCRETE,
                ProjectEffectiveOutputCompletionTerminalReason.ORDER_NON_CONCRETE,
                ProjectEffectiveOutputCompletionTerminalReason.LIMIT_NON_CONCRETE,
            }:
                raise ValueError(
                    "Joined terminal reason requires exact concrete Slice-11 authority."
                )
            return
        upstream = self.upstream_entry
        if (
            self.joined_qualify is not None
            or len(self.dependencies) != 1
            or type(upstream)
            not in {
                ProjectExistingEffectiveOutput,
                ProjectEffectiveOutputTerminal,
                ProjectCompletedEffectiveOutput,
                ProjectCompletedSetOutput,
                ProjectCompletedValuesOutput,
                ProjectEffectiveOutputCompletionTerminal,
            }
        ):
            raise ValueError("No-JOIN terminal requires exact upstream authority.")
        assert upstream is not None
        if self.dependencies[0].target is not upstream.owner:
            raise ValueError("No-JOIN terminal lost its exact upstream dependency.")
        if self.reason is (
            ProjectEffectiveOutputCompletionTerminalReason.UPSTREAM_EFFECTIVE_OUTPUT_NON_CONCRETE
        ):
            if (
                self.replay_root is not None
                or type(upstream)
                not in {
                    ProjectEffectiveOutputTerminal,
                    ProjectEffectiveOutputCompletionTerminal,
                }
                or self.blocker is not upstream
            ):
                raise ValueError("Upstream terminal requires exact earlier evidence.")
            return
        if type(upstream) not in {
            ProjectExistingEffectiveOutput,
            ProjectCompletedEffectiveOutput,
            ProjectCompletedSetOutput,
            ProjectCompletedValuesOutput,
        } or self.reason is (
            ProjectEffectiveOutputCompletionTerminalReason.JOINED_QUALIFY_NON_CONCRETE
        ):
            raise ValueError(
                "Local no-JOIN blocker requires concrete upstream evidence."
            )
        root = self.replay_root
        if (
            type(root) is not ProjectNoJoinReplayRoot
            or root.owner is not self.owner
            or root.base_entry is not self.base_entry
            or root.upstream_entry is not upstream
            or root.blocker is not self.blocker
        ):
            raise ValueError(
                "No-JOIN terminal requires its exact local replay blocker."
            )


type ProjectConcreteEffectiveOutputEntry = (
    ProjectExistingEffectiveOutput
    | ProjectCompletedEffectiveOutput
    | ProjectCompletedSetOutput
    | ProjectCompletedValuesOutput
)
type ProjectEffectiveOutputCompletionEntry = (
    ProjectExistingEffectiveOutput
    | ProjectEffectiveOutputTerminal
    | ProjectCompletedEffectiveOutput
    | ProjectCompletedSetOutput
    | ProjectCompletedValuesOutput
    | ProjectEffectiveOutputCompletionTerminal
)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectEffectiveJoinInputAuthority(ProjectCurrentInputAuthority):
    """Exact already-completed producer; no reinterpretation as an endpoint."""

    completion: ProjectCompletion = field(repr=False)
    entry: ProjectConcreteEffectiveOutputEntry = field(repr=False)
    owner: ProjectDeclarationOccurrence = field(init=False)
    fields: tuple[ProjectCurrentSourceField, ...] = field(init=False)
    historical_properties: ProjectIROutputRelationalProperties | None = field(
        init=False, repr=False
    )

    def __post_init__(self) -> None:
        self.validate()
        object.__setattr__(self, "owner", self.entry.owner)
        if isinstance(self.entry, ProjectExistingEffectiveOutput):
            properties = self.entry.properties
            fields = properties.fields
        else:
            properties = None
            fields = tuple(
                ProjectCurrentInputField(authority=self, field_position=position)
                for position in range(len(self.entry.fields))
            )
        object.__setattr__(self, "historical_properties", properties)
        object.__setattr__(self, "fields", fields)

    def validate(self) -> None:
        if type(self.completion) is not ProjectCompletion or type(self.entry) not in {
            ProjectExistingEffectiveOutput,
            ProjectCompletedEffectiveOutput,
            ProjectCompletedSetOutput,
            ProjectCompletedValuesOutput,
        }:
            raise TypeError(
                "Effective input requires exact concrete completion authority."
            )
        entries = self.completion.find_owner(self.entry.owner)
        base = (
            self.entry
            if isinstance(self.entry, ProjectExistingEffectiveOutput)
            else self.entry.base_entry
        )
        if len(entries) != 1 or entries[0] is not base:
            raise ValueError(
                "Effective input is detached from the exact completion snapshot."
            )
        if isinstance(
            self.entry, (ProjectCompletedSetOutput, ProjectCompletedValuesOutput)
        ):
            self.entry.validate()
        else:
            self.entry.__post_init__()
            if isinstance(self.entry, ProjectCompletedEffectiveOutput):
                _validate_distinct_projection(self.entry.root, self.entry.fields)

    def type_sources(
        self, field_position: int
    ) -> tuple[ProjectRowEquivalenceField, ...]:
        return _entry_type_sources(self.entry, field_position)

    def field_parts(
        self,
    ) -> tuple[tuple[ProjectModuleRowFieldIdentity, ProjectRowField, object], ...]:
        self.validate()
        if isinstance(self.entry, ProjectExistingEffectiveOutput):
            return tuple(
                (
                    _canonical_field(
                        self.completion.plan.attribution, self.entry.properties, member
                    ),
                    member.evidence,
                    member,
                )
                for member in self.entry.properties.fields
            )
        return tuple(
            (member.identity, member.field, member) for member in self.entry.fields
        )

    def materialized_properties(
        self,
        output: ProjectCurrentMaterializedInput,
        incoming: ProjectIROutputRelationalProperties | None,
    ) -> ProjectIROutputRelationalProperties:
        return _current_input_properties(self, output, incoming)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCurrentInputGroupedContext(ProjectIRGroupedEvaluationContext):
    """A grouped semantic result at its current input boundary, not a tail operator."""

    authority: ProjectEffectiveJoinInputAuthority = field(repr=False)
    node: ProjectIRPlanNodeOccurrence

    def __post_init__(self) -> None:
        if (
            not isinstance(self.authority.entry, ProjectCompletedEffectiveOutput)
            or _projection_domain(self.authority.entry).kind
            is not ProjectCompletedRowDomainKind.GROUPED
            or type(self.node.anchor) is not ProjectIRRelationAnchor
            or self.node.anchor.identity != _declaration_identity(self.authority.owner)
            or self.node.ref.scope
            is not self.authority.completion.plan.structural_stage.scope
        ):
            raise ValueError(
                "Grouped input context requires exact completed group evidence."
            )

    @property
    def grouped_operator_node(self) -> ProjectIRPlanNodeOccurrence:
        return self.node

    @property
    def grouped_owner(self):
        return _declaration_identity(self.authority.owner)

    @property
    def grouped_keys(self) -> tuple[object, ...]:
        entry = self.authority.entry
        if not isinstance(entry, ProjectCompletedEffectiveOutput):
            raise TypeError("Grouped input requires completed semantic fields.")
        return _projection_domain(entry).grouped_basis


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCurrentInputGrainAuthority(ProjectGrainOriginAuthority):
    source: ProjectEffectiveJoinInputAuthority = field(repr=False)
    incoming: ProjectIRProvidedIntrinsicGrain = field(repr=False)
    context: ProjectCurrentInputGroupedContext | None = field(repr=False)


def _input_source_class(
    properties: ProjectIROutputRelationalProperties, position: int
) -> ProjectIROutputValueClass:
    matches = tuple(
        group
        for group in properties.value_classes
        if any(member is properties.fields[position] for member in group.members)
    )
    if len(matches) != 1:
        raise ValueError("Input image requires an exact incoming value class.")
    return matches[0]


def _selected_group_basis(
    root: object,
    domain: ProjectCompletedRowDomain,
    selected: ProjectCompletedOutputField,
) -> object | None:
    """The GROUP BY basis item that one selected grouped output projects, or
    None. A joined grouped output names its key; a replayed one is the key
    that its select item projects in the grouped finalization, as the
    query-block IR reads it, so a field, `x = id`, a `let` name that renames
    the field and the `let` of a computed key all select that key."""

    source = selected.source
    if isinstance(source, ProjectJoinedStageOutputOccurrence):
        return source.group_key
    if not (
        isinstance(source, ProjectNoJoinGroupedOutput)
        and selected.result_role is ProjectRowResultRole.GROUP_KEY
        and isinstance(root, ProjectConcreteNoJoinReplay)
    ):
        return None
    projected = tuple(
        key
        for item, key in source.readiness.finalization.group_projections
        if item is selected.item
    )
    if len(projected) != 1:
        return None
    matches = tuple(
        fact
        for fact in domain.grouped_basis
        if isinstance(fact, ProjectRelationClauseDependencyFact)
        and fact.source_occurrence is projected[0].item
        and fact.target_field is projected[0].key_field
    )
    return matches[0] if len(matches) == 1 else None


def _current_input_properties(
    authority: ProjectEffectiveJoinInputAuthority,
    output: ProjectCurrentMaterializedInput,
    incoming: ProjectIROutputRelationalProperties | None,
) -> ProjectIROutputRelationalProperties:
    entry = authority.entry
    if isinstance(entry, ProjectCompletedValuesOutput):
        if (
            output.authority is not authority
            or incoming is not None
            or output.set_inputs
        ):
            raise ValueError("VALUES materialization reads no input properties.")
        fields = _field_occurrences(output)
        return ProjectIROutputRelationalProperties(
            output=output,
            fields=fields,
            value_classes=_singleton_classes(output, fields),
            keys=(),
            fds=(),
            fd_index=_compile_output_fd_index(
                output, _singleton_classes(output, fields), ()
            ),
            grain=ProjectIRProvidedIntrinsicGrain(
                output=output,
                state=ProjectGrainBasisState.UNKNOWN,
                factors=(),
                active=(),
                dependencies=(),
                origin_set=entry.origin,
                witness=authority,
            ),
        )
    if isinstance(entry, ProjectCompletedSetOutput):
        if (
            output.authority is not authority
            or incoming is not None
            or len(output.set_inputs) != len(entry.root.uses)
        ):
            raise ValueError(
                "Set materialization requires its exact operand property tuple."
            )
        for use, properties in zip(entry.root.uses, output.set_inputs, strict=True):
            if use.authority.historical_properties is not None:
                valid = properties is use.authority.historical_properties
            else:
                valid = (
                    isinstance(properties.output, ProjectCurrentMaterializedInput)
                    and properties.output.authority is use.authority
                    and properties.output.properties is properties
                )
            if not valid:
                raise ValueError(
                    "Set properties cannot borrow another operand producer."
                )
        origin = entry.row_domain.set_origin
        if origin is None:
            raise ValueError("Set materialization lost its exact grain origin.")
        return transfer_set_properties(output, output.set_inputs, origin)
    if output.set_inputs:
        raise ValueError(
            "SELECT materialization cannot acquire set operand properties."
        )
    if (
        type(entry) is not ProjectCompletedEffectiveOutput
        or output.authority is not authority
    ):
        raise ValueError(
            "Current input properties require the exact completed producer."
        )
    root = entry.root
    if isinstance(root, ProjectConcreteJoinedQualify):
        source_properties = root.window_stage.input_aggregation.input_filter.joined_semantics.property_bridge.relational
        if incoming is not None and incoming is not source_properties:
            raise ValueError(
                "Current joined input cannot substitute its property root."
            )
        incoming = source_properties
    elif incoming is None:
        raise ValueError("Replayed input properties require an exact upstream image.")
    else:
        upstream = root.upstream_entry
        if isinstance(upstream, ProjectExistingEffectiveOutput):
            valid = incoming is upstream.properties
        else:
            valid = (
                isinstance(incoming.output, ProjectCurrentMaterializedInput)
                and incoming.output.authority.entry is upstream
                and incoming is incoming.output.properties
            )
        if not valid:
            raise ValueError(
                "Current replay input cannot borrow a stale upstream image."
            )
    fields = _field_occurrences(output)
    domain = entry.row_domain
    distinct = domain.distinct
    if distinct is not None:
        domain = distinct.input_domain
    if domain.kind is ProjectCompletedRowDomainKind.PRESERVED:
        source_classes: list[ProjectIROutputValueClass | None] = []
        for selected in entry.fields:
            position = None
            source = selected.source
            if (
                isinstance(source, ProjectConcreteJoinedNamespaceExpression)
                and isinstance(source.expression, (NameExpr, DottedNameExpr))
                and len(source.resolutions) == 1
            ):
                resolution = source.resolutions[0]
                if (
                    isinstance(resolution, ProjectScalarReferenceResolution)
                    and resolution.target is not None
                ):
                    position = resolution.target.position
            elif (
                isinstance(source, ProjectNoJoinScalarExpression)
                and isinstance(root, ProjectConcreteNoJoinReplay)
                and isinstance(source.expression, (NameExpr, DottedNameExpr))
            ):
                # A selected `let` name that renames an input field selects
                # that field, as P11's group-key candidate reads it.
                expression = (
                    _effective_field_let_expression(
                        source.expression,
                        let_expressions=root.let_scope.binding_expressions,
                        seen=frozenset(),
                    )
                    if isinstance(source.expression, NameExpr)
                    else source.expression
                )
                name = (
                    None
                    if expression is None
                    else expression.name
                    if isinstance(expression, NameExpr)
                    else expression.parts[-1]
                )
                if name is not None and (
                    not isinstance(expression, NameExpr)
                    or name not in root.let_scope.value_types
                ):
                    member = root.input_schema.fields.get(name)
                    matches = tuple(
                        i
                        for i, value in enumerate(incoming.fields)
                        if value.evidence is member
                    )
                    if len(matches) == 1:
                        position = matches[0]
            source_classes.append(
                None if position is None else _input_source_class(incoming, position)
            )
        classes, images = _projection_classes_from_sources(
            incoming, output, fields, tuple(source_classes)
        )
        keys, fds = _image_keys_and_fds(
            incoming, output, classes, images, support=authority
        )
        original = incoming.grain
        grain = ProjectIRProvidedIntrinsicGrain(
            output=output,
            state=original.state,
            factors=original.factors,
            active=original.active,
            dependencies=original.dependencies,
            origin_set=original.origin_set,
            witness=authority,
        )
    else:
        classes = _singleton_classes(output, fields)
        original = incoming.grain
        context = (
            ProjectCurrentInputGroupedContext(authority=authority, node=output.node)
            if domain.kind is ProjectCompletedRowDomainKind.GROUPED
            else None
        )
        origins = ProjectCurrentInputGrainAuthority(
            source=authority, incoming=original, context=context
        )
        dependencies = list(original.dependencies)
        if context is None:
            active, factors, keys = (), original.factors, ()
            state = ProjectGrainBasisState.GLOBAL
        else:
            factor = ProjectGroupedGrainFactorIdentity(
                owner=context.grouped_owner, operator=output.node.ref, context=context
            )
            active = (factor,)
            factors = (*original.factors, ProjectGrainDomainFactor(identity=factor))
            if original.active:
                dependencies.append(
                    ProjectGrainDependencyFact(
                        determinants=original.active, dependents=active
                    )
                )
            # Every selected output that projects one GROUP BY key is one
            # member of that key's value class, however the selection spells
            # it, as the query-block IR and the compiled replay read it.
            members: list[list[ProjectIROutputFieldOccurrence]] = [
                [] for _ in domain.grouped_basis
            ]
            for position, selected in enumerate(entry.fields):
                basis = _selected_group_basis(root, domain, selected)
                index = tuple(
                    i for i, item in enumerate(domain.grouped_basis) if item is basis
                )
                if len(index) == 1:
                    members[index[0]].append(fields[position])
            # A body without JOIN has the links of its GROUP BY keys
            # (`group_key_links`); a JOIN query's keys read no input class.
            sources: tuple[ProjectRowField | None, ...] = (None,) * len(members)
            links = None
            if (
                isinstance(root, ProjectConcreteNoJoinReplay)
                and root.aggregate_readiness is not None
            ):
                sources, equal, constant = group_key_links(
                    root.aggregate_readiness, root.let_scope
                )
                links = (equal, constant)

            def input_class(evidence):
                return next(
                    (
                        value
                        for value in incoming.value_classes
                        if any(member.evidence is evidence for member in value.members)
                    ),
                    None,
                )

            classes, keys = grouped_key_classes(
                output,
                fields,
                tuple(tuple(group) for group in members),
                tuple(input_class(source) for source in sources),
                incoming,
                (authority, context),
                links,
                # The class each key compares itself, not through a
                # closed form.
                tuple(
                    input_class(item.target_field)
                    if isinstance(root, ProjectConcreteNoJoinReplay)
                    and isinstance(item, ProjectRelationClauseDependencyFact)
                    else None
                    for item in domain.grouped_basis
                ),
            )
            state = ProjectGrainBasisState.FACTORIZED
        fds = _key_fds(output, classes, keys)
        grain = ProjectIRProvidedIntrinsicGrain(
            output=output,
            state=state,
            factors=factors,
            active=active,
            dependencies=tuple(dependencies),
            origin_set=origins,
            witness=origins,
        )
    if distinct is not None:
        grain = distinct_output_grain(output, distinct.origin, witness=authority)
    properties = ProjectIROutputRelationalProperties(
        output=output,
        fields=fields,
        value_classes=classes,
        keys=keys,
        fds=fds,
        fd_index=_compile_output_fd_index(output, classes, fds),
        grain=grain,
    )
    if distinct is not None:
        properties = with_distinct_row_key(properties, distinct.origin)
    limit = entry.limit
    if isinstance(limit, ProjectRelationLimit) and limit_at_most_one(limit.owner):
        properties = with_at_most_one_row(properties, limit)
    return properties


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCurrentJoinAdmission:
    """Exact owner-held temporary diagnostics retired by a successful JOIN region."""

    completion: ProjectCompletion = field(repr=False)
    region: ProjectCurrentJoinRegion = field(repr=False)
    semantic_facts: ProjectModuleRelationSemanticFacts = field(init=False, repr=False)
    diagnostics: tuple[Diagnostic, ...] = field(init=False)

    def __post_init__(self) -> None:
        if (
            type(self.completion) is not ProjectCompletion
            or type(self.region) is not ProjectCurrentJoinRegion
            or self.region.conditions.uses
            is not self.completion.verification.root.join_regions.uses
        ):
            raise ValueError(
                "JOIN admission retirement requires exact completed operation roots."
            )
        facts = _semantic_facts(self.completion, self.region.ledger.owner)
        definition = _derived_definition(facts.owner)
        if facts.helper_diagnostics != syntax_diagnostics(
            definition, allow_distinct=True
        ) or any(
            join.use.kind
            not in {
                AuthoredJoinKind.INNER,
                AuthoredJoinKind.LEFT,
                AuthoredJoinKind.CROSS,
                AuthoredJoinKind.RIGHT,
                AuthoredJoinKind.FULL,
                AuthoredJoinKind.SEMI,
                AuthoredJoinKind.ANTI,
            }
            for join in self.region.joins
        ):
            raise ValueError(
                "JOIN retirement requires its exact syntax-availability producer."
            )
        object.__setattr__(self, "semantic_facts", facts)
        object.__setattr__(self, "diagnostics", facts.helper_diagnostics)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectEffectiveOutputCompletion:
    """Immutable Slice-12 overlay over the exact Slice-7 completion ledger."""

    base: ProjectCompletion = field(repr=False, compare=False, hash=False)
    joined_qualifies: ProjectJoinedQualifySet = field(
        repr=False,
        compare=False,
        hash=False,
    )
    replay_roots: tuple[ProjectNoJoinReplayRoot, ...] = field(
        repr=False,
        compare=False,
        hash=False,
    )
    # The stopped project route of each relation that a relation with JOIN
    # inputs reads only on that route; the relation's entry keeps its base
    # route.
    joined_route_stops: tuple[ProjectEffectiveOutputCompletionTerminal, ...] = field(
        default=(), repr=False, compare=False, hash=False
    )
    owners: tuple[ProjectDeclarationOccurrence, ...]
    dependencies: tuple[ProjectCompletionDependency, ...]
    schedule: tuple[ProjectDeclarationOccurrence, ...]
    entries: tuple[ProjectEffectiveOutputCompletionEntry, ...]
    current_regions: tuple[ProjectCurrentJoinRegion, ...] = field(
        default=(), repr=False
    )
    current_readiness: tuple[
        ProjectConcreteJoinedRowSemantics | ProjectNonConcreteJoinedRowSemantics, ...
    ] = field(default=(), repr=False)
    current_tails: tuple[ProjectJoinedQualifySet, ...] = field(default=(), repr=False)
    condition_authority: ProjectJoinConditionSet | None = field(
        default=None, repr=False
    )
    operative_conditions: (
        ProjectJoinConditionSet | ProjectJoinConditionCompletion | None
    ) = field(default=None, repr=False)
    input_scopes: tuple[ProjectCurrentJoinInputScope, ...] = field(
        default=(), repr=False
    )
    allocation_events: tuple[
        ProjectCurrentMaterializedInput | ProjectCurrentJoinRegion, ...
    ] = field(default=(), repr=False)
    join_admissions: tuple[ProjectCurrentJoinAdmission, ...] = field(
        init=False, repr=False
    )

    def __post_init__(self) -> None:
        if (
            type(self.base) is not ProjectCompletion
            or type(self.joined_qualifies) is not ProjectJoinedQualifySet
        ):
            raise TypeError("Effective-output completion requires exact roots.")
        if type(self.entries) is not tuple or any(
            type(entry)
            not in {
                ProjectExistingEffectiveOutput,
                ProjectEffectiveOutputTerminal,
                ProjectCompletedEffectiveOutput,
                ProjectCompletedSetOutput,
                ProjectCompletedValuesOutput,
                ProjectEffectiveOutputCompletionTerminal,
            }
            for entry in self.entries
        ):
            raise TypeError("Completion overlay requires an exact entry tuple.")
        if type(self.replay_roots) is not tuple or any(
            type(root) is not ProjectNoJoinReplayRoot for root in self.replay_roots
        ):
            raise TypeError("Completion overlay requires an exact replay-root tuple.")
        if len({id(root) for root in self.replay_roots}) != len(self.replay_roots):
            raise ValueError("Completion overlay cannot repeat one replay root.")
        if type(self.joined_route_stops) is not tuple or any(
            type(stop) is not ProjectEffectiveOutputCompletionTerminal
            or not any(entry is stop.base_entry for entry in self.entries)
            for stop in self.joined_route_stops
        ):
            raise ValueError("A joined-route stop must keep its exact base entry.")
        completion = (
            self.joined_qualifies.window_set.aggregation_set.filter_set.completion
        )
        if completion is not self.base or any(
            (
                self.owners is not self.base.owners,
                self.dependencies is not self.base.dependencies,
                self.schedule is not self.base.schedule,
            )
        ):
            raise ValueError("Completion overlay must retain exact Slice-7 authority.")
        if len(self.entries) != len(self.owners) or any(
            entry.owner is not owner
            or (
                type(entry)
                in {
                    ProjectCompletedEffectiveOutput,
                    ProjectCompletedSetOutput,
                    ProjectCompletedValuesOutput,
                    ProjectEffectiveOutputCompletionTerminal,
                }
                and cast(
                    ProjectCompletedEffectiveOutput
                    | ProjectEffectiveOutputCompletionTerminal,
                    entry,
                ).base_entry
                is not base_entry
            )
            or (
                type(entry)
                in {ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal}
                and entry is not base_entry
            )
            for entry, base_entry, owner in zip(
                self.entries,
                self.base.entries,
                self.owners,
                strict=True,
            )
        ):
            raise ValueError("Completion overlay requires one exact entry per owner.")
        _validate_completion_overlay_membership(self)
        object.__setattr__(
            self,
            "join_admissions",
            tuple(
                ProjectCurrentJoinAdmission(completion=self.base, region=region)
                for region in self.current_regions
            ),
        )

    def find_owner(
        self,
        owner: ProjectDeclarationOccurrence,
    ) -> tuple[ProjectEffectiveOutputCompletionEntry, ...]:
        if type(owner) is not ProjectDeclarationOccurrence:
            raise TypeError("Completion lookup requires an exact owner occurrence.")
        return tuple(entry for entry in self.entries if entry.owner is owner)


def _derived_definition(
    owner: ProjectDeclarationOccurrence,
) -> _DerivedRelation:
    if type(owner) is not ProjectDeclarationOccurrence or type(
        owner.definition
    ) not in {TableDef, QueryDef}:
        raise TypeError("Final relation semantics require a table or query owner.")
    return cast(_DerivedRelation, owner.definition)


def _source_location(expression: Expression) -> SourceLocation:
    span = expression.span
    return SourceLocation(
        path=span.path,
        line=span.line,
        column=span.column,
        end_line=span.end_line,
        end_column=span.end_column,
    )


def _validate_completed_field_source(output: ProjectCompletedOutputField) -> None:
    source = output.source
    if type(source) is ProjectConcreteJoinedNamespaceExpression:
        valid = (
            source.namespace.binding_environment.ledger.owner is output.owner
            and source.expression is output.item.expression
            and output.result_role is ProjectRowResultRole.ORDINARY_ROW_VALUE
        )
    elif type(source) is ProjectJoinedStageOutputOccurrence:
        expected_role = (
            ProjectRowResultRole.GROUP_KEY
            if source.role is ProjectJoinedStageOutputRole.GROUP_KEY
            else ProjectRowResultRole.AGGREGATE_RESULT
        )
        valid = (
            source.input_filter.entry.owner is output.owner
            and source.selected_output_ordinal == output.selected_output_ordinal
            and source.item is output.item
            and source.output_name == output.output_name
            and output.result_role is expected_role
        )
    elif type(source) is ProjectSelectedWindowResultBinding:
        valid = (
            source.computation.input_namespace.aggregation.input_filter.entry.owner
            is output.owner
            and source.selected_output_ordinal == output.selected_output_ordinal
            and source.item is output.item
            and source.output_name == output.output_name
            and output.result_role is ProjectRowResultRole.WINDOW_RESULT
        )
    elif type(source) is ProjectNoJoinScalarExpression:
        valid = (
            source.owner is output.owner
            and source.expression is output.item.expression
            and source.status is ProjectNoJoinScalarStatus.CONCRETE
            and output.result_role is ProjectRowResultRole.ORDINARY_ROW_VALUE
        )
    elif type(source) is ProjectNoJoinGroupedOutput:
        valid = (
            source.select_fact is output.select_fact
            and source.field is output.field
            and source.readiness.definition is output.owner.definition
        )
    elif type(source) is ProjectModuleCollectReadFact:
        # The one Collect read of this SELECT item types its nested output.
        valid = (
            source.read.read.owner is output.owner
            and source.expression is output.item.expression
            and source.resolved_type is not None
            and output.field.resolved_type == source.resolved_type
            and output.field.nullability is ProjectRowFieldNullability.NON_NULL
            and output.result_role is ProjectRowResultRole.ORDINARY_ROW_VALUE
        )
    elif type(source) is ProjectModuleNestedCarryFact:
        valid = (
            source.owner is output.owner
            and source.select_fact is output.select_fact
            and source.output_field is output.field
            and output.result_role is ProjectRowResultRole.ORDINARY_ROW_VALUE
        )
    else:
        assert type(source) is ProjectModuleWindowOutputFact
        valid = (
            source.owner is output.owner
            and source.selected_output_ordinal == output.selected_output_ordinal
            and source.item is output.item
            and source.output_name == output.output_name
            and source.status is ProjectModuleCandidateBucketStatus.CONCRETE
            and output.result_role is ProjectRowResultRole.WINDOW_RESULT
        )
    if not valid:
        raise ValueError("Completed field source must retain exact owner occurrence.")


def _validate_relation_order_source(output: ProjectRelationOrderItem) -> None:
    source = output.source
    if type(source) is ProjectConcreteJoinedNamespaceExpression:
        valid = (
            source.namespace.binding_environment.ledger.owner is output.owner
            and source.expression is output.expression
            and source.value_type is output.value_type
        )
    elif type(source) is ProjectJoinedWindowInputBinding:
        valid = (
            source.aggregation.input_filter.entry.owner is output.owner
            and type(output.expression) is NameExpr
            and source.name == output.expression.name
            and source.value_type is output.value_type
        )
    elif type(source) is ProjectSelectedWindowResultBinding:
        valid = (
            source.computation.input_namespace.aggregation.input_filter.entry.owner
            is output.owner
            and type(output.expression) is NameExpr
            and source.output_name == output.expression.name
            and source.value_type is output.value_type
        )
    elif type(source) is ProjectNoJoinScalarExpression:
        valid = (
            source.owner is output.owner
            and source.expression is output.expression
            and source.status is ProjectNoJoinScalarStatus.CONCRETE
            and source.value_type is output.value_type
        )
    elif type(source) is ProjectModuleClauseDependencyFact:
        valid = (
            source.owner is output.owner
            and source.role is ProjectModuleFactOccurrenceRole.GROUPED_ORDER
            and source.source_occurrence is output.item
            and len(source.target_fields) == 1
            and project_row_field_to_semantic_value_type(
                source.target_fields[0],
                source.target_fields[0].nullability,
            )
            == output.value_type
        )
    else:
        assert type(source) is ProjectModuleWindowOutputFact
        valid = (
            source.owner is output.owner
            and type(output.expression) is NameExpr
            and source.output_name == output.expression.name
            and _window_output_value_type(source) is output.value_type
        )
    if not valid:
        raise ValueError("Relation order source must retain exact owner evidence.")


def _collect_read(
    completion: ProjectCompletion,
    owner: ProjectDeclarationOccurrence,
    expression: CollectRelationExpr,
) -> ProjectModuleCollectReadFact:
    """The one Collect read fact of one SELECT item."""

    matches = tuple(
        item
        for item in _semantic_facts(completion, owner).collect_reads
        if item.expression is expression
    )
    if len(matches) != 1:
        raise ValueError("A Collect SELECT item requires its one read fact.")
    return matches[0]


def collect_read_ordering(
    read: ProjectModuleCollectReadFact,
) -> ProjectRelationOrderingResult:
    """The collected let's ORDER BY as its completion resolves it (D-S04-4
    R4); a Collect output completes only over a ProjectRelationOrdering.

    A key that reads a nested field reports its PIE-S2805. A key named alone
    that names a SELECT output other than a window's, which the language
    admits, is no unknown field: completion orders only over the keys it
    resolves, so the owner falls back to PIE-S2333 like any relation that
    cannot complete.
    """

    target = read.target
    if (
        target is None
        or target.input_state is None
        or target.input_state.schema is None
        or target.let_scope_facts is None
    ):
        return None
    definition = _derived_definition(target.owner)
    nested = target.nested_references.order
    ordering = _no_join_relation_ordering(
        owner=target.owner,
        input_schema=target.input_state.schema,
        let_scope=target.let_scope_facts,
        mode=_mode(definition),
        clause_dependencies=target.clause_dependencies,
        window_outputs=target.window_outputs,
        nested=nested,
    )
    if type(ordering) is ProjectRelationOrdering and nested:
        return ProjectNonConcreteRelationOrdering(
            owner=target.owner,
            clause=ordering.clause,
            reason=ProjectRelationOrderingNonConcreteReason.EXPRESSION_NON_CONCRETE,
            blocker=ordering,
            diagnostics=nested,
        )
    blocker = getattr(ordering, "blocker", None)
    if (
        type(ordering) is ProjectNonConcreteRelationOrdering
        and type(blocker) is ProjectNoJoinScalarExpression
        and _no_join_fallback_is_absent(blocker)
        and any(
            _projection_output_name(item) == cast(NameExpr, blocker.expression).name
            for item in definition.select_items
        )
    ):
        return replace(ordering, blocker=blocker.expression, diagnostics=nested)
    return ordering


def _semantic_facts(
    completion: ProjectCompletion,
    owner: ProjectDeclarationOccurrence,
) -> ProjectModuleRelationSemanticFacts:
    matches = completion.plan.semantic_facts.find_owner(owner)
    if len(matches) != 1:
        raise ValueError("Final output requires one exact historical semantic fact.")
    return matches[0]


def _select_facts(
    completion: ProjectCompletion,
    owner: ProjectDeclarationOccurrence,
) -> tuple[ProjectModuleSelectFact, ...]:
    facts = _semantic_facts(completion, owner).select_facts
    definition = _derived_definition(owner)
    if len(facts) != len(definition.select_items) or any(
        fact.owner is not owner
        or fact.selected_output_ordinal != ordinal
        or fact.item is not item
        for ordinal, (fact, item) in enumerate(
            zip(facts, definition.select_items, strict=True)
        )
    ):
        raise ValueError("Final output requires the exact historical select ledger.")
    return facts


def _output_names(
    definition: _DerivedRelation,
) -> tuple[tuple[str, ...] | None, tuple[Diagnostic, ...]]:
    names: list[str] = []
    diagnostics: list[Diagnostic] = []
    seen: set[str] = set()
    for item in definition.select_items:
        name = _projection_output_name(item)
        if name is None:
            diagnostic = _unnamed_projection_diagnostic(item, CheckMode.STRICT)
            if diagnostic is None:
                raise AssertionError("Strict projection naming lost its diagnostic.")
            diagnostics.append(diagnostic)
            continue
        names.append(name)
        if name in seen:
            diagnostics.append(_duplicate_projection_diagnostic(item, name))
        seen.add(name)
    if diagnostics or len(names) != len(definition.select_items):
        return None, tuple(diagnostics)
    return tuple(names), ()


def _entry_schema(entry: ProjectConcreteEffectiveOutputEntry) -> ProjectRowSchema:
    if isinstance(
        entry,
        (
            ProjectCompletedEffectiveOutput,
            ProjectCompletedSetOutput,
            ProjectCompletedValuesOutput,
        ),
    ):
        return entry.schema
    if type(entry) is ProjectExistingEffectiveOutput:
        state = entry.fragment.semantic_facts.state
        schema = state.schema
        if (
            state.status is not ProjectRelationRowSchemaStatus.CONCRETE
            or schema is None
            or schema.is_unknown
        ):
            raise ValueError("Historical effective output requires a concrete schema.")
        return schema
    raise TypeError("Effective input requires one concrete overlay entry.")


def _entry_row_domain(
    entry: ProjectConcreteEffectiveOutputEntry,
) -> ProjectPreservedRowDomainAuthority:
    if isinstance(
        entry,
        (
            ProjectCompletedEffectiveOutput,
            ProjectCompletedSetOutput,
            ProjectCompletedValuesOutput,
        ),
    ):
        return entry.row_domain
    if type(entry) is ProjectExistingEffectiveOutput:
        return entry.properties.grain
    raise TypeError("Effective input requires one exact row-domain authority.")


def _same_objects(actual: tuple[object, ...], expected: tuple[object, ...]) -> bool:
    return len(actual) == len(expected) and all(
        item is retained for item, retained in zip(actual, expected, strict=True)
    )


def _is_exact_member(value: object, retained: tuple[object, ...]) -> bool:
    return any(value is item for item in retained)


def _validate_projection_domain(
    owner: ProjectDeclarationOccurrence,
    base_entry: ProjectEffectiveOutputEntry,
    root: ProjectFinalOutputRoot,
    domain: ProjectCompletedRowDomain,
) -> None:
    if type(root) is ProjectConcreteJoinedQualify:
        aggregation = root.window_stage.input_aggregation
        mode = aggregation.mode
        valid_root = (
            aggregation.input_filter.entry.owner is owner
            and aggregation.input_filter.entry is base_entry
        )
        grouped_basis: tuple[object, ...] = aggregation.group_keys
        preserved = root.preservation.intrinsic_grain
    else:
        assert type(root) is ProjectConcreteNoJoinReplay
        mode = root.mode
        valid_root = root.owner is owner and root.base_entry is base_entry
        readiness = root.aggregate_readiness
        grouped_basis = (
            ()
            if readiness is None
            else tuple(
                fact
                for fact in readiness.dependency_facts
                if fact.kind is ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT
            )
        )
        preserved = _entry_row_domain(root.upstream_entry)
    if not valid_root:
        raise ValueError(
            "Completed output root must retain the exact owner/base entry."
        )
    if mode is ProjectJoinedAggregationMode.ABSENT:
        valid_domain = (
            domain.kind is ProjectCompletedRowDomainKind.PRESERVED
            and domain.preserved is preserved
            and not domain.grouped_basis
        )
    elif mode is ProjectJoinedAggregationMode.GROUPED:
        valid_domain = (
            domain.kind is ProjectCompletedRowDomainKind.GROUPED
            and domain.preserved is None
            and _same_objects(domain.grouped_basis, grouped_basis)
        )
    else:
        valid_domain = (
            domain.kind is ProjectCompletedRowDomainKind.GLOBAL
            and domain.preserved is None
            and not domain.grouped_basis
        )
    if not valid_domain:
        raise ValueError("Completed output row domain must match its exact stage root.")


def _validate_completed_output_root(output: ProjectCompletedEffectiveOutput) -> None:
    root = output.root
    domain = output.row_domain
    distinct = domain.distinct
    if (_derived_definition(output.owner).distinct_clause is None) != (
        distinct is None
    ):
        raise ValueError("Completed output cannot erase authored DISTINCT.")
    if distinct is not None:
        if (
            distinct.root is not root
            or distinct.fields is not output.fields
            or distinct.owner is not output.owner
        ):
            raise ValueError("DISTINCT cannot substitute an alternate projection/root.")
        if distinct.ordering is not output.ordering:
            raise ValueError("DISTINCT cannot substitute another ORDER root.")
        if distinct.global_input != _distinct_global_input(root, distinct.input_domain):
            raise ValueError("DISTINCT must retain exact input cardinality posture.")
        _validate_distinct_projection(root, output.fields)
        _validate_distinct_order_proofs(distinct)
        domain = distinct.input_domain
    _validate_projection_domain(output.owner, output.base_entry, root, domain)
    _validate_completed_output_sources(output)
    for selected in output.fields:
        if not _same_objects(
            selected.type_sources, _selected_type_sources(output.root, selected)
        ):
            raise ValueError(
                "Completed SELECT type images lost their exact input fields."
            )


def _validate_completed_output_sources(
    output: ProjectCompletedEffectiveOutput,
) -> None:
    if any(
        not _completed_field_source_is_rooted(field.source, output.root)
        for field in output.fields
    ):
        raise ValueError("Completed field source must retain its exact entry root.")
    if output.ordering is not None and any(
        not _relation_order_source_is_rooted(item.source, output.root)
        for item in output.ordering.items
    ):
        raise ValueError("Relation ORDER source must retain its exact entry root.")


def _completed_field_source_is_rooted(
    source: ProjectCompletedOutputSource,
    root: ProjectFinalOutputRoot,
) -> bool:
    if type(source) is ProjectModuleCollectReadFact:
        if isinstance(root, ProjectConcreteJoinedQualify):
            owner = root.window_stage.input_aggregation.input_filter.entry.owner
        else:
            owner = root.owner
        return source.read.read.owner is owner
    if type(source) is ProjectModuleNestedCarryFact:
        if isinstance(root, ProjectConcreteJoinedQualify):
            input_filter = root.window_stage.input_aggregation.input_filter
            return (
                source.owner is input_filter.entry.owner
                and source.namespace is input_filter.namespace
            )
        return source.owner is root.owner and source.namespace is None
    if type(root) is ProjectConcreteJoinedQualify:
        stage = root.window_stage
        aggregation = stage.input_aggregation
        if type(source) is ProjectConcreteJoinedNamespaceExpression:
            return source.namespace is aggregation.input_filter.namespace
        if type(source) is ProjectJoinedStageOutputOccurrence:
            return _is_exact_member(source, aggregation.stage_outputs)
        if type(source) is ProjectSelectedWindowResultBinding:
            return _is_exact_member(source, stage.selected_results)
        return False
    assert type(root) is ProjectConcreteNoJoinReplay
    if type(source) is ProjectNoJoinScalarExpression:
        return (
            source.input_schema is root.input_schema
            and source.let_scope is root.let_scope
        )
    if type(source) is ProjectNoJoinGroupedOutput:
        return source.readiness is root.aggregate_readiness
    return type(source) is ProjectModuleWindowOutputFact and _is_exact_member(
        source,
        root.window_outputs,
    )


def _relation_order_source_is_rooted(
    source: ProjectRelationOrderSource,
    root: ProjectFinalOutputRoot,
) -> bool:
    if type(root) is ProjectConcreteJoinedQualify:
        stage = root.window_stage
        if type(source) is ProjectConcreteJoinedNamespaceExpression:
            return source.namespace is stage.input_aggregation.input_filter.namespace
        if type(source) is ProjectJoinedWindowInputBinding:
            return _is_exact_member(source, stage.pre_window.bindings)
        if type(source) is ProjectSelectedWindowResultBinding:
            return _is_exact_member(source, stage.selected_results)
        return False
    assert type(root) is ProjectConcreteNoJoinReplay
    if type(source) is ProjectNoJoinScalarExpression:
        return (
            source.input_schema is root.input_schema
            and source.let_scope is root.let_scope
        )
    if type(source) is ProjectModuleClauseDependencyFact:
        return _is_exact_member(source, root.clause_dependencies)
    return type(source) is ProjectModuleWindowOutputFact and _is_exact_member(
        source,
        root.window_outputs,
    )


def _entry_replay_root(
    entry: ProjectEffectiveOutputCompletionEntry,
) -> ProjectNoJoinReplayRoot | None:
    if (
        type(entry) is ProjectCompletedEffectiveOutput
        and type(entry.root) is ProjectConcreteNoJoinReplay
    ):
        return entry.root.replay_root
    if type(entry) is ProjectEffectiveOutputCompletionTerminal:
        return entry.replay_root
    return None


def _validate_completion_overlay_membership(
    overlay: ProjectEffectiveOutputCompletion,
) -> None:
    by_owner = {id(entry.owner): entry for entry in overlay.entries}
    available = [by_owner[id(owner)] for owner in overlay.base.topology.blocked_owners]
    for owner in overlay.schedule:
        entry = by_owner[id(owner)]
        scope = (
            entry.root.scope
            if isinstance(entry, ProjectCompletedSetOutput)
            else entry.blocker.scope
            if isinstance(entry, ProjectEffectiveOutputCompletionTerminal)
            and isinstance(entry.blocker, ProjectSetFailure)
            else None
        )
        if scope is not None and (
            scope.completion is not overlay.base
            or not _same_objects(scope.available, tuple(available))
        ):
            raise ValueError("Set scope must retain the exact current producer prefix.")
        available.append(entry)
    current = _validate_current_inventory(overlay)
    expected_replay_roots = tuple(
        root
        for owner in overlay.schedule
        for entry in overlay.find_owner(owner)
        if (root := _entry_replay_root(entry)) is not None
    )
    if not _same_objects(overlay.replay_roots, expected_replay_roots):
        raise ValueError(
            "Completion overlay requires every exact owner-local replay root."
        )
    for entry, base_entry in zip(
        overlay.entries,
        overlay.base.entries,
        strict=True,
    ):
        if isinstance(entry, ProjectCompletedValuesOutput):
            if entry.base_entry is not base_entry:
                raise ValueError(
                    "VALUES output is detached from its exact completion root."
                )
            entry.validate()
            continue
        if isinstance(entry, ProjectCompletedSetOutput):
            if (
                entry.base_entry is not base_entry
                or entry.root.scope.completion is not overlay.base
            ):
                raise ValueError(
                    "Set output is detached from its exact completion root."
                )
            entry.validate()
            continue
        if (
            isinstance(entry, ProjectEffectiveOutputCompletionTerminal)
            and entry.reason
            is ProjectEffectiveOutputCompletionTerminalReason.SET_NON_CONCRETE
        ):
            if (
                type(entry.blocker) is not ProjectSetFailure
                or entry.blocker.scope.completion is not overlay.base
            ):
                raise ValueError(
                    "Set failure is detached from its exact completion root."
                )
            continue
        if (
            isinstance(entry, ProjectCompletedEffectiveOutput)
            and entry.row_domain.distinct is not None
        ):
            if (
                entry.row_domain.distinct.types
                is not overlay.base.plan.attribution._authority.type_source_resolutions
            ):
                raise ValueError(
                    "DISTINCT type evidence must retain the exact completion root."
                )
        if (
            type(entry) is ProjectEffectiveOutputCompletionTerminal
            and entry.current_inputs is not None
        ):
            if entry.current_inputs.completion is not overlay.base or not any(
                entry.current_inputs is scope for scope in overlay.input_scopes
            ):
                raise ValueError(
                    "Current terminal requires its exact retained input scope."
                )
            if (
                entry.reason
                is ProjectEffectiveOutputCompletionTerminalReason.CURRENT_JOIN_CONDITION_NON_CONCRETE
            ):
                operative = overlay.operative_conditions
                if (
                    operative is None
                    or type(entry.blocker) is not tuple
                    or any(
                        not any(item is retained for retained in operative.entries)
                        for item in entry.blocker
                    )
                ):
                    raise ValueError(
                        "Current terminal cannot substitute alternate condition failures."
                    )
            continue
        if id(entry.owner) in current:
            region, readiness, result = current[id(entry.owner)]
            if result is None:
                valid = (
                    type(entry) is ProjectEffectiveOutputCompletionTerminal
                    and entry.current_region is region
                    and entry.blocker is readiness
                )
            else:
                valid = (
                    type(entry) is ProjectCompletedEffectiveOutput
                    and entry.root is result
                ) or (
                    type(entry) is ProjectEffectiveOutputCompletionTerminal
                    and entry.current_region is region
                    and entry.joined_qualify is result
                )
            if not valid:
                raise ValueError(
                    "Current completion must retain its exact local tail root."
                )
            continue
        joined_tail = type(base_entry) is ProjectEffectiveOutputTerminal and (
            base_entry.reason
            is ProjectEffectiveOutputTerminalReason.JOINED_TAIL_PENDING
        )
        if joined_tail:
            matches = tuple(
                result
                for result in overlay.joined_qualifies.results
                if _joined_result_owner(result) is entry.owner
            )
            if len(matches) != 1:
                raise ValueError(
                    "Completion overlay requires one exact Slice-11 result."
                )
            result = matches[0]
            valid = (
                type(entry) is ProjectCompletedEffectiveOutput
                and type(result) is ProjectConcreteJoinedQualify
                and entry.root is result
            ) or (
                type(entry) is ProjectEffectiveOutputCompletionTerminal
                and entry.joined_qualify is result
            )
            if not valid:
                raise ValueError(
                    "Completion entry must retain its exact Slice-11 result."
                )
            continue
        if type(entry) not in {
            ProjectCompletedEffectiveOutput,
            ProjectCompletedSetOutput,
            ProjectCompletedValuesOutput,
            ProjectEffectiveOutputCompletionTerminal,
        }:
            continue
        if len(base_entry.dependencies) != 1:
            raise ValueError("No-JOIN completion requires one exact upstream entry.")
        target = base_entry.dependencies[0].target
        upstream = tuple(item for item in overlay.entries if item.owner is target)
        if len(upstream) != 1:
            raise ValueError("No-JOIN completion requires one exact upstream entry.")
        retained = upstream[0]
        if type(entry) is ProjectCompletedEffectiveOutput:
            valid = (
                type(entry.root) is ProjectConcreteNoJoinReplay
                and entry.root.upstream_entry is retained
            )
        else:
            assert type(entry) is ProjectEffectiveOutputCompletionTerminal
            valid = entry.joined_qualify is None and entry.upstream_entry is retained
        if not valid:
            raise ValueError(
                "No-JOIN completion requires its exact upstream overlay entry."
            )


def _project_type_symbols(
    fields: tuple[ProjectRowField, ...],
) -> Mapping[str, ProjectSymbol]:
    symbols: dict[str, ProjectSymbol] = {}
    conflicts: set[str] = set()
    for row_field in fields:
        resolved = row_field.resolved_type
        symbol = resolved.symbol
        if symbol is None:
            continue
        retained = symbols.get(resolved.name)
        # Each field resolves its type to an equal symbol of its own: only
        # two declarations of one name conflict.
        if retained is not None and retained != symbol:
            conflicts.add(resolved.name)
            continue
        symbols[resolved.name] = symbol
    for name in conflicts:
        symbols.pop(name, None)
    return MappingProxyType(symbols)


def _field_from_value_type(
    *,
    name: str,
    value_type: ValueType,
    role: ProjectRowResultRole,
    type_symbols: Mapping[str, ProjectSymbol],
    provenance_kind: ProjectRowFieldProvenanceKind,
    location: SourceLocation,
    field_def=None,
) -> ProjectRowField | None:
    resolved_type = _project_resolved_type(
        value_type,
        project_type_symbols=type_symbols,
    )
    nullability = _project_nullability(value_type.nullability)
    if resolved_type is None:
        return None
    return ProjectRowField(
        name=name,
        resolved_type=resolved_type,
        nullability=nullability,
        field_def=field_def,
        provenance=ProjectRowFieldProvenance(
            kind=provenance_kind,
            location=location,
        ),
        result_role=role,
    )


def _completed_field_identity(
    owner: ProjectDeclarationOccurrence, position: int, name: str
) -> ProjectModuleRowFieldIdentity:
    """Shared canonical identity constructor for SELECT and non-SELECT outputs."""
    return ProjectModuleRowFieldIdentity(
        owner=_declaration_identity(owner),
        kind=ProjectModuleRowFieldKind.RELATION_OUTPUT,
        field_position=position,
        name=name,
    )


def _completed_field(
    *,
    owner: ProjectDeclarationOccurrence,
    select_fact: ProjectModuleSelectFact,
    name: str,
    row_field: ProjectRowField,
    source: ProjectCompletedOutputSource,
) -> ProjectCompletedOutputField:
    ordinal = select_fact.selected_output_ordinal
    return ProjectCompletedOutputField(
        owner=owner,
        select_fact=select_fact,
        selected_output_ordinal=ordinal,
        item=select_fact.item,
        output_name=name,
        identity=_completed_field_identity(owner, ordinal, name),
        field=row_field,
        result_role=row_field.result_role,
        source=source,
    )


def _analyze_no_join_scalar(
    *,
    owner: ProjectDeclarationOccurrence,
    completion: ProjectCompletion | None = None,
    available: tuple[ProjectEffectiveOutputCompletionEntry, ...] = (),
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    let_values: Mapping[str, Expression],
    expression: Expression,
    read_types: Mapping[Expression, ValueType] | None = None,
    captures: Mapping[CapturedFieldExpr, ValueType | Diagnostic] | None = None,
    predicate_expressions: tuple[ProjectRelationshipPredicateExpression, ...] = (),
) -> ProjectNoJoinScalarExpression:
    definition = _derived_definition(owner)
    record = select_project_predicate_expression(
        predicate_expressions, owner, expression
    )
    normalized = expression if record is None else record.expression
    any_values: tuple[ProjectAnyValue, ...] = ()
    if completion is not None:
        root = completion.verification.root.join_regions.uses.semantic_result
        resolution = _semantic_facts(completion, owner).resolution
        any_values = analyze_any_values(
            root=root,
            owner=owner,
            authored=expression,
            expression=normalized,
            normalized_any=() if record is None else record.any_expressions,
            retained_bindings=None if record is None else record.any_bindings,
            failed_relationship_calls=() if record is None else record.failed_calls,
            outer_fields=()
            if resolution is None
            else tuple(
                ProjectAnyField(binding=resolution, source_field=field)
                for field in input_schema.fields.values()
            ),
            let_values=tuple(
                ProjectAnyLetValue(
                    binding=binding,
                    expression=let_values[binding.name],
                    value_type=let_scope.value_types[binding.name],
                    authority=let_scope,
                )
                for binding in let_scope.bindings
                if binding.name in let_scope.value_types
            ),
            available=available,
        )
    value_types = scalar_read_types_within(normalized, read_types)
    for value in any_values:
        value_types.update(value.value_types)
    diagnostics: list[Diagnostic] = list(
        record.diagnostics if record is not None else ()
    )
    diagnostics.extend(item for value in any_values for item in value.diagnostics)
    seed_types = dict(value_types)

    def infer(
        schema: RowSchema, found: list[Diagnostic], types: dict[Expression, ValueType]
    ) -> ValueType:
        return infer_row_expression(
            normalized,
            schema,
            types,
            found,
            report_unknown_name=True,
            field_qualifier=definition.from_clause.binding_name
            or definition.from_clause.source_name,
            bare_value_types=let_scope.value_types,
            bare_value_expressions=let_values,
            relation_columns=read_types,
            captured_value_types=captures,
            failed_relationship_calls=() if record is None else record.failed_calls,
        )

    start = len(diagnostics)
    value_type = infer(
        project_row_schema_to_semantic_row_schema(input_schema),
        diagnostics,
        value_types,
    )
    add_shape_typed_diagnostics(
        input_schema,
        diagnostics,
        start,
        lambda schema, found: infer(schema, found, dict(seed_types)),
    )
    value_types[expression] = value_type
    retained_diagnostics = tuple(diagnostics)
    status = (
        ProjectNoJoinScalarStatus.TYPE_NON_CONCRETE
        if value_type.kind is ValueTypeKind.UNKNOWN
        or any(item.severity is Severity.ERROR for item in retained_diagnostics)
        else ProjectNoJoinScalarStatus.CONCRETE
    )
    return ProjectNoJoinScalarExpression(
        owner=owner,
        input_schema=input_schema,
        let_scope=let_scope,
        expression=expression,
        predicate_expression=record,
        existence_values=any_values,
        status=status,
        value_type=value_type,
        value_types=value_types,
        diagnostics=retained_diagnostics,
    )


def _no_join_where(
    *,
    owner: ProjectDeclarationOccurrence,
    completion: ProjectCompletion | None = None,
    available: tuple[ProjectEffectiveOutputCompletionEntry, ...] = (),
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    read_types: Mapping[Expression, ValueType] | None = None,
    captures: Mapping[CapturedFieldExpr, ValueType | Diagnostic] | None = None,
    predicate_expressions: tuple[ProjectRelationshipPredicateExpression, ...] = (),
) -> ProjectConcreteNoJoinWhere | ProjectNoJoinScalarExpression:
    definition = _derived_definition(owner)
    clause = definition.where_clause
    if clause is None:
        return ProjectConcreteNoJoinWhere(
            owner=owner,
            kind=ProjectNoJoinWhereKind.ABSENT,
        )
    let_values = checked_let_values(let_scope, let_scope.binding_expressions)
    analysis = _analyze_no_join_scalar(
        completion=completion,
        available=available,
        owner=owner,
        input_schema=input_schema,
        let_scope=let_scope,
        let_values=let_values,
        expression=clause.expression,
        read_types=read_types,
        captures=captures,
        predicate_expressions=predicate_expressions,
    )
    diagnostics = list(analysis.diagnostics)
    if contains_semantic_aggregate(clause.expression):
        diagnostics.insert(
            0,
            invalid_context_diagnostic(clause.expression, context="where clause"),
        )
    if diagnostics != list(analysis.diagnostics):
        return ProjectNoJoinScalarExpression(
            owner=owner,
            input_schema=input_schema,
            let_scope=let_scope,
            expression=analysis.expression,
            predicate_expression=analysis.predicate_expression,
            existence_values=analysis.existence_values,
            status=ProjectNoJoinScalarStatus.TYPE_NON_CONCRETE,
            value_type=analysis.value_type,
            value_types=analysis.value_types,
            diagnostics=tuple(diagnostics),
        )
    concrete = analysis.status is ProjectNoJoinScalarStatus.CONCRETE
    row_schema = (
        None if concrete else project_row_schema_to_semantic_row_schema(input_schema)
    )
    if row_schema is not None and (
        analysis.value_type is None
        or analysis.value_type.kind is not ValueTypeKind.UNKNOWN
        or unknown_explained(
            clause.expression, analysis.diagnostics, row_schema, let_values
        )
    ):
        return analysis
    # A WHERE of unknown type that no error explains is still refused where it
    # is known not to be a Bool, as in a single file.
    bool_diagnostic = semantic_predicates._check_bool_expression(
        clause.expression,
        context="where clause",
        expression_value_types=analysis.value_types,
        explained=concrete,
        row_schema=row_schema,
        lets=let_values,
    )
    if bool_diagnostic is not None:
        return ProjectNoJoinScalarExpression(
            owner=owner,
            input_schema=input_schema,
            let_scope=let_scope,
            expression=analysis.expression,
            predicate_expression=analysis.predicate_expression,
            existence_values=analysis.existence_values,
            status=ProjectNoJoinScalarStatus.TYPE_NON_CONCRETE,
            value_type=analysis.value_type,
            value_types=analysis.value_types,
            diagnostics=(*analysis.diagnostics, bool_diagnostic),
        )
    if not concrete:
        return analysis
    return ProjectConcreteNoJoinWhere(
        owner=owner,
        kind=ProjectNoJoinWhereKind.AUTHORED_WHERE,
        expression_analysis=analysis,
        diagnostics=analysis.diagnostics,
        retention_effects=_SQL_ROW_RETENTION_EFFECTS,
    )


def _relation_limit(
    owner: ProjectDeclarationOccurrence,
) -> ProjectRelationLimitResult:
    definition = _derived_definition(owner)
    clause = definition.limit_clause
    if clause is None:
        return None
    diagnostics = check_relation_limits(
        Script(
            span=definition.span,
            definitions=(definition,),
        )
    )
    if diagnostics:
        return ProjectNonConcreteRelationLimit(
            owner=owner,
            clause=clause,
            diagnostics=diagnostics,
        )
    literal = clause.expression
    if type(literal) is not LiteralExpr or type(literal.value) is not int:
        raise AssertionError("Valid relation limit lost its exact integer literal.")
    return ProjectRelationLimit(
        owner=owner,
        clause=clause,
        literal=literal,
        value=literal.value,
    )


def _joined_type_symbols(
    aggregation: ProjectConcreteJoinedAggregation,
) -> Mapping[str, ProjectSymbol]:
    return _project_type_symbols(
        tuple(
            semantics.scalar_field.evidence
            for semantics in aggregation.input_filter.fields
        )
    )


def _direct_joined_field(
    *,
    name: str,
    analysis: ProjectConcreteJoinedNamespaceExpression,
) -> ProjectRowField | None:
    if (
        type(analysis.expression) not in {NameExpr, DottedNameExpr}
        or len(analysis.resolutions) != 1
    ):
        return None
    resolution = analysis.resolutions[0]
    if type(resolution) is not ProjectScalarReferenceResolution or (
        resolution.target is None
    ):
        return None
    source_field = resolution.target.evidence
    return ProjectRowField(
        name=name,
        resolved_type=source_field.resolved_type,
        nullability=_project_nullability(analysis.value_type.nullability),
        field_def=source_field.field_def,
        provenance=ProjectRowFieldProvenance(
            kind=ProjectRowFieldProvenanceKind.DIRECT_PROJECTION,
            location=_source_location(analysis.expression),
        ),
    )


def _carry_origin(
    completion: ProjectCompletion,
    owner: ProjectDeclarationOccurrence,
    output_name: str,
) -> ProjectModuleCollectReadFact | None:
    """The Collect read whose value one carried output of ``owner`` is."""

    semantic = completion.plan.semantic_facts

    def relations(
        target: ProjectDeclarationOccurrence,
    ) -> ProjectModuleRelationSemanticFacts | None:
        matches = semantic.find_owner(target)
        return matches[0] if len(matches) == 1 else None

    catalogs = {
        catalog.module_path: catalog for catalog in semantic.authority.catalogs.catalogs
    }
    return nested_collect_origin(
        _semantic_facts(completion, owner),
        output_name,
        relations=relations,
        modules={
            item.module.path: (item.resolution_environment, catalogs[item.module.path])
            for item in semantic.environments
        },
    )


def _no_join_carry(
    completion: ProjectCompletion,
    owner: ProjectDeclarationOccurrence,
    select_fact: ProjectModuleSelectFact,
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    output_field: ProjectRowField | None,
) -> ProjectModuleNestedCarryFact | SelectItem | None:
    """The exact nested input field carried by one no-JOIN SELECT item."""

    definition = _derived_definition(owner)
    item = select_fact.item
    if not admits_nested_carry(
        item.expression, definition, relation_let=owner.let_position is not None
    ):
        return None
    references = _expression_reference_facts(
        owner=owner,
        role=ProjectModuleFactOccurrenceRole.SELECT_VALUE,
        container_ordinal=select_fact.selected_output_ordinal,
        expression=item.expression,
        relation_qualifier=(
            definition.from_clause.binding_name or definition.from_clause.source_name
        ),
        input_schema=input_schema,
        input_status=ProjectModuleCandidateBucketStatus.CONCRETE,
        let_scope=let_scope,
        let_candidates=let_scope.bindings,
        selected_items=(),
    )
    if (
        len(references) != 1
        or references[0].status is not ProjectModuleCandidateBucketStatus.CONCRETE
        or not is_nested_relation_field(references[0].input_field)
    ):
        return None
    assert select_fact.output_name is not None
    origin = _carry_origin(completion, owner, select_fact.output_name)
    if origin is None or output_field is None:
        return item
    evidence = cast(ProjectRowField, references[0].input_field)
    return ProjectModuleNestedCarryFact(
        owner=owner,
        select_fact=select_fact,
        reference=references[0],
        evidence=evidence,
        output_field=output_field,
        nullability=evidence.nullability,
        collect=origin,
    )


def _joined_carry(
    completion: ProjectCompletion,
    aggregation: ProjectConcreteJoinedAggregation,
    select_fact: ProjectModuleSelectFact,
) -> ProjectModuleNestedCarryFact | ProjectScalarReferenceResolution | None:
    """The exact nested input field carried by one joined SELECT item."""

    owner = aggregation.input_filter.entry.owner
    expression = select_fact.item.expression
    if not admits_nested_carry(
        expression,
        _derived_definition(owner),
        relation_let=owner.let_position is not None,
    ):
        return None
    namespace = aggregation.input_filter.namespace
    resolution = resolve_project_joined_namespace_reference(
        namespace,
        ProjectScalarReferenceOccurrence(
            environment=namespace.binding_environment.scalar_environment,
            expression=cast(NameExpr | DottedNameExpr, expression),
        ),
    )
    if (
        type(resolution) is not ProjectScalarReferenceResolution
        or resolution.target is None
        or not is_nested_relation_field(resolution.target.evidence)
    ):
        return None
    assert select_fact.output_name is not None
    origin = _carry_origin(completion, owner, select_fact.output_name)
    if origin is None:
        return resolution
    nullability = _source_field_parts(resolution.target.source_field)[2]
    output_field = ProjectRowField(
        name=select_fact.output_name,
        resolved_type=resolution.target.evidence.resolved_type,
        nullability=nullability,
        field_def=resolution.target.evidence.field_def,
        provenance=ProjectRowFieldProvenance(
            kind=ProjectRowFieldProvenanceKind.DIRECT_PROJECTION,
            location=_source_location(expression),
        ),
    )
    return ProjectModuleNestedCarryFact(
        owner=owner,
        select_fact=select_fact,
        reference=resolution,
        evidence=resolution.target.evidence,
        output_field=output_field,
        nullability=nullability,
        collect=origin,
        namespace=namespace,
    )


def _joined_final_fields(
    *,
    completion: ProjectCompletion,
    result: ProjectConcreteJoinedQualify,
    names: tuple[str, ...],
) -> tuple[
    tuple[ProjectCompletedOutputField, ...] | None,
    object | None,
    tuple[Diagnostic, ...],
]:
    stage = result.window_stage
    aggregation = stage.input_aggregation
    owner = aggregation.input_filter.entry.owner
    definition = _derived_definition(owner)
    select_facts = _select_facts(completion, owner)
    selected_windows = {
        item.selected_output_ordinal: item for item in stage.selected_results
    }
    stage_outputs = {
        item.selected_output_ordinal: item for item in aggregation.stage_outputs
    }
    type_symbols = _joined_type_symbols(aggregation)
    completed: list[ProjectCompletedOutputField] = []
    # Every SELECT item reports its own errors, as in a single file; the
    # first one that is not concrete blocks the outputs.
    blocker: object | None = None
    blocked: list[Diagnostic] = []
    for ordinal, (item, name, select_fact) in enumerate(
        zip(definition.select_items, names, select_facts, strict=True)
    ):
        if type(item.expression) is WindowExpr:
            source = selected_windows.get(ordinal)
            if source is None:
                return (
                    None,
                    stage if blocker is None else blocker,
                    (*blocked, *stage.diagnostics),
                )
            row_field = _field_from_value_type(
                name=name,
                value_type=source.value_type,
                role=ProjectRowResultRole.WINDOW_RESULT,
                type_symbols=type_symbols,
                provenance_kind=ProjectRowFieldProvenanceKind.DERIVED_EXPRESSION,
                location=_source_location(item.expression),
            )
        elif type(item.expression) is CollectRelationExpr:
            source = _collect_read(completion, owner, item.expression)
            resolved = source.resolved_type
            ordering = None if resolved is None else collect_read_ordering(source)
            if (
                aggregation.mode is not ProjectJoinedAggregationMode.ABSENT
                or resolved is None
                or type(ordering) is not ProjectRelationOrdering
            ):
                # The read reports its own refusal; later items still report
                # theirs.
                if blocker is None:
                    blocker = source if ordering is None else ordering
                continue
            row_field = project_collect_output_field(
                name, resolved, _source_location(item.expression)
            )
        elif aggregation.mode is ProjectJoinedAggregationMode.ABSENT and (
            carried := _joined_carry(completion, aggregation, select_fact)
        ):
            if type(carried) is not ProjectModuleNestedCarryFact:
                blocker = carried if blocker is None else blocker
                continue
            source = carried
            row_field = carried.output_field
        elif aggregation.mode is ProjectJoinedAggregationMode.ABSENT:
            analysis = analyze_project_joined_namespace_expression(
                aggregation.input_filter.namespace,
                item.expression,
                read_types=_semantic_facts(completion, owner).scalar_read_types,
            )
            if type(analysis) is ProjectNonConcreteJoinedNamespaceExpression:
                blocker = analysis if blocker is None else blocker
                blocked.extend(analysis.diagnostics)
                continue
            if type(analysis) is not ProjectConcreteJoinedNamespaceExpression:
                raise AssertionError(
                    "Joined projection lost its scalar result variant."
                )
            source = analysis
            row_field = _direct_joined_field(name=name, analysis=analysis)
            row_field = row_field or _field_from_value_type(
                name=name,
                value_type=analysis.value_type,
                role=ProjectRowResultRole.ORDINARY_ROW_VALUE,
                type_symbols=type_symbols,
                provenance_kind=(
                    ProjectRowFieldProvenanceKind.LET_DERIVED
                    if any(
                        type(resolution) is ProjectJoinedLetReferenceResolution
                        for resolution in analysis.resolutions
                    )
                    else ProjectRowFieldProvenanceKind.DERIVED_EXPRESSION
                ),
                location=_source_location(item.expression),
            )
        else:
            source = stage_outputs.get(ordinal)
            if source is None:
                return (
                    None,
                    aggregation if blocker is None else blocker,
                    (*blocked, *aggregation.diagnostics),
                )
            role = (
                ProjectRowResultRole.GROUP_KEY
                if source.role is ProjectJoinedStageOutputRole.GROUP_KEY
                else ProjectRowResultRole.AGGREGATE_RESULT
            )
            row_field = _field_from_value_type(
                name=name,
                value_type=source.value_type,
                role=role,
                type_symbols=type_symbols,
                provenance_kind=(
                    ProjectRowFieldProvenanceKind.DIRECT_PROJECTION
                    if role is ProjectRowResultRole.GROUP_KEY
                    else ProjectRowFieldProvenanceKind.AGGREGATE
                ),
                location=_source_location(item.expression),
            )
        if row_field is None:
            return None, source if blocker is None else blocker, tuple(blocked)
        completed.append(
            _completed_field(
                owner=owner,
                select_fact=select_fact,
                name=name,
                row_field=row_field,
                source=source,
            )
        )
    if blocker is not None:
        return None, blocker, tuple(blocked)
    return tuple(completed), None, ()


def joined_let_unreached_diagnostics(
    entry: object,
    read_types: Mapping[Expression, ValueType] | None = None,
) -> tuple[Diagnostic, ...]:
    """`_joined_let_unreached_diagnostics` of a historical joined terminal."""

    if type(entry) is not ProjectEffectiveOutputTerminal or (
        type(entry.joined_completion) is not ProjectNonConcreteJoinedRowSemantics
    ):
        return ()
    return _joined_let_unreached_diagnostics(
        entry.joined_completion, entry.owner, read_types
    )


def _joined_let_unreached_diagnostics(
    semantics: ProjectNonConcreteJoinedRowSemantics,
    owner: ProjectDeclarationOccurrence,
    read_types: Mapping[Expression, ValueType] | None = None,
) -> tuple[Diagnostic, ...]:
    """The diagnostics of a joined relation whose `let:` clause is not
    concrete and leaves its WHERE and SELECT items untyped, as a single file
    reports them: those of the WHERE, then those of the SELECT items as
    `_unreached_select_item_diagnostics` reports them. Each is typed with the
    values the clause admits and the type every other binding without an
    error of its own has as written, one bound to `null` (such as `k = null`)
    taking its type from where it stands, and with ``read_types``, the
    owner's typed relation reads. A read of a binding with an error of its own
    is of unknown type, and a field that does not resolve is an unknown field,
    as without the error. One that reads a field of several bindings, or a
    captured field, is left to those."""

    namespaces = semantics.namespaces
    if type(namespaces) is not ProjectNonConcreteJoinedLetNamespaces:
        return ()
    environment = namespaces.binding_environment
    definition = _derived_definition(owner)
    known = {
        **{
            value.occurrence.binding.name: value.value_type
            for value in namespaces.admitted_values
        },
        **namespaces.unadmitted_value_types,
    }
    names = {occurrence.binding.name for occurrence in namespaces.occurrences}

    def own(
        expression: Expression, *, where: bool, typed: bool = True
    ) -> list[Diagnostic]:
        found: list[Diagnostic] = []
        region = namespaces.binding_environment.region
        record = select_project_predicate_expression(
            region.conditions.predicate_expressions
            if isinstance(region, ProjectCurrentJoinRegion)
            else (),
            owner,
            expression,
        )
        if record is not None:
            expression = record.expression
            found.extend(record.diagnostics)
        if not typed:
            return found
        if where and contains_semantic_aggregate(expression):
            found.append(invalid_context_diagnostic(expression, context="where clause"))
        pending = [expression]
        captured = False
        while pending and not captured:
            node = pending.pop()
            captured = type(node) is CapturedFieldExpr
            pending.extend(child_expressions(node))
        if captured:
            return found
        value_types = scalar_read_types_within(expression, read_types)
        unresolved = False
        leaves = (
            scalar_field_reference_leaves(expression)
            if record is None
            else record.scalar_references
        )
        for leaf in leaves:
            if type(leaf) is NameExpr and leaf.name in names:
                continue
            resolution = resolve_project_joined_scalar_reference(
                environment,
                ProjectScalarReferenceOccurrence(
                    environment=environment.scalar_environment, expression=leaf
                ),
            )
            if resolution.target is not None:
                value_types[leaf] = resolution.target.value_type
            elif resolution.status is ProjectModuleCandidateBucketStatus.ABSENT:
                unresolved = True
            else:
                break
        else:
            local: list[Diagnostic] = []
            value_type = infer_row_expression(
                expression,
                RowSchema(),
                value_types,
                local,
                report_unknown_name=True,
                # As `analyze_project_joined_namespace_expression` reports one.
                field_qualifier="" if unresolved else None,
                bare_value_types=known,
                bare_value_expressions=namespaces.written_lets,
                suppressed_unknown_names=names - set(known),
                relation_columns=read_types,
                failed_relationship_calls=() if record is None else record.failed_calls,
            )
            owned = {id(d) for d in (() if record is None else record.diagnostics)}
            found.extend(
                diagnostic for diagnostic in local if id(diagnostic) not in owned
            )
            if (
                where
                and not any(item.severity is Severity.ERROR for item in local)
                and (
                    bool_diagnostic := semantic_predicates._check_bool_expression(
                        expression,
                        context="where clause",
                        expression_value_types=value_types,
                        explained=value_type.kind is ValueTypeKind.KNOWN
                        or unknown_explained(
                            expression, local, RowSchema(), namespaces.written_lets
                        ),
                        row_schema=RowSchema(),
                        lets=namespaces.written_lets,
                    )
                )
                is not None
            ):
                found.append(bool_diagnostic)
        return found

    where_clause = definition.where_clause
    return (
        *(() if where_clause is None else own(where_clause.expression, where=True)),
        *_unreached_select_item_diagnostics(
            definition,
            lambda item, typed: own(item.expression, where=False, typed=typed),
            environment,
            names,
        ),
    )


def _unreached_joined_select_diagnostics(
    completion: ProjectCompletion,
    result: ProjectNonConcreteJoinedQualify,
) -> tuple[Diagnostic, ...]:
    """The errors of a joined relation's WHERE that is not concrete, then those
    of its SELECT items, which that WHERE leaves unreached, as
    `_unreached_select_item_diagnostics` reports them, typed as the output
    would be. Every other stage keeps its own diagnostics."""

    aggregation = result.window_stage.input_aggregation
    row_filter = aggregation.input_filter
    if type(row_filter) is not ProjectNonConcreteJoinedRowFilter:
        return ()
    owner = row_filter.entry.owner
    definition = _derived_definition(owner)
    read_types = _semantic_facts(completion, owner).scalar_read_types
    namespace = row_filter.namespace
    return (
        *row_filter.diagnostics,
        *_unreached_select_item_diagnostics(
            definition,
            lambda item, typed: (
                analyze_project_joined_namespace_expression(
                    namespace, item.expression, read_types=read_types
                ).diagnostics
                if typed
                else ()
            ),
            namespace.binding_environment,
            {value.occurrence.binding.name for value in namespace.let_values},
        ),
    )


def _unreached_select_item_diagnostics(
    definition: TableDef | QueryDef,
    errors: Callable[[SelectItem, bool], Iterable[Diagnostic]],
    environment: ProjectJoinedScalarBindingEnvironment,
    let_names: Collection[str],
) -> tuple[Diagnostic, ...]:
    """The diagnostics of the SELECT items of a joined relation whose WHERE
    or `let:` clause is not concrete and leaves them unreached, as
    `_select_item_diagnostics` reports them. ``errors(item, typed)`` are the
    item's errors, its own read errors included only when ``typed``. An item
    is typed unless it is a window or, with GROUP BY, an aggregate or a
    Collect read; with aggregates and no GROUP BY, none is. The callers'
    ``errors`` differ: after a failing WHERE the concrete `let:` namespace
    analyses an item; after a failing `let:` there is none, so an item is
    typed with the values the clause admits. A field read resolves in
    ``environment``, a bare name in ``let_names`` being no field read.

    With GROUP BY, an item that repeats no earlier output name reports as in
    a single file (`group_by.project_grouped_schema`): a field read without
    errors of its own is PIE-S2318 unless it reads a GROUP BY key, and any
    other scalar is PIE-S2319 beside its own errors, in single-file order. A
    field read is left alone while a GROUP BY key reads no one field. Any
    other item that repeats no name keeps the order of its own errors, which
    for a call such as `abs(rows.nosuch, 1)` is not the single-file one."""

    def field_of(
        expression: NameExpr | DottedNameExpr,
    ) -> ProjectScalarEnvironmentField | None:
        if type(expression) is NameExpr and expression.name in let_names:
            return None
        return resolve_project_joined_scalar_reference(
            environment,
            ProjectScalarReferenceOccurrence(
                environment=environment.scalar_environment, expression=expression
            ),
        ).target

    mode = _mode(definition)
    clause = definition.group_by_clause
    keys = () if clause is None else tuple(field_of(item.key) for item in clause.items)

    def own(_: int, item: SelectItem, repeated: bool) -> tuple[Diagnostic, ...]:
        expression = item.expression
        typed = type(expression) is not WindowExpr and (
            mode is ProjectJoinedAggregationMode.ABSENT
            or mode is ProjectJoinedAggregationMode.GROUPED
            and type(expression) is not CollectRelationExpr
            and not contains_semantic_aggregate(expression)
        )
        found = tuple(errors(item, typed))
        if not typed or repeated or mode is ProjectJoinedAggregationMode.ABSENT:
            return found
        if not isinstance(expression, (NameExpr, DottedNameExpr)):
            return tuple(
                sorted(
                    (*found, _scalar_grouped_projection_diagnostic(expression)),
                    key=_diagnostic_order,
                )
            )
        field = None if found else field_of(expression)
        if field is None or any(key is None or key is field for key in keys):
            return found
        return (_non_grouped_projection_diagnostic(expression),)

    return _select_item_diagnostics(definition.select_items, own)


def _repeated_joined_select_diagnostics(
    completion: ProjectCompletion,
    result: ProjectConcreteJoinedQualify,
) -> tuple[Diagnostic, ...]:
    """The diagnostics of a joined relation whose SELECT repeats an output
    name, every item named, as `_select_item_diagnostics` reports them, where
    an item's own errors are those `_joined_final_fields` would report of it,
    in single-file order. With GROUP BY or aggregates, a repeated output name
    is an issue of the aggregation
    (`project_joined_aggregation._build_stage_outputs`), which is then not
    concrete and reports it (`_repeated_aggregated_select_diagnostics`), so
    a concrete qualify reaches here only without them."""

    aggregation = result.window_stage.input_aggregation
    if aggregation.mode is not ProjectJoinedAggregationMode.ABSENT:
        raise AssertionError("A concrete joined aggregation repeats no output name.")
    owner = aggregation.input_filter.entry.owner
    read_types = _semantic_facts(completion, owner).scalar_read_types
    items = _derived_definition(owner).select_items
    select_facts = _select_facts(completion, owner)
    # One select fact per SELECT item, in order, as `_joined_final_fields`
    # zips them.
    if len(select_facts) != len(items):
        raise AssertionError("Joined projection lost a select fact.")

    def own(ordinal: int, item: SelectItem, _: bool) -> tuple[Diagnostic, ...]:
        if type(item.expression) in {WindowExpr, CollectRelationExpr} or (
            _joined_carry(completion, aggregation, select_facts[ordinal])
        ):
            return ()
        analysis = analyze_project_joined_namespace_expression(
            aggregation.input_filter.namespace,
            item.expression,
            read_types=read_types,
        )
        if type(analysis) is ProjectNonConcreteJoinedNamespaceExpression:
            return tuple(sorted(analysis.diagnostics, key=_diagnostic_order))
        if type(analysis) is not ProjectConcreteJoinedNamespaceExpression:
            raise AssertionError("Joined projection lost its scalar result variant.")
        # As in `_joined_final_fields`, a concrete item types its output and
        # reports nothing.
        return ()

    return _select_item_diagnostics(items, own)


def _repeated_aggregated_select_diagnostics(
    completion: ProjectCompletion,
    result: ProjectNonConcreteJoinedQualify,
) -> tuple[Diagnostic, ...]:
    """The diagnostics of a joined relation with GROUP BY or aggregates whose
    WHERE holds and whose SELECT repeats an output name, as a single file
    reports them: the aggregation's, in its order, where each repeated item's
    PIE-S2305 and its own errors stand as `_repeated_item_diagnostics` gives
    them. A repeated item's own errors are those of its aggregate and, with
    GROUP BY, those of a scalar item's analysis. Without a repeated name this
    is empty, and the aggregation reports its own diagnostics, also those of
    an item that repeats no name."""

    aggregation = result.window_stage.input_aggregation
    if type(aggregation) is not ProjectNonConcreteJoinedAggregation:
        return ()
    repeats = tuple(
        issue
        for issue in aggregation.selected_output_issues
        if issue.kind is ProjectJoinedSelectedOutputIssueKind.DUPLICATE_OUTPUT_NAME
    )
    if not repeats:
        return ()
    input_filter = repeats[0].input_filter
    owner = input_filter.entry.owner
    grouped = _mode(_derived_definition(owner)) is ProjectJoinedAggregationMode.GROUPED
    read_types = _semantic_facts(completion, owner).scalar_read_types
    groups: dict[int, tuple[Diagnostic, ...]] = {}
    ordinals: dict[int, int] = {}
    for issue in repeats:
        ordinal, item = issue.selected_output_ordinal, issue.item
        if ordinal is None or item is None:
            raise AssertionError("A repeated output name is one SELECT item.")
        reported = (
            *issue.diagnostics,
            *(
                diagnostic
                for aggregate in aggregation.aggregate_results
                if type(aggregate) is ProjectJoinedAggregateIssue
                and aggregate.selected_output_ordinal == ordinal
                for diagnostic in aggregate.diagnostics
            ),
        )
        ordinals.update((id(diagnostic), ordinal) for diagnostic in reported)
        expression = item.expression
        own: tuple[Diagnostic, ...] = ()
        if (
            grouped
            and type(expression) not in {WindowExpr, CollectRelationExpr}
            and not contains_semantic_aggregate(expression)
        ):
            analysis = analyze_project_joined_namespace_expression(
                input_filter.namespace, expression, read_types=read_types
            )
            if type(analysis) is ProjectNonConcreteJoinedNamespaceExpression:
                own = analysis.diagnostics
        groups[ordinal] = _repeated_item_diagnostics(item, (*reported, *own))
    found: list[Diagnostic] = []
    for diagnostic in aggregation.diagnostics:
        ordinal = ordinals.get(id(diagnostic))
        if ordinal is None:
            found.append(diagnostic)
        elif ordinal in groups:
            found.extend(groups.pop(ordinal))
    if groups:
        raise AssertionError("A repeated output name lost its PIE-S2305.")
    return tuple(found)


def _select_item_diagnostics(
    items: Sequence[SelectItem],
    own: Callable[[int, SelectItem, bool], Iterable[Diagnostic]],
) -> tuple[Diagnostic, ...]:
    """In item order, the errors ``own(ordinal, item, repeated)`` of each
    SELECT item, with PIE-S2305 at an item that repeats an earlier output
    name, as a single file reports them: a repeated item's as
    `_repeated_item_diagnostics` gives them, and every other item's in the
    order ``own`` gives them. Of the callers,
    `_repeated_joined_select_diagnostics` gives each item's errors sorted;
    `_unreached_select_item_diagnostics` sorts only a grouped scalar item's,
    and every other item keeps the order of its analysis."""

    outputs: set[str] = set()
    found: list[Diagnostic] = []
    for ordinal, item in enumerate(items):
        repeated = _repeated_output_name(item, outputs)
        errors = tuple(own(ordinal, item, bool(repeated)))
        found.extend(
            _repeated_item_diagnostics(item, (*repeated, *errors))
            if repeated
            else errors
        )
    return tuple(found)


def _repeated_item_diagnostics(
    item: SelectItem, diagnostics: Iterable[Diagnostic]
) -> tuple[Diagnostic, ...]:
    """The PIE-S2305 and own errors, ``diagnostics``, of a SELECT item that
    repeats an earlier output name, as a single file reports them.

    A single file reports an unknown bare name (PIE-S2102) only where it
    builds the relation's row, which skips a repeated item
    (`relation_schemas._project_schema`, `group_by.project_grouped_schema`),
    so a repeated bare name, aliased or not, drops that error. It keeps every
    other error of a repeated item: an ambiguous (PIE-S2335) or unknown dotted
    JOIN read (`joins.join_post_pass`), an aggregate's or a computed output's
    own errors.

    A single file sorts all its diagnostics by `analyzer._diagnostic_order`
    (`analyzer._analyze`); a project does not sort a relation's diagnostics
    in general, so these are sorted by it here."""

    bare = type(item.expression) is NameExpr
    return tuple(
        sorted(
            (
                diagnostic
                for diagnostic in diagnostics
                if not bare or diagnostic.code != "PIE-S2102"
            ),
            key=_diagnostic_order,
        )
    )


def _repeated_output_name(
    item: SelectItem, outputs: set[str]
) -> tuple[Diagnostic, ...]:
    """PIE-S2305 when ``item`` repeats one of ``outputs``, the output names of
    the items before it, which it joins, as `_output_names` reports it once
    the stages before the projection complete."""

    output = _projection_output_name(item)
    if output is None:
        return ()
    repeated = output in outputs
    outputs.add(output)
    return (_duplicate_projection_diagnostic(item, output),) if repeated else ()


def _order_direction(item: OrderItem) -> ProjectRelationOrderDirection:
    return ProjectRelationOrderDirection(
        "asc" if item.direction is None else item.direction
    )


def _prepare_relation_order_inputs(
    item: ProjectRelationOrderItem,
) -> tuple[ProjectRelationOrderInput, ...]:
    """NEW binding preparation only where no resolved occurrence ledger exists."""
    source = item.source
    values = []
    if isinstance(source, ProjectNoJoinScalarExpression):
        definition = _derived_definition(item.owner)
        references = _order_expression_reference_facts(
            owner=item.owner,
            container_ordinal=item.source_ordinal,
            item=item.item,
            relation_qualifier=definition.from_clause.binding_name
            or definition.from_clause.source_name,
            input_schema=source.input_schema,
            let_scope=source.let_scope,
        )
        for reference in references:
            target = reference.input_field
            if target is None and len(reference.let_candidates) == 1:
                target = reference.let_candidates[0]
            values.append(
                (
                    reference.expression,
                    reference,
                    target,
                    target.expression if isinstance(target, LetBinding) else target,
                    source.value_types[reference.expression],
                )
            )
    elif isinstance(source, ProjectConcreteJoinedNamespaceExpression):
        for reference in source.resolutions:
            target = reference.target
            values.append(
                (
                    reference.reference.expression,
                    reference,
                    reference.target.occurrence
                    if isinstance(reference, ProjectJoinedLetReferenceResolution)
                    else target,
                    target,
                    source.value_types[reference.reference.expression],
                )
            )
    else:
        # The normal ORDER resolver already chose this exact group/window target.
        target = (
            source.target_occurrences[0]
            if isinstance(source, ProjectModuleClauseDependencyFact)
            else source
        )
        determination = (
            source.stage_output
            if isinstance(source, ProjectJoinedWindowInputBinding)
            else target
        )
        values.append((item.expression, source, target, determination, item.value_type))
    return tuple(
        ProjectRelationOrderInput(
            item=item,
            expression=expression,
            position=i,
            resolution=resolution,
            target=target,
            determination_target=determination,
            value_type=value_type,
        )
        for i, (expression, resolution, target, determination, value_type) in enumerate(
            values
        )
    )


def _joined_order_output_ambiguity(
    namespace: ProjectJoinedScalarNamespace,
    definition: _DerivedRelation,
    key: Expression,
) -> Diagnostic | None:
    """Refuse an ungrouped ORDER BY key, named alone, that is both an input
    field and a SELECT output of another value, as a single file does.

    An output of that same field, also through `let` names, reads the same
    value; a `let` name is never an input field.
    """

    if type(key) is not NameExpr or any(
        value.occurrence.binding.name == key.name for value in namespace.let_values
    ):
        return None
    environment = namespace.binding_environment

    def field(expression: Expression) -> ProjectScalarEnvironmentField | None:
        if type(expression) is not NameExpr and type(expression) is not DottedNameExpr:
            return None
        return resolve_project_joined_scalar_reference(
            environment,
            ProjectScalarReferenceOccurrence(
                environment=environment.scalar_environment, expression=expression
            ),
        ).target

    target = field(key)
    if target is None or all(
        type(selected.expression) is not WindowExpr
        and field(let_value(selected.expression, RowSchema(), namespace.written_lets))
        is target
        for selected in definition.select_items
        if _projection_output_name(selected) == key.name
    ):
        return None
    binding = next(
        item.binding.name
        for item in environment.bindings
        if any(candidate is target for candidate in item.fields)
    )
    return order_output_ambiguity_diagnostic(key, f"{binding}.{key.name}")


def _no_join_shape_diagnostics(
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    key: Expression,
) -> tuple[Diagnostic, ...]:
    """The errors an ungrouped no-JOIN ORDER BY key has only because a field
    of a shape is that shape, also through a `let` name, as in a single file;
    its other types are not checked here."""

    shape_lets = let_scope.binding_value_types
    # A project reads a `let` name whose value is a shape as it reads the
    # field: unknown.
    project_lets = {
        name: value_type
        for name, value_type in shape_lets.items()
        if value_type.kind is not ValueTypeKind.KNOWN
        or value_type.resolved_type.kind is not TypeKind.SHAPE
    }

    def infer(
        schema: RowSchema, found: list[Diagnostic], lets: Mapping[str, ValueType]
    ) -> ValueType:
        return infer_row_expression(
            key,
            schema,
            {},
            found,
            report_unknown_name=True,
            field_qualifier=definition.from_clause.binding_name
            or definition.from_clause.source_name,
            bare_value_types=lets,
            # Each typing writes the values in with its own types.
            bare_value_expressions=checked_let_values(
                let_scope, let_scope.binding_expressions
            ),
        )

    reported: list[Diagnostic] = []
    infer(
        project_row_schema_to_semantic_row_schema(input_schema), reported, project_lets
    )
    first = tuple(reported)
    add_shape_typed_diagnostics(
        input_schema,
        reported,
        0,
        lambda schema, found: infer(schema, found, shape_lets),
    )
    return tuple(
        item
        for item in reported
        if item not in first and item.severity is Severity.ERROR
    )


def _no_join_order_output_ambiguity(
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    key: Expression,
) -> Diagnostic | None:
    """The ORDER BY output-name ambiguity of a no-JOIN relation, as a single
    file reports it."""

    if type(key) is not NameExpr:
        return None
    return order_output_ambiguity(
        key,
        definition,
        project_row_schema_to_semantic_row_schema(input_schema),
        let_scope.binding_expressions,
        let_names={binding.name for binding in let_scope.bindings},
    )


def _order_output_name_diagnostic(
    expression: NameExpr, *, joined: bool = True
) -> Diagnostic:
    """PIE-S2102 for a key that names a SELECT output alone in a relation
    whose completion does not order by one yet: one with JOIN inputs, or one
    without that a project completes, such as one with `any(...)` or
    QUALIFY."""

    span = expression.span
    relation = (
        "a project relation with JOIN inputs" if joined else "this project relation"
    )
    return Diagnostic(
        code="PIE-S2102",
        severity=Severity.ERROR,
        message=(
            f"Unknown field: {expression.name}; {relation} cannot order by a "
            "SELECT output yet (restate its expression, or bind it with `let` "
            "and order by that name)"
        ),
        location=SourceLocation(
            path=span.path,
            line=span.line,
            column=span.column,
            end_line=span.end_line,
            end_column=span.end_column,
        ),
    )


def _joined_fallback_is_absent(
    analysis: ProjectNonConcreteJoinedNamespaceExpression,
) -> bool:
    return bool(analysis.resolutions) and all(
        type(resolution) is ProjectScalarReferenceResolution
        and resolution.status is ProjectModuleCandidateBucketStatus.ABSENT
        for resolution in analysis.resolutions
    )


def _joined_relation_ordering(
    result: ProjectConcreteJoinedQualify,
) -> ProjectRelationOrderingResult:
    stage = result.window_stage
    aggregation = stage.input_aggregation
    owner = aggregation.input_filter.entry.owner
    definition = _derived_definition(owner)
    clause = definition.order_by_clause
    if clause is None:
        return None
    if aggregation.mode is ProjectJoinedAggregationMode.GLOBAL:
        return ProjectNonConcreteRelationOrdering(
            owner=owner,
            clause=clause,
            reason=(ProjectRelationOrderingNonConcreteReason.GLOBAL_ORDER_UNSUPPORTED),
            blocker=aggregation,
        )

    ordered: list[ProjectRelationOrderItem] = []
    for ordinal, item in enumerate(clause.items):
        expression = item.expression
        source: ProjectRelationOrderSource
        value_type: ValueType
        if aggregation.mode is ProjectJoinedAggregationMode.GROUPED:
            if type(expression) is not NameExpr:
                diagnostic = _grouped_order_by_unsupported_diagnostic(expression)
                return ProjectNonConcreteRelationOrdering(
                    owner=owner,
                    clause=clause,
                    reason=(
                        ProjectRelationOrderingNonConcreteReason.GROUPED_ORDER_UNSUPPORTED
                    ),
                    blocker=item,
                    diagnostics=(diagnostic,),
                )
            input_candidates = stage.post_window.pre_window.candidates(expression)
            selected_candidates = stage.post_window.selected_candidates(expression.name)
            if len(input_candidates) == 1:
                source = input_candidates[0]
                value_type = source.value_type
            elif not input_candidates and len(selected_candidates) == 1:
                source = selected_candidates[0]
                value_type = source.value_type
            else:
                diagnostic = _grouped_order_by_unsupported_diagnostic(expression)
                return ProjectNonConcreteRelationOrdering(
                    owner=owner,
                    clause=clause,
                    reason=(
                        ProjectRelationOrderingNonConcreteReason.GROUPED_ORDER_UNSUPPORTED
                    ),
                    blocker=(input_candidates, selected_candidates),
                    diagnostics=(diagnostic,),
                )
        else:
            ambiguity = _joined_order_output_ambiguity(
                aggregation.input_filter.namespace, definition, expression
            )
            if ambiguity is not None:
                return ProjectNonConcreteRelationOrdering(
                    owner=owner,
                    clause=clause,
                    reason=(
                        ProjectRelationOrderingNonConcreteReason.EXPRESSION_NON_CONCRETE
                    ),
                    blocker=item,
                    diagnostics=(ambiguity,),
                )
            analysis = analyze_project_joined_namespace_expression(
                aggregation.input_filter.namespace,
                expression,
            )
            if type(analysis) is ProjectConcreteJoinedNamespaceExpression:
                source = analysis
                value_type = analysis.value_type
            else:
                if type(analysis) is not ProjectNonConcreteJoinedNamespaceExpression:
                    raise AssertionError("Joined ORDER lost its scalar result variant.")
                selected_candidates = (
                    stage.post_window.selected_candidates(expression.name)
                    if type(expression) is NameExpr
                    and _joined_fallback_is_absent(analysis)
                    else ()
                )
                if len(selected_candidates) != 1:
                    # Project SQL has no ordering by a SELECT output other
                    # than a window result yet.
                    if (
                        type(expression) is NameExpr
                        and not selected_candidates
                        and _joined_fallback_is_absent(analysis)
                        and any(
                            _projection_output_name(selected) == expression.name
                            for selected in definition.select_items
                        )
                    ):
                        analysis = replace(
                            analysis,
                            diagnostics=(_order_output_name_diagnostic(expression),),
                        )
                    return ProjectNonConcreteRelationOrdering(
                        owner=owner,
                        clause=clause,
                        reason=(
                            ProjectRelationOrderingNonConcreteReason.EXPRESSION_NON_CONCRETE
                        ),
                        blocker=analysis,
                        diagnostics=analysis.diagnostics,
                    )
                source = selected_candidates[0]
                value_type = source.value_type
        ordered.append(
            ProjectRelationOrderItem(
                owner=owner,
                clause=clause,
                source_ordinal=ordinal,
                item=item,
                expression=expression,
                direction=_order_direction(item),
                value_type=value_type,
                source=source,
            )
        )
    return ProjectRelationOrdering(
        owner=owner,
        clause=clause,
        items=tuple(ordered),
        prepared_inputs=tuple(_prepare_relation_order_inputs(item) for item in ordered),
    )


def mixed_aggregate_diagnostics(
    aggregation: ProjectNonConcreteJoinedAggregation,
    read_types: Mapping[Expression, ValueType] | None = None,
) -> tuple[tuple[Diagnostic, ...], bool]:
    """What a single file reports of a joined relation whose aggregate is
    mixed with another projection without GROUP BY (PIE-S2312), which leaves
    its SELECT items, QUALIFY and ORDER BY unchecked here, and whether one of
    their reads fails as a single file counts it.

    The errors are those of the reads that fail in a window, selected, named
    or hidden in QUALIFY, and in QUALIFY; then of each SELECT item without an
    aggregate, a window, a Collect read or a nested field read (which report
    their own), such as an unknown or ambiguous field or a type error, as a
    JOIN relation without aggregates reports them (for an item that repeats
    an output name, those that `_repeated_item_diagnostics` keeps: a repeated
    bare name drops its PIE-S2102); then of QUALIFY as a single file checks it
    there (`_mixed_qualify_diagnostics`); then of each ORDER BY key, by the
    single-file ladder `append_order_key_diagnostics`.

    Only how a key reads its names differs from a single file, which narrows
    them over its input row and `let:` and window-output value types inside
    `type_relation_expressions`; a project JOIN relation reads them through
    its joined scalar namespace instead, so the two share the ladder but not
    the narrowing: a name that is both an input field and an output of another
    value is ambiguous; a name alone that no input field or `let:` binds reads
    the SELECT output of that name, where a window output is an unknown field
    and a name that several outputs share reads nothing; and, as over an input
    row of unknown type, a name that no `let:` binds is an input field, except
    one that the joined row does not have.

    A read fails, as in a single file, where a SELECT item, a window's
    arguments and keys, QUALIFY or an ORDER BY key reads a name that several
    inputs have or a dotted name of no field; a single file then checks no
    aggregate's JOIN fan-out (PIE-S2381), and reports only that read's error
    there. ``read_types`` is the owner's typed relation reads, taken by the
    caller under the guard the joined WHERE (`build_project_joined_row_filter`)
    and `joined_let_unreached_diagnostics` take them under: None unless the
    owner has exactly one semantic fact, so these reads are typed as that
    WHERE's are. tests/test_semantic_join_grouping.py compares both over the
    same text.
    """

    input_filter = aggregation.input_filter
    if type(input_filter) is not ProjectConcreteJoinedRowFilter:
        return (), False
    namespace = input_filter.namespace
    definition = _derived_definition(input_filter.entry.owner)
    clause = definition.order_by_clause
    keys = () if clause is None else tuple(item.expression for item in clause.items)
    predicate = (
        None
        if definition.qualify_clause is None
        else definition.qualify_clause.expression
    )
    hidden = () if predicate is None else tuple(_window_expressions(predicate))
    reported = {
        issue.selected_output_ordinal
        for issue in aggregation.selected_output_issues
        if issue.kind
        in {
            ProjectJoinedSelectedOutputIssueKind.COLLECT_READ_PROJECTION,
            ProjectJoinedSelectedOutputIssueKind.NESTED_FIELD_PROJECTION,
        }
    }
    found: list[Diagnostic] = []
    analyses: list[ProjectJoinedNamespaceExpressionResult] = []
    failed: set[SourceLocation] = set()

    def fails(analysis: ProjectJoinedNamespaceExpressionResult) -> bool:
        return any(
            type(resolution) is ProjectScalarReferenceResolution
            and resolution.target is None
            and (
                resolution.status is ProjectModuleCandidateBucketStatus.AMBIGUOUS
                or (
                    resolution.status is ProjectModuleCandidateBucketStatus.ABSENT
                    and type(resolution.reference.expression) is DottedNameExpr
                )
            )
            for resolution in analysis.resolutions
        )

    # A window, named or not, selected or hidden in QUALIFY, and QUALIFY
    # outside its windows report here only the reads that fail, as a single
    # file's JOIN reads check them.
    read_roots = (
        *(
            root
            for window in (
                *(
                    selected.expression
                    for selected in definition.select_items
                    if type(selected.expression) is WindowExpr
                ),
                *hidden,
            )
            if type(window) is WindowExpr
            for root in (
                *window.call.arguments,
                *window.spec.partition_by,
                *(item.expression for item in window.spec.order_by),
            )
        ),
        *(
            root
            for declaration in definition.named_windows
            if declaration.spec is not None
            for root in (
                *declaration.spec.partition_by,
                *(item.expression for item in declaration.spec.order_by),
            )
        ),
        *(() if predicate is None else (predicate,)),
    )
    for root in read_roots:
        for leaf in scalar_field_reference_leaves(root):
            analysis = analyze_project_joined_namespace_expression(
                namespace, leaf, read_types
            )
            analyses.append(analysis)
            if fails(analysis):
                found.extend(analysis.diagnostics)
                failed.add(_source_location(leaf))
    item_types = {
        aggregate.selected_output_ordinal: aggregate.result_value_type
        for aggregate in aggregation.aggregate_results
        if type(aggregate) is ProjectJoinedAggregateOccurrence
    }
    output_names: set[str] = set()
    for ordinal, selected in enumerate(definition.select_items):
        # Only selects which of the item's errors are kept: its PIE-S2305 is
        # reported with the aggregation's own diagnostics.

        repeats = bool(_repeated_output_name(selected, output_names))
        expression = selected.expression
        if type(expression) in {CollectRelationExpr, WindowExpr}:
            continue
        analysis = analyze_project_joined_namespace_expression(
            namespace, expression, read_types
        )
        analyses.append(analysis)
        if type(analysis) is ProjectConcreteJoinedNamespaceExpression:
            item_types.setdefault(ordinal, analysis.value_type)
        if not (ordinal in reported or contains_semantic_aggregate(expression)):
            found.extend(
                _repeated_item_diagnostics(selected, analysis.diagnostics)
                if repeats
                else analysis.diagnostics
            )
    lets = {
        value.occurrence.binding.name: value.normalized_expression
        for value in namespace.let_values
    }
    if predicate is not None:
        found.extend(
            diagnostic
            for diagnostic in _mixed_qualify_diagnostics(
                namespace, definition, predicate, hidden, lets, item_types
            )
            # As a single file keeps only a failed read's own error there.
            if diagnostic.location not in failed
        )

    def resolve(key: Expression) -> tuple[Mapping[str, Expression], set[str]]:
        ambiguity = _joined_order_output_ambiguity(namespace, definition, key)
        if ambiguity is not None:
            found.append(ambiguity)
            return lets, set()
        analysis = analyze_project_joined_namespace_expression(
            namespace, key, read_types
        )
        analyses.append(analysis)
        name = (
            key.name
            if type(key) is NameExpr
            and key.name not in lets
            and type(analysis) is ProjectNonConcreteJoinedNamespaceExpression
            and _joined_fallback_is_absent(analysis)
            else None
        )
        outputs = tuple(
            selected.expression
            for selected in definition.select_items
            if name is not None and _projection_output_name(selected) == name
        )
        key_lets: Mapping[str, Expression] = lets
        if (
            name is not None
            and len(outputs) == 1
            and type(outputs[0]) is not WindowExpr
        ):
            # The key reads that output, as a single file types it with the
            # output's type: the name's own unknown-field error is dropped,
            # the output's errors stand at its SELECT item, and PIE-S2380
            # inlines the output, whose names that read nothing are no input
            # fields.
            key_lets = {**lets, name: outputs[0]}
            analysis = analyze_project_joined_namespace_expression(
                namespace, outputs[0], read_types
            )
        elif len(outputs) < 2:
            found.extend(analysis.diagnostics)
        return key_lets, {
            reference.name
            for resolution in analysis.resolutions
            if type(resolution) is ProjectScalarReferenceResolution
            and resolution.target is None
            and resolution.status is ProjectModuleCandidateBucketStatus.ABSENT
            and type(reference := resolution.reference.expression) is NameExpr
        }

    for key in keys:
        # The relation has an aggregate, as its PIE-S2312 says.
        append_order_key_diagnostics(
            key,
            found,
            resolve,
            input_schema=RowSchema(is_unknown=True),
            aggregated=True,
            bare_constants=True,
        )
    return tuple(found), any(fails(analysis) for analysis in analyses)


def _mixed_qualify_diagnostics(
    namespace: ProjectJoinedScalarNamespace,
    definition: _DerivedRelation,
    predicate: Expression,
    hidden: tuple[WindowExpr, ...],
    lets: Mapping[str, Expression],
    item_types: Mapping[int, ValueType],
) -> list[Diagnostic]:
    """A single file's checks of the QUALIFY of a relation with aggregates and
    no GROUP BY, which reads one group without keys: each hidden window is
    refused (PIE-S2103) by the single-file window analysis, which reads none
    of its inputs then, and the rest is the single-file
    `append_qualify_diagnostics`, over the joined row as a single file types
    it, keyed `binding.field` (`semantic.joins._joined_rows`), built here from
    the joined scalar namespace's visible fields and their types."""

    found: list[Diagnostic] = []
    value_types: dict[Expression, ValueType] = {}
    for ordinal, window in enumerate(hidden, len(definition.select_items)):
        analyze_window_expression(
            definition=definition,
            item=SelectItem(alias=None, expression=window, span=window.span),
            selected_output_ordinal=ordinal,
            source_id=window.span.path or definition.name,
            input_schema=RowSchema(is_unknown=True),
            field_qualifier=(
                definition.from_clause.binding_name
                or definition.from_clause.source_name
            ),
            value_types={},
            diagnostics=found,
            let_value_types={},
            let_expressions={},
            let_extrema=False,
            allow_hidden=True,
            allow_aggregate_windows=True,
        )
        value_types[window] = _UNKNOWN_VALUE_TYPE
    fields: dict[str, RowField] = {}
    for binding in namespace.binding_environment.bindings:
        for item in binding.fields:
            key = f"{binding.binding.name}.{item.evidence.name}"
            fields[key] = RowField(
                name=key,
                resolved_type=item.value_type.resolved_type,
                nullability=item.value_type.nullability,
                definition=item.evidence.field_def,
            )
    names = [_projection_output_name(selected) for selected in definition.select_items]
    append_qualify_diagnostics(
        predicate,
        definition,
        RowSchema(fields=fields, joined=True),
        value_types,
        found,
        let_value_types={
            value.occurrence.binding.name: value.value_type
            for value in namespace.let_values
        },
        let_expressions=lets,
        # The joined `let:` stage is concrete only without errors.
        rejected_lets=set(),
        output_types={
            name: item_types.get(ordinal, _UNKNOWN_VALUE_TYPE)
            for ordinal, name in enumerate(names)
            if name is not None and names.count(name) == 1
        },
        single_file=True,
    )
    return found


def _joined_row_domain(
    result: ProjectConcreteJoinedQualify,
) -> ProjectCompletedRowDomain:
    aggregation = result.window_stage.input_aggregation
    if aggregation.mode is ProjectJoinedAggregationMode.ABSENT:
        return ProjectCompletedRowDomain(
            kind=ProjectCompletedRowDomainKind.PRESERVED,
            preserved=result.preservation.intrinsic_grain,
        )
    if aggregation.mode is ProjectJoinedAggregationMode.GLOBAL:
        return ProjectCompletedRowDomain(kind=ProjectCompletedRowDomainKind.GLOBAL)
    return ProjectCompletedRowDomain(
        kind=ProjectCompletedRowDomainKind.GROUPED,
        grouped_basis=aggregation.group_keys,
    )


def _window_output_value_type(output: ProjectModuleWindowOutputFact) -> ValueType:
    fact = output.project_fact
    if (
        output.status is not ProjectModuleCandidateBucketStatus.CONCRETE
        or fact is None
        or fact.semantic_fact.result.value_type is None
    ):
        raise ValueError("Concrete replay window requires one exact result type.")
    return fact.semantic_fact.result.value_type


def _no_join_window_scope(
    *,
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    mode: ProjectJoinedAggregationMode,
    base_schema: ProjectRowSchema,
) -> WindowInputScope:
    semantic_input = project_row_schema_to_semantic_row_schema(input_schema)
    value_types: dict[Expression, ValueType] = {}
    for item in definition.select_items:
        if type(item.expression) is WindowExpr:
            continue
        name = _projection_output_name(item)
        field = None if name is None else base_schema.fields.get(name)
        if field is not None:
            value_types[item.expression] = project_row_field_to_semantic_value_type(
                field,
                field.nullability,
            )
    if mode is not ProjectJoinedAggregationMode.GLOBAL:
        return build_window_input_scope(
            definition=definition,
            input_schema=semantic_input,
            field_qualifier=definition.from_clause.binding_name
            or definition.from_clause.source_name,
            value_types=value_types,
            let_value_types=let_scope.value_types,
            let_expressions=let_scope.binding_expressions,
        )
    semantic_output = project_row_schema_to_semantic_row_schema(base_schema)
    return WindowInputScope(
        kind=WindowInputScopeKind.GROUPED_RESULT,
        row_schema=semantic_output,
        bindings=tuple(
            WindowInputBinding(
                name=field.name,
                value_type=project_row_field_to_semantic_value_type(
                    field,
                    field.nullability,
                ),
                origin=WindowInputOriginKind.AGGREGATE_RESULT,
                target_name=field.name,
            )
            for field in base_schema.fields.values()
        ),
        allows_qualified_fields=False,
        has_valid_group_aggregate=True,
    )


def _no_join_qualify_candidates(
    owner: ProjectDeclarationOccurrence,
    scope: WindowInputScope,
    selected_windows: tuple[ProjectModuleWindowOutputFact, ...],
    expression: NameExpr | DottedNameExpr,
) -> tuple[ProjectNoJoinQualifyCandidate, ...]:
    definition = _derived_definition(owner)
    if type(expression) is NameExpr:
        return (
            *(item for item in scope.bindings if item.name == expression.name),
            *(item for item in selected_windows if item.output_name == expression.name),
        )
    if (
        type(expression) is not DottedNameExpr
        or not scope.allows_qualified_fields
        or len(expression.parts) != 2
        or expression.parts[0]
        != (definition.from_clause.binding_name or definition.from_clause.source_name)
    ):
        return ()
    name = expression.parts[1]
    return tuple(
        item
        for item in scope.bindings
        if item.name == name and item.origin is WindowInputOriginKind.UPSTREAM_FIELD
    )


def _no_join_qualify_candidate_value_type(
    candidate: ProjectNoJoinQualifyCandidate,
) -> ValueType:
    if type(candidate) is WindowInputBinding:
        return candidate.value_type
    if type(candidate) is ProjectModuleWindowOutputFact:
        return _window_output_value_type(candidate)
    raise TypeError("No-JOIN QUALIFY candidate must be exact.")


def _validate_no_join_qualify_predicate(result: ProjectNoJoinQualify) -> None:
    predicate = result.predicate
    clause = result.clause
    if predicate is None or type(clause) is not QualifyClause:
        raise ValueError("Authored no-JOIN QUALIFY requires a predicate result.")
    hidden_blocked = any(
        type(attempt.analysis) not in _CONCRETE_COMPUTATIONS
        for attempt in result.hidden_attempts
    )
    reference_blocked = any(
        resolution.target is None for resolution in result.references
    )
    has_window = bool(result.selected_windows or result.hidden_attempts)
    expected_early = (
        _ProjectQualifyPredicateNonConcreteReason.WINDOW_COMPUTATION_REQUIRED
        if not has_window
        else (
            _ProjectQualifyPredicateNonConcreteReason.HIDDEN_WINDOW_NON_CONCRETE
            if hidden_blocked
            else (
                _ProjectQualifyPredicateNonConcreteReason.REFERENCE_NON_CONCRETE
                if reference_blocked
                else None
            )
        )
    )
    if expected_early is not None:
        if (
            predicate.reason is not expected_early
            or predicate.kernel_value_type is not None
            or predicate.value_types
            or predicate.retention_effects
        ):
            raise ValueError("No-JOIN QUALIFY blocker precedence must remain exact.")
        return
    for resolution in result.references:
        target = resolution.target
        if target is None or predicate.value_types.get(resolution.expression) is not (
            _no_join_qualify_candidate_value_type(target)
        ):
            raise ValueError("No-JOIN QUALIFY references require exact type seeds.")
    for attempt in result.hidden_attempts:
        value_type = attempt.value_type
        if value_type is None or predicate.value_types.get(attempt.expression) is not (
            value_type
        ):
            raise ValueError("No-JOIN hidden windows require exact type seeds.")
    value_type = predicate.kernel_value_type
    if (
        type(value_type) is not ValueType
        or predicate.value_types.get(clause.expression) is not value_type
    ):
        raise ValueError("No-JOIN QUALIFY requires its exact kernel root type.")
    if predicate.reason is None:
        valid = (
            value_type.kind is ValueTypeKind.KNOWN
            and value_type.resolved_type.name == "Bool"
            and predicate.retention_effects is _SQL_ROW_RETENTION_EFFECTS
            and not any(
                item.severity is Severity.ERROR for item in predicate.diagnostics
            )
        )
    elif predicate.reason is (
        _ProjectQualifyPredicateNonConcreteReason.SCALAR_KERNEL_NON_CONCRETE
    ):
        valid = not predicate.retention_effects and (
            value_type.kind is ValueTypeKind.UNKNOWN
            or any(item.severity is Severity.ERROR for item in predicate.diagnostics)
        )
    else:
        valid = (
            predicate.reason
            is _ProjectQualifyPredicateNonConcreteReason.KNOWN_NON_BOOL_PREDICATE
            and value_type.kind is ValueTypeKind.KNOWN
            and value_type.resolved_type.name != "Bool"
            and not predicate.retention_effects
            and any(item.code == "PIE-S2202" for item in predicate.diagnostics)
        )
    if not valid:
        raise ValueError("No-JOIN QUALIFY predicate result lost exact semantics.")


def _hidden_no_join_window(
    *,
    owner: ProjectDeclarationOccurrence,
    mode: ProjectJoinedAggregationMode,
    scope: WindowInputScope,
    expression: WindowExpr,
    input_context: ProjectNoJoinWindowInput,
    nested_leaves: frozenset[SourceLocation | None] = frozenset(),
) -> ProjectNoJoinHiddenWindowComputation:
    """One hidden QUALIFY window; one that reads a nested field (located in
    ``nested_leaves``) is refused, and that read's PIE-S2805 is its error:
    what the kernel makes of the unknown value is not reported beside it,
    and what it refuses before reading it stays, as for a SELECT window
    (`_window_output_facts`)."""

    if expression.use_kind is not WindowUseKind.INLINE:
        return ProjectNoJoinHiddenWindowComputation(
            scope=scope,
            expression=expression,
            analysis=None,
            _construction=(input_context, None),
        )
    value_types: dict[Expression, ValueType] = {}
    diagnostics: list[Diagnostic] = []
    input_uses: tuple[ProjectNoJoinHiddenWindowInputUse, ...] | None = None
    targets = {
        id(binding): target
        for binding, target in zip(scope.bindings, input_context.targets, strict=True)
    }
    from_clause = _derived_definition(owner).from_clause
    qualifier = from_clause.binding_name or from_clause.source_name

    def prepare_inputs(effective: WindowExpr) -> None:
        nonlocal input_uses
        uses: list[ProjectNoJoinHiddenWindowInputUse] = []
        ordinals: dict[WindowDependencyRole, int] = {}
        for role, source in window_dependency_sources(effective):
            if role is not WindowDependencyRole.RELATION_INPUT and type(source) not in {
                NameExpr,
                DottedNameExpr,
            }:
                continue
            binding = (
                None
                if role is WindowDependencyRole.RELATION_INPUT
                else scope.resolve(source, field_qualifier=qualifier)
            )
            ordinal = ordinals.get(role, 0)
            ordinals[role] = ordinal + 1
            uses.append(
                ProjectNoJoinHiddenWindowInputUse(
                    context=input_context,
                    hidden=effective,
                    expression=source,
                    role=role,
                    global_ordinal=len(uses),
                    role_ordinal=ordinal,
                    binding=binding,
                    target=None if binding is None else targets[id(binding)],
                )
            )
        input_uses = tuple(uses)

    analysis = analyze_window_computation(
        expression=expression,
        input_schema=scope.row_schema,
        field_qualifier=qualifier,
        value_types=value_types,
        diagnostics=diagnostics,
        prepare_inputs=prepare_inputs,
        bare_value_types=scope.bare_value_types,
        allow_qualified_fields=scope.allows_qualified_fields,
        computed_let_names=computed_let_names(
            input_context.let_scope.binding_expressions
        ),
        # Its arguments read a ROW scope's `let:` names, as a selected one's do.
        let_value_types=(
            input_context.let_scope.binding_value_types
            if scope.kind is WindowInputScopeKind.ROW
            else None
        ),
        let_expressions=(
            input_context.let_scope.binding_expressions
            if scope.kind is WindowInputScopeKind.ROW
            else None
        ),
        aggregate_windows_admitted=True,
        key_lets=(
            input_context.let_scope.binding_expressions
            if scope.kind is WindowInputScopeKind.ROW
            else None
        ),
        # As in a single file (PIE-S2103 at the call).
        admission_failure=(
            _NO_GROUP_HIDDEN_WINDOW
            if mode is ProjectJoinedAggregationMode.GLOBAL
            else None
        ),
    )
    if any(
        _source_location(leaf) in nested_leaves
        for value in (
            expression.call,
            *expression.spec.partition_by,
            *(item.expression for item in expression.spec.order_by),
        )
        for leaf in scalar_field_reference_leaves(value)
    ):
        diagnostics[:] = (
            without_nested_window_refusal(
                diagnostics, analysis.expression, analysis.reason, nested_leaves
            )
            if type(analysis) is WindowComputationUnsupported
            else ()
        )
        if not diagnostics:
            analysis = WindowComputationUnsupported(
                expression=expression,
                identity=expression.identity,
                reason="window input reads a nested relation field",
            )
    elif isinstance(analysis, (WindowComputationAnalysis, AggregateWindowComputation)):
        # A frame offset is checked as in a single file (PIE-S2104).
        refused = _window_literal_range_diagnostics(
            expression,
            analysis,
            scope.row_schema,
            input_context.let_scope.binding_expressions,
            set(),
            counts=False,
        )
        if refused:
            diagnostics.extend(refused)
            analysis = WindowComputationUnsupported(
                expression=expression,
                identity=expression.identity,
                reason="window frame offset is not a nonnegative Int literal",
            )
    return ProjectNoJoinHiddenWindowComputation(
        scope=scope,
        expression=expression,
        analysis=analysis,
        value_types=value_types,
        diagnostics=tuple(diagnostics),
        _construction=(input_context, input_uses),
    )


def _no_join_qualify(
    *,
    owner: ProjectDeclarationOccurrence,
    mode: ProjectJoinedAggregationMode,
    scope: WindowInputScope,
    selected_windows: tuple[ProjectModuleWindowOutputFact, ...],
    input_context: ProjectNoJoinWindowInput,
    nested: tuple[Diagnostic, ...] = (),
) -> ProjectNoJoinQualify:
    """The QUALIFY of a replayed body; each read of a nested field reports
    its PIE-S2805 (``nested``) in place of a reference refusal."""

    definition = _derived_definition(owner)
    clause = definition.qualify_clause
    if clause is None:
        return ProjectNoJoinQualify(
            owner=owner,
            kind=ProjectNoJoinQualifyKind.ABSENT,
            mode=mode,
            scope=scope,
            selected_windows=selected_windows,
            _construction=input_context,
        )
    references: list[ProjectNoJoinQualifyReferenceResolution] = []
    hidden: list[ProjectNoJoinHiddenWindowComputation] = []
    diagnostics: list[Diagnostic] = []
    nested_leaves = frozenset(item.location for item in nested)
    for operand in _qualify_operands(clause.expression):
        if type(operand) is WindowExpr:
            attempt = _hidden_no_join_window(
                owner=owner,
                mode=mode,
                scope=scope,
                expression=operand,
                input_context=input_context,
                nested_leaves=nested_leaves,
            )
            hidden.append(attempt)
            diagnostics.extend(attempt.diagnostics)
            continue
        expression = cast(NameExpr | DottedNameExpr, operand)
        resolution = ProjectNoJoinQualifyReferenceResolution(
            owner=owner,
            scope=scope,
            selected_windows=selected_windows,
            expression=expression,
            candidates=_no_join_qualify_candidates(
                owner,
                scope,
                selected_windows,
                expression,
            ),
        )
        references.append(resolution)
        if resolution.target is None:
            diagnostics.append(
                _qualify_reference_diagnostic(expression, resolution.status)
            )
    hidden_failures = tuple(
        attempt
        for attempt in hidden
        if type(attempt.analysis) not in _CONCRETE_COMPUTATIONS
    )
    reference_failures = tuple(
        resolution for resolution in references if resolution.target is None
    )
    value_types: dict[Expression, ValueType] = {}
    if not hidden_failures and not reference_failures:
        for resolution in references:
            target = resolution.target
            if target is None:
                raise AssertionError("Concrete replay QUALIFY reference lost target.")
            value_types[resolution.expression] = _no_join_qualify_candidate_value_type(
                target
            )
        for attempt in hidden:
            value_type = attempt.value_type
            if value_type is None:
                raise AssertionError("Concrete replay hidden window lost value type.")
            value_types[attempt.expression] = value_type
    predicate = _analyze_qualify_predicate(
        clause=clause,
        has_window=bool(selected_windows or hidden),
        hidden_blocked=bool(hidden_failures),
        reference_blocked=bool(reference_failures),
        value_types=value_types,
        diagnostics=with_nested_references(tuple(diagnostics), nested),
    )
    return ProjectNoJoinQualify(
        owner=owner,
        kind=ProjectNoJoinQualifyKind.AUTHORED_QUALIFY,
        mode=mode,
        scope=scope,
        selected_windows=selected_windows,
        clause=clause,
        references=tuple(references),
        hidden_attempts=tuple(hidden),
        predicate=predicate,
        _construction=input_context,
    )


def _no_join_final_fields(
    *,
    completion: ProjectCompletion,
    owner: ProjectDeclarationOccurrence,
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    mode: ProjectJoinedAggregationMode,
    aggregate_readiness: ProjectAggregateGroupedClauseReadiness | None,
    base_schema: ProjectRowSchema,
    window_outputs: tuple[ProjectModuleWindowOutputFact, ...],
    names: tuple[str, ...],
    pretyped_expressions: Mapping[Expression, ProjectNoJoinScalarExpression]
    | None = None,
) -> tuple[
    tuple[ProjectCompletedOutputField, ...] | None,
    object | None,
    tuple[Diagnostic, ...],
]:
    definition = _derived_definition(owner)
    select_facts = _select_facts(completion, owner)
    windows_by_ordinal = {item.selected_output_ordinal: item for item in window_outputs}
    type_symbols = _project_type_symbols(tuple(input_schema.fields.values()))
    let_values = checked_let_values(let_scope, let_scope.binding_expressions)
    completed: list[ProjectCompletedOutputField] = []
    for ordinal, (item, name, select_fact) in enumerate(
        zip(definition.select_items, names, select_facts, strict=True)
    ):
        if type(item.expression) is WindowExpr:
            source = windows_by_ordinal.get(ordinal)
            if source is None:
                return None, window_outputs, ()
            row_field = _field_from_value_type(
                name=name,
                value_type=_window_output_value_type(source),
                role=ProjectRowResultRole.WINDOW_RESULT,
                type_symbols=type_symbols,
                provenance_kind=ProjectRowFieldProvenanceKind.DERIVED_EXPRESSION,
                location=_source_location(item.expression),
            )
        elif type(item.expression) is CollectRelationExpr:
            source = _collect_read(completion, owner, item.expression)
            row_field = base_schema.fields.get(name)
            if (
                mode is not ProjectJoinedAggregationMode.ABSENT
                or source.resolved_type is None
                or row_field is None
                or row_field.resolved_type != source.resolved_type
            ):
                return None, source, ()
            ordering = collect_read_ordering(source)
            if type(ordering) is not ProjectRelationOrdering:
                return None, source if ordering is None else ordering, ()
        elif mode is ProjectJoinedAggregationMode.ABSENT and (
            carried := _no_join_carry(
                completion,
                owner,
                select_fact,
                input_schema,
                let_scope,
                base_schema.fields.get(name),
            )
        ):
            if type(carried) is not ProjectModuleNestedCarryFact:
                return None, carried, ()
            source = carried
            row_field = base_schema.fields.get(name)
        elif mode is ProjectJoinedAggregationMode.ABSENT:
            analysis = (pretyped_expressions or {}).get(item.expression)
            if analysis is None:
                analysis = _analyze_no_join_scalar(
                    completion=completion,
                    owner=owner,
                    input_schema=input_schema,
                    let_scope=let_scope,
                    let_values=let_values,
                    expression=item.expression,
                    read_types=_semantic_facts(completion, owner).scalar_read_types,
                    captures=_semantic_facts(completion, owner).captured_value_types,
                )
            if analysis.status is not ProjectNoJoinScalarStatus.CONCRETE:
                return None, analysis, analysis.diagnostics
            source = analysis
            row_field = base_schema.fields.get(name)
        else:
            if aggregate_readiness is None:
                raise AssertionError("Grouped projection lost its exact readiness.")
            row_field = base_schema.fields.get(name)
            if row_field is None:
                return None, aggregate_readiness, ()
            source = ProjectNoJoinGroupedOutput(
                readiness=aggregate_readiness,
                select_fact=select_fact,
                field=row_field,
            )
        # Only a Collect read, a carried nested field or a nested GROUP BY key
        # (D73.05) outputs a non-scalar value.
        if row_field is None or (
            row_field.resolved_type.kind not in SCALAR_RESOLVED_TYPE_KINDS
            and type(source)
            not in {ProjectModuleCollectReadFact, ProjectModuleNestedCarryFact}
            and not (
                type(source) is ProjectNoJoinGroupedOutput
                and row_field.result_role is ProjectRowResultRole.GROUP_KEY
                and is_nested_relation_field(row_field)
            )
        ):
            return None, source, ()
        completed.append(
            _completed_field(
                owner=owner,
                select_fact=select_fact,
                name=name,
                row_field=row_field,
                source=source,
            )
        )
    return tuple(completed), None, ()


def _no_join_fallback_is_absent(
    analysis: ProjectNoJoinScalarExpression,
) -> bool:
    expression = analysis.expression
    return (
        type(expression) is NameExpr
        and expression.name not in analysis.input_schema.fields
        and expression.name not in analysis.let_scope.value_types
    )


def _no_join_order_key_diagnostics(
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    key: Expression,
) -> tuple[Diagnostic, ...]:
    """What a single file reports of one ungrouped ORDER BY key before it
    types it: each field or function the key reads that the relation does not
    have (PIE-S2102, PIE-S2103), also through a field of a shape, else a key
    written as a bare constant (PIE-S2380). A key that is one name alone may
    name a SELECT output; a name inside a longer key reads the input row or a
    `let:` name, as in a single file. A read of a relation or `any(...)` is
    left to the key's typing."""

    if contains_semantic_aggregate(key):
        return ()
    pending = [key]
    while pending:
        node = pending.pop()
        if type(node) in {
            AnyExpr,
            CapturedFieldExpr,
            CollectRelationExpr,
            RelationExistsExpr,
            RelationMembershipExpr,
            RelationScalarExpr,
        }:
            return ()
        pending.extend(child_expressions(node))
    if type(key) is NameExpr and (
        key.name in input_schema.fields
        or key.name in {item.name for item in let_scope.bindings}
        or key.name
        in {_projection_output_name(item) for item in definition.select_items}
    ):
        return ()
    found: list[Diagnostic] = []
    infer_row_expression(
        key,
        project_row_schema_to_semantic_row_schema(input_schema, shapes=True),
        {},
        found,
        report_unknown_name=True,
        field_qualifier=definition.from_clause.binding_name
        or definition.from_clause.source_name,
        bare_value_types=let_scope.binding_value_types,
        bare_value_expressions=checked_let_values(
            let_scope, let_scope.binding_expressions
        ),
    )
    let_names = {item.name for item in let_scope.bindings}
    unknown = tuple(
        diagnostic
        for diagnostic in found
        if diagnostic.severity is Severity.ERROR
        and (
            diagnostic.code == "PIE-S2103"
            # Over an input row of unknown type every name may be one of its
            # fields; a `let:` name with an error of its own reports it there.
            or (
                diagnostic.code == "PIE-S2102"
                and not input_schema.is_unknown
                and diagnostic.message.removeprefix("Unknown field: ") not in let_names
            )
        )
    )
    if unknown:
        return unknown
    # Project SQL orders by a constant that a `let` name binds as a value
    # column; a constant written as the key itself has no such port.
    if not _is_bare_constant(
        key, project_row_schema_to_semantic_row_schema(input_schema), {}
    ):
        return ()
    return (
        _order_key_diagnostic(
            key,
            "Constant ORDER BY key: a target reads a bare constant key as a "
            "column position or rejects it",
        ),
    )


def _no_join_relation_ordering(
    *,
    owner: ProjectDeclarationOccurrence,
    input_schema: ProjectRowSchema,
    let_scope: ProjectRelationLetScopeFacts,
    mode: ProjectJoinedAggregationMode,
    clause_dependencies: tuple[ProjectModuleClauseDependencyFact, ...],
    window_outputs: tuple[ProjectModuleWindowOutputFact, ...],
    nested: tuple[Diagnostic, ...] = (),
) -> ProjectRelationOrderingResult:
    """The ORDER BY of a body without JOIN inputs; each read of a nested field
    of a replayed body reports its PIE-S2805 (``nested``) in place of a key
    refusal."""

    definition = _derived_definition(owner)
    clause = definition.order_by_clause
    if clause is None:
        return None
    if mode is ProjectJoinedAggregationMode.GLOBAL:
        return ProjectNonConcreteRelationOrdering(
            owner=owner,
            clause=clause,
            reason=ProjectRelationOrderingNonConcreteReason.GLOBAL_ORDER_UNSUPPORTED,
            blocker=clause,
        )
    ordered: list[ProjectRelationOrderItem] = []
    let_values = checked_let_values(let_scope, let_scope.binding_expressions)
    if mode is not ProjectJoinedAggregationMode.GROUPED:
        # Each key's unknown names and its shape operand errors, key by key,
        # as a single file reports them.
        unresolved: list[Diagnostic] = []
        found: list[Diagnostic] = []
        for item in clause.items:
            key_unresolved = _no_join_order_key_diagnostics(
                definition, input_schema, let_scope, item.expression
            )
            unresolved.extend(key_unresolved)
            found.extend(key_unresolved)
            if not contains_semantic_aggregate(item.expression):
                found.extend(
                    _no_join_shape_diagnostics(
                        definition, input_schema, let_scope, item.expression
                    )
                )
        if found:
            return ProjectNonConcreteRelationOrdering(
                owner=owner,
                clause=clause,
                reason=ProjectRelationOrderingNonConcreteReason.KEY_UNRESOLVED
                if unresolved
                else ProjectRelationOrderingNonConcreteReason.SHAPE_OPERAND,
                blocker=clause,
                diagnostics=tuple(dict.fromkeys(found)),
            )
    for ordinal, item in enumerate(clause.items):
        expression = item.expression
        source: ProjectRelationOrderSource
        value_type: ValueType
        if mode is ProjectJoinedAggregationMode.GROUPED:
            facts = tuple(
                fact
                for fact in clause_dependencies
                if fact.role is ProjectModuleFactOccurrenceRole.GROUPED_ORDER
                and fact.source_ordinal == ordinal
                and fact.source_occurrence is item
            )
            if (
                type(expression) is not NameExpr
                or len(facts) != 1
                or facts[0].status is not ProjectModuleCandidateBucketStatus.CONCRETE
                or len(facts[0].target_occurrences) != 1
                or len(facts[0].target_fields) != 1
            ):
                diagnostic = _grouped_order_by_unsupported_diagnostic(expression)
                return ProjectNonConcreteRelationOrdering(
                    owner=owner,
                    clause=clause,
                    reason=(
                        ProjectRelationOrderingNonConcreteReason.GROUPED_ORDER_UNSUPPORTED
                    ),
                    blocker=facts,
                    diagnostics=with_nested_references((diagnostic,), nested),
                )
            fact = facts[0]
            target = fact.target_occurrences[0]
            selected_window = tuple(
                output for output in window_outputs if output.item is target
            )
            if selected_window:
                if len(selected_window) != 1:
                    raise ValueError("Grouped ORDER window target must be unique.")
                source = selected_window[0]
                value_type = _window_output_value_type(source)
            else:
                source = fact
                target_field = fact.target_fields[0]
                value_type = project_row_field_to_semantic_value_type(
                    target_field,
                    target_field.nullability,
                )
        else:
            ambiguity = _no_join_order_output_ambiguity(
                definition, input_schema, let_scope, expression
            )
            if ambiguity is not None:
                return ProjectNonConcreteRelationOrdering(
                    owner=owner,
                    clause=clause,
                    reason=(
                        ProjectRelationOrderingNonConcreteReason.OUTPUT_NAME_AMBIGUOUS
                    ),
                    blocker=item,
                    diagnostics=(ambiguity,),
                )
            if contains_semantic_aggregate(expression):
                diagnostic = invalid_context_diagnostic(
                    expression,
                    context="order by",
                )
                return ProjectNonConcreteRelationOrdering(
                    owner=owner,
                    clause=clause,
                    reason=(
                        ProjectRelationOrderingNonConcreteReason.EXPRESSION_NON_CONCRETE
                    ),
                    blocker=item,
                    diagnostics=(diagnostic,),
                )
            if reads_collected_list(expression, input_schema):
                # A list operation is typed on its own, but reads its row's
                # list only in a SELECT item: here that read is its PIE-S2805.
                return ProjectNonConcreteRelationOrdering(
                    owner=owner,
                    clause=clause,
                    reason=(
                        ProjectRelationOrderingNonConcreteReason.EXPRESSION_NON_CONCRETE
                    ),
                    blocker=item,
                    diagnostics=nested,
                )
            analysis = _analyze_no_join_scalar(
                owner=owner,
                input_schema=input_schema,
                let_scope=let_scope,
                let_values=let_values,
                expression=expression,
            )
            if analysis.status is ProjectNoJoinScalarStatus.CONCRETE:
                if analysis.value_type is None:
                    raise AssertionError("Concrete no-JOIN ORDER lost its type.")
                source = analysis
                value_type = analysis.value_type
            else:
                selected = (
                    tuple(
                        output
                        for output in window_outputs
                        if output.output_name == expression.name
                    )
                    if type(expression) is NameExpr
                    and _no_join_fallback_is_absent(analysis)
                    else ()
                )
                if len(selected) != 1:
                    # As with JOIN inputs, a completed relation's SQL has no
                    # ordering by a SELECT output other than a window result.
                    if (
                        type(expression) is NameExpr
                        and _no_join_fallback_is_absent(analysis)
                        and any(
                            _projection_output_name(selected_item) == expression.name
                            for selected_item in definition.select_items
                        )
                    ):
                        analysis = replace(
                            analysis,
                            diagnostics=(
                                _order_output_name_diagnostic(expression, joined=False),
                            ),
                        )
                    if nested:
                        analysis = replace(
                            analysis,
                            diagnostics=with_nested_references(
                                analysis.diagnostics, nested
                            ),
                        )
                    return ProjectNonConcreteRelationOrdering(
                        owner=owner,
                        clause=clause,
                        reason=(
                            ProjectRelationOrderingNonConcreteReason.EXPRESSION_NON_CONCRETE
                        ),
                        blocker=analysis,
                        diagnostics=analysis.diagnostics,
                    )
                source = selected[0]
                value_type = _window_output_value_type(source)
        ordered.append(
            ProjectRelationOrderItem(
                owner=owner,
                clause=clause,
                source_ordinal=ordinal,
                item=item,
                expression=expression,
                direction=_order_direction(item),
                value_type=value_type,
                source=source,
            )
        )
    return ProjectRelationOrdering(
        owner=owner,
        clause=clause,
        items=tuple(ordered),
        prepared_inputs=tuple(_prepare_relation_order_inputs(item) for item in ordered),
    )


def _no_join_row_domain(
    *,
    upstream_entry: ProjectConcreteEffectiveOutputEntry,
    mode: ProjectJoinedAggregationMode,
    readiness: ProjectAggregateGroupedClauseReadiness | None,
) -> ProjectCompletedRowDomain:
    if mode is ProjectJoinedAggregationMode.ABSENT:
        return ProjectCompletedRowDomain(
            kind=ProjectCompletedRowDomainKind.PRESERVED,
            preserved=_entry_row_domain(upstream_entry),
        )
    if mode is ProjectJoinedAggregationMode.GLOBAL:
        return ProjectCompletedRowDomain(kind=ProjectCompletedRowDomainKind.GLOBAL)
    if readiness is None:
        raise AssertionError("Grouped row domain lost its exact readiness.")
    basis = tuple(
        fact
        for fact in readiness.dependency_facts
        if fact.kind is ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT
    )
    if not basis:
        raise ValueError("Grouped row domain requires exact group-key occurrences.")
    return ProjectCompletedRowDomain(
        kind=ProjectCompletedRowDomainKind.GROUPED,
        grouped_basis=basis,
    )


def _terminal(
    *,
    base_entry: ProjectEffectiveOutputEntry,
    reason: ProjectEffectiveOutputCompletionTerminalReason,
    blocker: object,
    diagnostics: tuple[Diagnostic, ...] = (),
    joined_qualify: ProjectJoinedQualifyResult | None = None,
    replay_root: ProjectNoJoinReplayRoot | None = None,
    upstream_entry: ProjectEffectiveOutputCompletionEntry | None = None,
    current_region: ProjectCurrentJoinRegion | None = None,
    current_inputs: ProjectCurrentJoinInputScope | None = None,
) -> ProjectEffectiveOutputCompletionTerminal:
    if current_region is None and joined_qualify is not None:
        current_region = _current_region_for_result(joined_qualify)
    return ProjectEffectiveOutputCompletionTerminal(
        owner=base_entry.owner,
        base_entry=base_entry,
        reason=reason,
        blocker=blocker,
        dependencies=base_entry.dependencies,
        joined_qualify=joined_qualify,
        replay_root=replay_root,
        upstream_entry=upstream_entry,
        diagnostics=diagnostics,
        current_region=current_region,
        current_inputs=current_inputs,
    )


def _no_join_terminal(
    *,
    semantic_facts: ProjectModuleRelationSemanticFacts,
    base_entry: ProjectEffectiveOutputEntry,
    upstream_entry: ProjectConcreteEffectiveOutputEntry,
    reason: ProjectEffectiveOutputCompletionTerminalReason,
    blocker: object,
    diagnostics: tuple[Diagnostic, ...] = (),
) -> ProjectEffectiveOutputCompletionTerminal:
    replay_root = ProjectNoJoinReplayRoot(
        owner=base_entry.owner,
        base_entry=base_entry,
        upstream_entry=upstream_entry,
        semantic_facts=semantic_facts,
        blocker=blocker,
    )
    return _terminal(
        base_entry=base_entry,
        reason=reason,
        blocker=blocker,
        diagnostics=diagnostics,
        replay_root=replay_root,
        upstream_entry=upstream_entry,
    )


def _entry_type_sources(
    entry: ProjectConcreteEffectiveOutputEntry, position: int
) -> tuple[ProjectRowEquivalenceField, ...]:
    if isinstance(entry, ProjectExistingEffectiveOutput):
        return ()
    return entry.fields[position].type_sources


def _selected_type_sources(
    root: ProjectFinalOutputRoot, selected: ProjectCompletedOutputField
) -> tuple[ProjectRowEquivalenceField, ...]:
    expression = selected.item.expression
    if not isinstance(expression, (NameExpr, DottedNameExpr)):
        return ()
    source = selected.source
    if isinstance(root, ProjectConcreteNoJoinReplay) and isinstance(
        source, ProjectNoJoinScalarExpression
    ):
        name = (
            expression.name
            if isinstance(expression, NameExpr)
            else expression.parts[-1]
        )
        if isinstance(expression, NameExpr) and name in root.let_scope.value_types:
            return ()
        member = root.input_schema.fields.get(name)
        positions = tuple(
            i
            for i, field in enumerate(root.input_schema.fields.values())
            if field is member
        )
        return (
            _entry_type_sources(root.upstream_entry, positions[0])
            if len(positions) == 1
            else ()
        )
    if (
        isinstance(root, ProjectConcreteJoinedQualify)
        and isinstance(source, ProjectConcreteJoinedNamespaceExpression)
        and len(source.resolutions) == 1
    ):
        resolution = source.resolutions[0]
        if (
            isinstance(resolution, ProjectScalarReferenceResolution)
            and resolution.target is not None
        ):
            semantic = root.window_stage.input_aggregation.input_filter.joined_semantics.fields[
                resolution.target.position
            ]
            current = semantic.current_input
            if current is not None:
                return _entry_type_sources(
                    current.authority.entry, current.field_position
                )
    return ()


def _projection_domain(
    entry: ProjectCompletedEffectiveOutput,
) -> ProjectCompletedRowDomain:
    distinct = entry.row_domain.distinct
    return entry.row_domain if distinct is None else distinct.input_domain


def _validate_distinct_projection(
    root: ProjectFinalOutputRoot, fields: tuple[ProjectCompletedOutputField, ...]
) -> None:
    """Bind type and Decimal provenance to the exact selected source value."""
    for selected in fields:
        source, row_field = selected.source, selected.field
        if type(source) is ProjectModuleCollectReadFact:
            # A Collect output is typed by its read alone (D-S04-4).
            if (
                row_field.resolved_type != source.resolved_type
                or row_field.nullability is not ProjectRowFieldNullability.NON_NULL
            ):
                raise ValueError("A Collect output keeps its read's nested type.")
            continue
        if type(source) is ProjectModuleNestedCarryFact:
            if (
                row_field.resolved_type is not source.evidence.resolved_type
                or row_field.nullability is not source.nullability
            ):
                raise ValueError("A carried output keeps its field's nested type.")
            continue
        if isinstance(root, ProjectConcreteNoJoinReplay) and isinstance(
            source, (ProjectNoJoinScalarExpression, ProjectNoJoinGroupedOutput)
        ):
            schema = root.base_state.schema
            if (
                schema is None
                or schema.fields.get(selected.output_name) is not row_field
            ):
                raise ValueError(
                    "DISTINCT field requires its exact pre-projection type/source."
                )
            continue
        if isinstance(source, ProjectConcreteJoinedNamespaceExpression):
            direct = _direct_joined_field(name=selected.output_name, analysis=source)
            if direct is not None:
                if (
                    row_field.resolved_type is not direct.resolved_type
                    or row_field.field_def is not direct.field_def
                    or row_field.nullability is not direct.nullability
                ):
                    raise ValueError(
                        "DISTINCT field cannot borrow another source type."
                    )
                continue
            value_type = source.value_type
        elif isinstance(
            source,
            (ProjectJoinedStageOutputOccurrence, ProjectSelectedWindowResultBinding),
        ):
            value_type = source.value_type
        elif isinstance(source, ProjectModuleWindowOutputFact):
            value_type = _window_output_value_type(source)
        else:
            raise ValueError("DISTINCT field requires an exact completed source.")
        # A selected window reads its input with shapes typed (`_window_output_facts`).
        actual = project_row_field_to_semantic_value_type(
            row_field,
            row_field.nullability,
            shapes=isinstance(source, ProjectModuleWindowOutputFact),
        )
        if (
            row_field.field_def is not None
            or actual.resolved_type != value_type.resolved_type
            or actual.nullability is not value_type.nullability
        ):
            raise ValueError(
                "DISTINCT computed field cannot substitute its type evidence."
            )


def _validate_distinct_order_proofs(distinct: ProjectDistinct) -> None:
    expected, failure = _distinct_ordering(
        distinct.root, distinct.fields, distinct.ordering
    )
    if failure is not None or len(distinct.order_proofs) != len(expected):
        raise ValueError("DISTINCT ORDER requires complete determination evidence.")
    for actual, required in zip(distinct.order_proofs, expected, strict=True):
        if (
            not isinstance(actual, tuple)
            or not isinstance(required, tuple)
            or len(actual) != len(required)
            or actual[0] is not required[0]
        ):
            raise ValueError("DISTINCT ORDER proof lost its exact item.")
        if len(actual) == 3:
            if not _same_objects(actual[1], required[1]) or not _same_objects(
                actual[2], required[2]
            ):
                raise ValueError("DISTINCT ORDER proof lost its visible source roots.")
        else:
            proof, current = actual[1], required[1]
            if (
                type(proof) is not ProjectIROutputDeterminationResult
                or type(current) is not ProjectIROutputDeterminationResult
                or proof.seed.index is not current.seed.index
                or not _same_objects(proof.seed.classes, current.seed.classes)
                or not _same_objects(proof.requested.classes, current.requested.classes)
                or proof.status is not ProjectIROutputDeterminationStatus.PROVEN
                or not _same_objects(
                    proof.closure.classes.classes, current.closure.classes.classes
                )
                or not _same_objects(
                    tuple(step.fact for step in proof.closure.witness),
                    tuple(step.fact for step in current.closure.witness),
                )
            ):
                raise ValueError(
                    "DISTINCT ORDER FD proof must retain its exact property roots."
                )


def _domain_is_global(domain: ProjectPreservedRowDomainAuthority) -> bool:
    if isinstance(domain, ProjectIRProvidedIntrinsicGrain):
        return domain.state is ProjectGrainBasisState.GLOBAL
    if domain.kind is ProjectCompletedRowDomainKind.GLOBAL:
        return True
    if domain.kind is ProjectCompletedRowDomainKind.SET:
        origin = domain.set_origin
        if origin is None or origin.factor is not None:
            return False
        definition = origin.witness.owner.definition
        assert isinstance(definition, SetRelationDef)
        domains = (
            origin.input_domains
            if definition.body.kind is SetOperationKind.INTERSECT
            else origin.input_domains[:1]
        )
        return any(
            _domain_is_global(cast(ProjectPreservedRowDomainAuthority, item))
            for item in domains
        )
    return domain.preserved is not None and _domain_is_global(domain.preserved)


def _distinct_global_input(
    root: ProjectFinalOutputRoot, domain: ProjectCompletedRowDomain
) -> bool:
    if _domain_is_global(domain):
        return True
    if (
        isinstance(root, ProjectConcreteNoJoinReplay)
        and root.mode is ProjectJoinedAggregationMode.ABSENT
    ):
        upstream = root.upstream_entry
        if isinstance(upstream, ProjectCompletedEffectiveOutput):
            return upstream.limit is not None and upstream.limit.value <= 1
        if isinstance(upstream, ProjectExistingEffectiveOutput) and isinstance(
            upstream.owner.definition, (TableDef, QueryDef)
        ):
            bound = _relation_limit(upstream.owner)
            operators = tuple(
                operator
                for operator in upstream.fragment.logical_stage.operators
                if operator.kind is ProjectIRLogicalOperatorKind.LIMIT
                and operator.node is upstream.fragment.root
            )
            return (
                isinstance(bound, ProjectRelationLimit)
                and bound.value <= 1
                and len(operators) == 1
            )
    return False


def _distinct_source_targets(source) -> tuple[object, ...] | None:
    """Read retained scalar/group/window references; never infer inverse expressions."""
    if isinstance(source, ProjectConcreteJoinedNamespaceExpression):
        return tuple(resolution.target for resolution in source.resolutions)
    if isinstance(source, ProjectNoJoinScalarExpression):
        targets: list[object] = []
        for leaf in scalar_field_reference_leaves(source.expression):
            name = leaf.name if isinstance(leaf, NameExpr) else leaf.parts[-1]
            target = (
                source.let_scope.binding_expressions.get(name)
                if isinstance(leaf, NameExpr) and name in source.let_scope.value_types
                else source.input_schema.fields.get(name)
            )
            if target is None:
                return None
            targets.append(target)
        return tuple(targets)
    if isinstance(source, ProjectJoinedWindowInputBinding):
        return (source.stage_output,) if source.stage_output is not None else None
    if isinstance(source, ProjectModuleClauseDependencyFact):
        return source.target_occurrences
    if isinstance(source, ProjectNoJoinGroupedOutput):
        return (source.select_fact.item,)
    return (source,)


def _distinct_ordering(
    root: ProjectFinalOutputRoot,
    fields: tuple[ProjectCompletedOutputField, ...],
    ordering: ProjectRelationOrdering | None,
) -> tuple[tuple[object, ...], ProjectNonConcreteRelationOrdering | None]:
    if ordering is None:
        return (), None
    visible: list[object] = []
    for selected in fields:
        source = selected.source
        # A projected expression proves its result only, not its free inputs.
        if isinstance(
            source,
            (ProjectNoJoinScalarExpression, ProjectConcreteJoinedNamespaceExpression),
        ) and not isinstance(source.expression, (NameExpr, DottedNameExpr)):
            continue
        targets = _distinct_source_targets(source)
        if targets is not None:
            visible.extend(targets)
    if isinstance(root, ProjectConcreteJoinedQualify):
        properties = root.window_stage.input_aggregation.input_filter.joined_semantics.property_bridge.relational
    elif isinstance(root.upstream_entry, ProjectExistingEffectiveOutput):
        properties = root.upstream_entry.properties
    else:
        properties = None

    def value_class(target):
        if properties is None:
            return None
        matches = tuple(
            group
            for group in properties.value_classes
            if any(
                (
                    isinstance(target, ProjectScalarEnvironmentField)
                    and target.position == member.field_position
                )
                or target is member.evidence
                for member in group.members
            )
        )
        return matches[0] if len(matches) == 1 else None

    proofs: list[object] = []
    for item in ordering.items:
        targets = _distinct_source_targets(item.source)
        if targets is not None and all(
            any(target is value for value in visible) for target in targets
        ):
            proofs.append((item, tuple(visible), targets))
            continue
        if properties is not None and targets is not None:
            seed_classes = tuple(value_class(value) for value in visible)
            requested_classes = tuple(value_class(value) for value in targets)
            if all(value is not None for value in requested_classes):
                index = properties.fd_index
                proof = strictly_determines_output(
                    index,
                    ProjectIROutputValueClassSet(
                        index=index,
                        classes=tuple(
                            value
                            for value in index.universe
                            if any(value is seed for seed in seed_classes)
                        ),
                    ),
                    ProjectIROutputValueClassSet(
                        index=index,
                        classes=tuple(
                            value
                            for value in index.universe
                            if any(value is target for target in requested_classes)
                        ),
                    ),
                )
                if proof.status is ProjectIROutputDeterminationStatus.PROVEN:
                    proofs.append((item, proof))
                    continue
        span = item.expression.span
        diagnostic = Diagnostic(
            code="PIE-S2340",
            severity=Severity.ERROR,
            message="DISTINCT ORDER value is not proved determined by the complete visible row; selecting a hidden representative is unsupported.",
            location=SourceLocation(
                path=span.path,
                line=span.line,
                column=span.column,
                end_line=span.end_line,
                end_column=span.end_column,
            ),
        )
        return (), ProjectNonConcreteRelationOrdering(
            owner=ordering.owner,
            clause=ordering.clause,
            reason=ProjectRelationOrderingNonConcreteReason.DISTINCT_ORDER_NOT_DETERMINED,
            blocker=item,
            diagnostics=(diagnostic,),
        )
    return tuple(proofs), None


def _finish_completed_output(
    *,
    completion: ProjectCompletion,
    owner: ProjectDeclarationOccurrence,
    base_entry: ProjectEffectiveOutputEntry,
    root: ProjectFinalOutputRoot,
    fields: tuple[ProjectCompletedOutputField, ...],
    schema: ProjectRowSchema,
    row_domain: ProjectCompletedRowDomain,
    ordering: ProjectRelationOrdering | None,
    limit: ProjectRelationLimit | None,
    dependencies: tuple[ProjectCompletionDependency, ...],
) -> ProjectCompletedEffectiveOutput | ProjectEffectiveOutputCompletionTerminal:
    sources = tuple(_selected_type_sources(root, selected) for selected in fields)
    if any(sources):
        fields = tuple(
            replace(selected, type_sources=parents)
            for selected, parents in zip(fields, sources, strict=True)
        )
    clause = _derived_definition(owner).distinct_clause
    if clause is not None:
        _validate_distinct_projection(root, fields)
        equivalence = ProjectRowEquivalence(
            fields=fields,
            types=completion.plan.attribution._authority.type_source_resolutions,
        )
        if not equivalence.supported:
            failure = ProjectDistinctUnsupported(equivalence=equivalence)
            if isinstance(root, ProjectConcreteJoinedQualify):
                return _terminal(
                    base_entry=base_entry,
                    reason=ProjectEffectiveOutputCompletionTerminalReason.DISTINCT_NON_CONCRETE,
                    blocker=failure,
                    diagnostics=failure.diagnostics,
                    joined_qualify=root,
                )
            return _no_join_terminal(
                semantic_facts=root.semantic_facts,
                base_entry=base_entry,
                upstream_entry=root.upstream_entry,
                reason=ProjectEffectiveOutputCompletionTerminalReason.DISTINCT_NON_CONCRETE,
                blocker=failure,
                diagnostics=failure.diagnostics,
            )
        order_proofs, order_failure = _distinct_ordering(root, fields, ordering)
        if order_failure is not None:
            if isinstance(root, ProjectConcreteJoinedQualify):
                return _terminal(
                    base_entry=base_entry,
                    reason=ProjectEffectiveOutputCompletionTerminalReason.ORDER_NON_CONCRETE,
                    blocker=order_failure,
                    diagnostics=order_failure.diagnostics,
                    joined_qualify=root,
                )
            return _no_join_terminal(
                semantic_facts=root.semantic_facts,
                base_entry=base_entry,
                upstream_entry=root.upstream_entry,
                reason=ProjectEffectiveOutputCompletionTerminalReason.ORDER_NON_CONCRETE,
                blocker=order_failure,
                diagnostics=order_failure.diagnostics,
            )
        distinct = ProjectDistinct(
            owner=owner,
            clause=clause,
            root=root,
            fields=fields,
            types=equivalence.types,
            ordering=ordering,
            order_proofs=order_proofs,
            input_domain=row_domain,
            global_input=_distinct_global_input(root, row_domain),
        )
        row_domain = ProjectCompletedRowDomain(
            kind=ProjectCompletedRowDomainKind.GLOBAL
            if distinct.global_input
            else ProjectCompletedRowDomainKind.DISTINCT,
            distinct=distinct,
        )
    return ProjectCompletedEffectiveOutput(
        owner=owner,
        base_entry=base_entry,
        root=root,
        fields=fields,
        schema=schema,
        row_domain=row_domain,
        ordering=ordering,
        limit=limit,
        dependencies=dependencies,
    )


def _complete_set_output(
    completion: ProjectCompletion,
    base_entry: ProjectEffectiveOutputEntry,
    available: tuple[ProjectEffectiveOutputCompletionEntry, ...],
    current: _CurrentJoinBuild | None = None,
) -> ProjectCompletedSetOutput | ProjectEffectiveOutputCompletionTerminal:
    scope = ProjectSetInputScope(
        completion=completion, base_entry=base_entry, available=available
    )
    definition = base_entry.owner.definition
    assert isinstance(definition, SetRelationDef)
    body = definition.body

    def failed(
        reason: ProjectSetFailureReason,
        blockers: tuple[object, ...],
        diagnostics: tuple[Diagnostic, ...],
    ):
        failure = ProjectSetFailure(
            scope=scope, reason=reason, blockers=blockers, diagnostics=diagnostics
        )
        return _terminal(
            base_entry=base_entry,
            reason=ProjectEffectiveOutputCompletionTerminalReason.SET_NON_CONCRETE,
            blocker=failure,
            diagnostics=failure.diagnostics,
        )

    environment = scope.references[0].environment
    owner_symbols = environment.find_scoped_relation_name(
        base_entry.owner, definition.name
    )
    if (
        len(owner_symbols) != 1
        or owner_symbols[0].target_occurrence is not base_entry.owner
    ):
        issues = environment.find_scoped_issues(base_entry.owner, definition.name)
        owner_diagnostics = tuple(
            d
            for issue in issues
            for d in (
                (issue.diagnostic,)
                if issue.diagnostic is not None
                else issue.suppressing_diagnostics
            )
        )
        return failed(
            ProjectSetFailureReason.INPUT_UNAVAILABLE, issues, owner_diagnostics
        )
    if body.quantifier is None or len(body.operands) < 2:
        reason = (
            ProjectSetFailureReason.QUANTIFIER_REQUIRED
            if body.quantifier is None
            else ProjectSetFailureReason.OPERAND_ARITY
        )
        return failed(
            reason,
            (body,),
            (
                set_diagnostic(
                    scope,
                    "PIE-S2341",
                    "Set operations require explicit ALL/DISTINCT and at least two authored operands.",
                ),
            ),
        )
    uses: list[ProjectSetOperandUse] = []
    blockers: list[object] = []
    diagnostics: list[Diagnostic] = []
    for resolution in scope.references:
        target = resolution.target_symbol
        ordinal = resolution.reference.operand_ordinal
        if target is None:
            blockers.append(resolution)
            diagnostics.extend(resolution.diagnostics)
            continue
        entries = tuple(e for e in available if e.owner is target.target_occurrence)
        if len(entries) != 1 or not isinstance(
            entries[0],
            (
                ProjectExistingEffectiveOutput,
                ProjectCompletedEffectiveOutput,
                ProjectCompletedSetOutput,
                ProjectCompletedValuesOutput,
            ),
        ):
            blockers.extend(entries or (resolution,))
            # An operand relation that fails reports its own failure.
            if len(entries) != 1:
                diagnostics.append(
                    set_diagnostic(
                        scope,
                        "PIE-S2342",
                        f"Set operand {ordinal + 1} has no concrete completed output.",
                        ordinal,
                    )
                )
            continue
        entry = entries[0]
        dependencies = tuple(
            d for d in base_entry.dependencies if d.evidence is resolution
        )
        if len(dependencies) != 1:
            raise ValueError(
                "Set operand must have one exact pre-scheduling dependency."
            )
        authority = (
            current.provider(entry)
            if current is not None
            else ProjectEffectiveJoinInputAuthority(completion=completion, entry=entry)
        )
        uses.append(
            ProjectSetOperandUse(
                scope=scope,
                resolution=resolution,
                dependency=dependencies[0],
                authority=authority,
            )
        )
    if blockers:
        return failed(
            ProjectSetFailureReason.INPUT_UNAVAILABLE,
            tuple(blockers),
            tuple(diagnostics),
        )
    # A set operation compares rows, and a nested field has no equality.
    for use in uses:
        ordinal = use.resolution.reference.operand_ordinal
        nested = tuple(
            item.selected.field
            for item in use.fields
            if is_nested_relation_field(item.selected.field)
        )
        if nested:
            blockers.append(use)
            operand = body.operands[ordinal]
            diagnostics.append(
                nested_set_operand_diagnostic(
                    operand, operand.relation_name, nested[0].name
                )
            )
    if blockers:
        return failed(
            ProjectSetFailureReason.TYPE_MISMATCH, tuple(blockers), tuple(diagnostics)
        )
    widths = tuple(len(use.fields) for use in uses)
    if len(set(widths)) != 1:
        return failed(
            ProjectSetFailureReason.WIDTH_MISMATCH,
            tuple(uses),
            (
                set_diagnostic(
                    scope, "PIE-S2342", f"Set operand widths differ: {widths}."
                ),
            ),
        )
    for operand, use in enumerate(uses):
        for position, (first, other) in enumerate(
            zip(uses[0].fields, use.fields, strict=True)
        ):
            if not compatible_row_types(first, other):
                blockers.extend((first, other))
                diagnostics.append(
                    set_diagnostic(
                        scope,
                        "PIE-S2343",
                        f"Set operand {operand + 1}, field {position + 1} requires exact compatible types and validated identical Decimal precision/scale.",
                        operand,
                    )
                )
    if blockers:
        return failed(
            ProjectSetFailureReason.TYPE_MISMATCH, tuple(blockers), tuple(diagnostics)
        )
    if (
        body.kind is not SetOperationKind.UNION
        or body.quantifier is SetOperationQuantifier.DISTINCT
    ):
        for operand, use in enumerate(uses):
            for position, fact in enumerate(use.fields):
                if fact.reason is not None:
                    blockers.append(fact)
                    diagnostics.append(
                        set_diagnostic(
                            scope,
                            "PIE-S2344",
                            f"Set operand {operand + 1}, field {position + 1} of type '{fact.selected.field.resolved_type.name}' lacks required row equivalence: {fact.reason.value}.",
                            operand,
                        )
                    )
    if blockers:
        return failed(
            ProjectSetFailureReason.EQUIVALENCE_UNSUPPORTED,
            tuple(blockers),
            tuple(diagnostics),
        )
    return ProjectCompletedSetOutput(
        root=ProjectSetOperation(scope=scope, uses=tuple(uses))
    )


def _complete_values_output(
    completion: ProjectCompletion, base_entry: ProjectEffectiveOutputEntry
) -> ProjectCompletedValuesOutput | ProjectEffectiveOutputEntry:
    """Complete one typed VALUES body; a rejected body keeps its base terminal.

    A rejected body keeps the diagnostics its semantic facts already carry. As
    for a SELECT owner, whether others may read it by name is the readers'
    concern, not the body's.
    """
    owner = base_entry.owner
    definition = owner.definition
    assert isinstance(
        definition, (ValuesRelationDef, TableFunctionRelationDef, UnnestRelationDef)
    )
    if (
        type(base_entry) is not ProjectEffectiveOutputTerminal
        or base_entry.dependencies
    ):
        raise ValueError(
            "VALUES completion requires its dependency-free base terminal."
        )
    facts = _semantic_facts(completion, owner)
    root: ProjectValuesRelation | ProjectTableFunctionRelation | ProjectUnnestRelation
    if isinstance(definition, ValuesRelationDef):
        root = ProjectValuesRelation(definition=definition)
    elif isinstance(definition, TableFunctionRelationDef):
        root = ProjectTableFunctionRelation(definition=definition)
    else:
        unnest = facts.unnest_occurrence
        if unnest is None:
            raise ValueError("Unnest completion requires its exact input fact.")
        root = ProjectUnnestRelation(definition=definition, fact=unnest)
    if facts.helper_diagnostics != root.diagnostics:
        raise ValueError("VALUES completion lost its exact semantic diagnostics.")
    if root.diagnostics or root.schema is None:
        # An Unnest whose field is untyped also keeps its base terminal.
        return base_entry
    return ProjectCompletedValuesOutput(base_entry=base_entry, root=root)


def _complete_joined_output(
    *,
    completion: ProjectCompletion,
    base_entry: ProjectEffectiveOutputTerminal,
    result: ProjectJoinedQualifyResult,
) -> ProjectCompletedEffectiveOutput | ProjectEffectiveOutputCompletionTerminal:
    if type(result) is ProjectNonConcreteJoinedQualify:
        return _terminal(
            base_entry=base_entry,
            reason=(
                ProjectEffectiveOutputCompletionTerminalReason.JOINED_QUALIFY_NON_CONCRETE
            ),
            blocker=result,
            diagnostics=(
                *result.diagnostics,
                *_unreached_joined_select_diagnostics(completion, result),
                *_repeated_aggregated_select_diagnostics(completion, result),
            ),
            joined_qualify=result,
        )
    if type(result) is not ProjectConcreteJoinedQualify:
        raise TypeError("Joined completion requires one exact Slice-11 variant.")
    owner = base_entry.owner
    definition = _derived_definition(owner)
    names, name_diagnostics = _output_names(definition)
    if names is None:
        return _terminal(
            base_entry=base_entry,
            reason=(
                ProjectEffectiveOutputCompletionTerminalReason.PROJECTION_NON_CONCRETE
            ),
            blocker=definition.select_items,
            # With every item named, only a repeated name stops the outputs,
            # so each other item still reports its own errors, as in a single
            # file.
            diagnostics=(
                _repeated_joined_select_diagnostics(completion, result)
                if all(
                    _projection_output_name(item) is not None
                    for item in definition.select_items
                )
                else name_diagnostics
            ),
            joined_qualify=result,
        )
    fields, blocker, diagnostics = _joined_final_fields(
        completion=completion,
        result=result,
        names=names,
    )
    if fields is None:
        return _terminal(
            base_entry=base_entry,
            reason=(
                ProjectEffectiveOutputCompletionTerminalReason.PROJECTION_NON_CONCRETE
            ),
            blocker=blocker,
            diagnostics=diagnostics,
            joined_qualify=result,
        )
    ordering = _joined_relation_ordering(result)
    if type(ordering) is ProjectNonConcreteRelationOrdering:
        return _terminal(
            base_entry=base_entry,
            reason=ProjectEffectiveOutputCompletionTerminalReason.ORDER_NON_CONCRETE,
            blocker=ordering,
            diagnostics=ordering.diagnostics,
            joined_qualify=result,
        )
    limit = _relation_limit(owner)
    if type(limit) is ProjectNonConcreteRelationLimit:
        return _terminal(
            base_entry=base_entry,
            reason=ProjectEffectiveOutputCompletionTerminalReason.LIMIT_NON_CONCRETE,
            blocker=limit,
            diagnostics=limit.diagnostics,
            joined_qualify=result,
        )
    schema = ProjectRowSchema(
        fields={output.output_name: output.field for output in fields}
    )
    return _finish_completed_output(
        completion=completion,
        owner=owner,
        base_entry=base_entry,
        root=result,
        fields=fields,
        schema=schema,
        row_domain=_joined_row_domain(result),
        ordering=cast(ProjectRelationOrdering | None, ordering),
        limit=cast(ProjectRelationLimit | None, limit),
        dependencies=base_entry.dependencies,
    )


# The no-JOIN replay stages that type a body's clauses, in replay order.
(
    _LETS_STAGE,
    _WHERE_STAGE,
    _PROJECTION_STAGE,
    _WINDOWS_STAGE,
    _QUALIFY_STAGE,
    _ORDER_STAGE,
) = range(6)


def _complete_no_join_output(
    *,
    completion: ProjectCompletion,
    base_entry: ProjectEffectiveOutputEntry,
    upstream_entry: ProjectConcreteEffectiveOutputEntry,
    available: tuple[ProjectEffectiveOutputCompletionEntry, ...] = (),
) -> ProjectCompletedEffectiveOutput | ProjectEffectiveOutputCompletionTerminal:
    owner = base_entry.owner
    definition = _derived_definition(owner)
    if definition.join_clauses:
        raise ValueError("Effective no-JOIN replay cannot reopen authored JOIN.")
    semantic = _semantic_facts(completion, owner)
    resolution = semantic.resolution
    if (
        resolution is None
        or len(base_entry.dependencies) != 1
        or (
            base_entry.dependencies[0].evidence is not resolution
            or base_entry.dependencies[0].target is not upstream_entry.owner
        )
    ):
        raise ValueError("No-JOIN replay requires one exact retained dependency.")
    input_schema = _entry_schema(upstream_entry)
    upstream_definition = resolution.target_symbol.target_occurrence.definition
    if type(upstream_definition) not in {
        SourceDef,
        TableDef,
        QueryDef,
        SetRelationDef,
        ValuesRelationDef,
        TableFunctionRelationDef,
    }:
        raise TypeError("No-JOIN replay upstream must produce rows.")
    predicate_catalog = ProjectRelationshipPredicateCatalog(
        semantic_result=completion.verification.root.join_regions.uses.semantic_result
    )
    predicate_expressions = bind_project_no_join_relationship_predicates(
        predicate_catalog,
        owner,
        completion.verification.root.join_regions.uses.relational,
        input_schema,
    )
    let_scope = build_project_relation_let_scope_facts(
        definition=definition,
        input_schema=input_schema,
        normalized_bindings={
            record.context: record.expression
            for record in predicate_expressions
            if type(record.context) is LetBinding
        }
        or None,
        failed_relationship_calls=tuple(
            failure
            for record in predicate_expressions
            if type(record.context) is LetBinding
            for failure in record.failed_calls
        ),
        upstream_definition=cast(
            SourceDef
            | TableDef
            | QueryDef
            | SetRelationDef
            | ValuesRelationDef
            | TableFunctionRelationDef,
            upstream_definition,
        ),
    )
    # A read of a nested field of the replayed input has no scalar value: the
    # stage that types its clause stops with its PIE-S2805 beside its own
    # diagnostics, as it stops for them. A stage that stops with neither
    # reports the later stages' instead, since a relation with a nested
    # field read reports no PIE-S2333 of its own.
    nested = nested_reference_facts(
        definition, input_schema, let_scope, relation_let=owner.let_position is not None
    )
    stages = (
        nested.lets,
        nested.where,
        nested.projection,
        nested.windows,
        nested.qualify,
        nested.order,
    )

    def stop(
        stage: int,
        reason: ProjectEffectiveOutputCompletionTerminalReason,
        blocker: object,
        own: tuple[Diagnostic, ...] = (),
    ) -> ProjectEffectiveOutputCompletionTerminal:
        diagnostics = with_nested_references(own, stages[stage])
        return _no_join_terminal(
            semantic_facts=semantic,
            base_entry=base_entry,
            reason=reason,
            blocker=blocker,
            diagnostics=diagnostics
            or tuple(item for later in stages[stage + 1 :] for item in later),
            upstream_entry=upstream_entry,
        )

    names, name_diagnostics = _output_names(definition)
    if names is None:
        return stop(
            _PROJECTION_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.PROJECTION_NON_CONCRETE,
            definition.select_items,
            name_diagnostics,
        )
    let_any_values: list[ProjectAnyValue] = []
    earlier_lets: list[ProjectAnyLetValue] = []
    for binding in let_scope.bindings:
        record = select_project_predicate_expression(
            predicate_expressions, owner, binding.expression
        )
        normalized = binding.expression if record is None else record.expression
        checked = analyze_any_values(
            root=predicate_catalog.semantic_result,
            owner=owner,
            authored=binding.expression,
            expression=normalized,
            normalized_any=() if record is None else record.any_expressions,
            retained_bindings=None if record is None else record.any_bindings,
            failed_relationship_calls=() if record is None else record.failed_calls,
            outer_fields=tuple(
                ProjectAnyField(binding=resolution, source_field=field)
                for field in input_schema.fields.values()
            ),
            let_values=tuple(earlier_lets),
            available=available,
        )
        let_any_values.extend(checked)
        # A typed ANY restates its rejected calls' errors, which the record owns.
        restated = {id(item) for item in (() if record is None else record.diagnostics)}
        errors = (
            *(record.diagnostics if record is not None else ()),
            *(
                item
                for value in checked
                for item in value.diagnostics
                if id(item) not in restated
            ),
        )
        if errors:
            retained = errors
            if record is not None and record.failed_calls:
                # A rejected call keeps the errors the LET scope scanned around
                # it; any other LET error keeps only its own diagnostics.
                owned = {id(diagnostic) for diagnostic in errors}
                retained += tuple(
                    diagnostic
                    for diagnostic in let_scope.diagnostics
                    if id(diagnostic) not in owned
                )
            return stop(
                _LETS_STAGE,
                ProjectEffectiveOutputCompletionTerminalReason.LET_NON_CONCRETE,
                checked,
                retained,
            )
        if checked:
            let_scope = replace(
                let_scope,
                existence_values=tuple(let_any_values),
                expression_value_types={
                    **let_scope.expression_value_types,
                    **{
                        expression: value_type
                        for value in checked
                        for expression, value_type in value.value_types.items()
                    },
                },
            )
        value_type = let_scope.value_types.get(binding.name)
        if value_type is not None:
            earlier_lets.append(
                ProjectAnyLetValue(
                    binding=binding,
                    expression=normalized,
                    value_type=value_type,
                    authority=let_scope,
                )
            )
    if nested.lets or let_scope.status not in {
        ProjectLetScopeFactsStatus.ABSENT,
        ProjectLetScopeFactsStatus.CONCRETE,
    }:
        return stop(
            _LETS_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.LET_NON_CONCRETE,
            let_scope,
            let_scope.diagnostics,
        )
    where = _no_join_where(
        completion=completion,
        available=available,
        owner=owner,
        input_schema=input_schema,
        let_scope=let_scope,
        read_types=semantic.scalar_read_types,
        captures=semantic.captured_value_types,
        predicate_expressions=predicate_expressions,
    )
    if nested.where or type(where) is ProjectNoJoinScalarExpression:
        return stop(
            _WHERE_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.WHERE_NON_CONCRETE,
            where,
            where.diagnostics,
        )
    if type(where) is not ProjectConcreteNoJoinWhere:
        raise AssertionError("No-JOIN WHERE lost its exact result variant.")
    no_group = no_group_satisfying_diagnostic(definition)
    if no_group is not None:
        return stop(
            _PROJECTION_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.AGGREGATION_NON_CONCRETE,
            definition.satisfying_clause,
            (no_group,),
        )

    upstream_symbol = _project_symbol_for_resolution(resolution)
    mode = _mode(definition)
    limit = _relation_limit(owner)
    aggregate_readiness: ProjectAggregateGroupedClauseReadiness | None = None
    pretyped_expressions: dict[Expression, ProjectNoJoinScalarExpression] = {}
    pretyped_arguments: dict[Expression, ProjectNoJoinScalarExpression] = {}
    if mode is not ProjectJoinedAggregationMode.ABSENT:
        for item in definition.select_items:
            call = item.expression
            if not isinstance(call, CallExpr) or len(call.arguments) != 1:
                continue
            argument = call.arguments[0]
            record = select_project_predicate_expression(
                predicate_expressions, owner, argument
            )
            if record is None and not expression_has_any_values(
                predicate_catalog.semantic_result, owner, argument
            ):
                continue
            analysis = _analyze_no_join_scalar(
                completion=completion,
                available=available,
                owner=owner,
                input_schema=input_schema,
                let_scope=let_scope,
                let_values=checked_let_values(let_scope, let_scope.binding_expressions),
                expression=argument,
                read_types=semantic.scalar_read_types,
                captures=semantic.captured_value_types,
                predicate_expressions=predicate_expressions,
            )
            if analysis.status is not ProjectNoJoinScalarStatus.CONCRETE:
                return stop(
                    _PROJECTION_STAGE,
                    ProjectEffectiveOutputCompletionTerminalReason.AGGREGATION_NON_CONCRETE,
                    analysis,
                    analysis.diagnostics,
                )
            pretyped_arguments[argument] = analysis
    if mode is ProjectJoinedAggregationMode.ABSENT:
        for item in definition.select_items:
            record = select_project_predicate_expression(
                predicate_expressions, owner, item.expression
            )
            if record is None and not expression_has_any_values(
                predicate_catalog.semantic_result, owner, item.expression
            ):
                continue
            analysis = _analyze_no_join_scalar(
                completion=completion,
                available=available,
                owner=owner,
                input_schema=input_schema,
                let_scope=let_scope,
                let_values=checked_let_values(let_scope, let_scope.binding_expressions),
                expression=item.expression,
                read_types=semantic.scalar_read_types,
                captures=semantic.captured_value_types,
                predicate_expressions=predicate_expressions,
            )
            if analysis.status is not ProjectNoJoinScalarStatus.CONCRETE:
                return stop(
                    _PROJECTION_STAGE,
                    ProjectEffectiveOutputCompletionTerminalReason.PROJECTION_NON_CONCRETE,
                    analysis,
                    analysis.diagnostics,
                )
            pretyped_expressions[item.expression] = analysis
        schema_result = _project_direct_relation_row_schema(
            definition,
            source_schema=input_schema,
            source_symbol=upstream_symbol,
            upstream_definition=cast(
                SourceDef
                | TableDef
                | QueryDef
                | SetRelationDef
                | ValuesRelationDef
                | TableFunctionRelationDef,
                upstream_definition,
            ),
            fallback_path=owner.identity.module_path,
            let_scope_facts=let_scope,
            read_types=semantic.scalar_read_types,
            captured_value_types=semantic.captured_value_types,
            pretyped_expressions=pretyped_expressions,
            collect_types=semantic.collect_read_types,
        )
        base_state = _project_relation_row_schema_state_from_result(
            schema_result,
            concrete_reason=(
                ProjectRelationRowSchemaReason.DIRECT_SOURCE_CONCRETE
                if type(upstream_definition) is SourceDef
                else ProjectRelationRowSchemaReason.RELATION_UPSTREAM_CONCRETE
            ),
        )
        if (
            nested.projection
            or base_state.status is not ProjectRelationRowSchemaStatus.CONCRETE
        ):
            return stop(
                _PROJECTION_STAGE,
                ProjectEffectiveOutputCompletionTerminalReason.PROJECTION_NON_CONCRETE,
                base_state,
                schema_result.diagnostics,
            )
        aggregate_result_facts = ()
    else:
        aggregate_readiness = with_single_file_grouping_diagnostics(
            build_project_aggregate_grouped_clause_readiness(
                pretyped_arguments=pretyped_arguments,
                definition=definition,
                input_schema=input_schema,
                upstream_symbol=upstream_symbol,
                fallback_path=owner.identity.module_path,
                let_scope_facts=let_scope,
                let_computed_keys=True,
            ),
            input_schema,
            let_scope,
        )
        base_state = aggregate_readiness.finalization.state
        if (
            nested.projection
            or base_state.status is not ProjectRelationRowSchemaStatus.CONCRETE
            or (
                definition.satisfying_clause is not None
                and aggregate_readiness.status
                is not ProjectAggregateGroupedClauseReadinessStatus.CONCRETE
            )
            or (
                aggregate_readiness.status
                is not ProjectAggregateGroupedClauseReadinessStatus.CONCRETE
                and definition.order_by_clause is None
                and type(limit) is not ProjectNonConcreteRelationLimit
            )
        ):
            return stop(
                _PROJECTION_STAGE,
                ProjectEffectiveOutputCompletionTerminalReason.AGGREGATION_NON_CONCRETE,
                aggregate_readiness,
            )
        aggregate_result_facts = tuple(
            fact
            for item in definition.select_items
            if type(item.expression) is not WindowExpr
            if (name := _projection_output_name(item)) is not None
            and (
                fact := aggregate_readiness.finalization.aggregate_result_facts.get(
                    name
                )
            )
            is not None
        )
    base_schema = base_state.schema
    if base_schema is None or base_schema.is_unknown:
        raise AssertionError("Concrete replay base state lost its schema.")

    selected_window_items = tuple(
        item for item in definition.select_items if type(item.expression) is WindowExpr
    )
    if mode is ProjectJoinedAggregationMode.GLOBAL and selected_window_items:
        return stop(
            _WINDOWS_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.WINDOW_NON_CONCRETE,
            selected_window_items,
        )
    named = semantic.named_window_namespace
    if type(named) is NamedWindowResolutionFailure:
        return stop(
            _WINDOWS_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.WINDOW_NON_CONCRETE,
            named,
        )
    window_state, window_outputs = _window_output_facts(
        owner=owner,
        definition=definition,
        input_schema=input_schema,
        upstream_symbol=upstream_symbol,
        let_scope=let_scope,
        base_state=base_state,
        capabilities=completion.plan.semantic_facts.capabilities,
        named_window_namespace=(
            named if type(named) is ResolvedNamedWindowNamespace else None
        ),
    )
    if (
        nested.windows
        or window_state.status is not ProjectRelationRowSchemaStatus.CONCRETE
        or any(
            output.status is not ProjectModuleCandidateBucketStatus.CONCRETE
            for output in window_outputs
        )
    ):
        return stop(
            _WINDOWS_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.WINDOW_NON_CONCRETE,
            window_outputs,
            tuple(
                diagnostic
                for output in window_outputs
                for diagnostic in output.diagnostics
            ),
        )
    window_scope = _no_join_window_scope(
        definition=definition,
        input_schema=input_schema,
        let_scope=let_scope,
        mode=mode,
        base_schema=base_schema,
    )
    clause_dependencies = _clause_dependency_facts(
        owner=owner,
        definition=definition,
        input_schema=input_schema,
        group_input_status=ProjectModuleCandidateBucketStatus.CONCRETE,
        state=base_state,
        grouped_order_state=window_state,
        let_scope=let_scope,
        aggregate_result_facts=aggregate_result_facts,
        computed_group_keys=_computed_group_keys(aggregate_readiness),
    )
    qualify = _no_join_qualify(
        owner=owner,
        mode=mode,
        scope=window_scope,
        selected_windows=window_outputs,
        input_context=ProjectNoJoinWindowInput(
            owner=owner,
            scope=window_scope,
            input_schema=input_schema,
            let_scope=let_scope,
            base_schema=base_schema,
            targets=_window_project_targets(
                definition, window_scope, input_schema, let_scope, base_schema
            ),
        ),
        nested=nested.qualify,
    )
    if nested.qualify or not qualify.concrete:
        predicate = qualify.predicate
        if predicate is None:
            raise AssertionError("Authored replay QUALIFY lost its predicate result.")
        return stop(
            _QUALIFY_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.QUALIFY_NON_CONCRETE,
            qualify,
            predicate.diagnostics,
        )
    fields, blocker, diagnostics = _no_join_final_fields(
        completion=completion,
        owner=owner,
        input_schema=input_schema,
        let_scope=let_scope,
        mode=mode,
        aggregate_readiness=aggregate_readiness,
        base_schema=base_schema,
        window_outputs=window_outputs,
        names=names,
        pretyped_expressions=pretyped_expressions,
    )
    if fields is None:
        return stop(
            _PROJECTION_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.PROJECTION_NON_CONCRETE,
            blocker,
            diagnostics,
        )
    ordering = _no_join_relation_ordering(
        owner=owner,
        input_schema=input_schema,
        let_scope=let_scope,
        mode=mode,
        clause_dependencies=clause_dependencies,
        window_outputs=window_outputs,
        nested=nested.order,
    )
    if type(limit) is ProjectNonConcreteRelationLimit:
        # A LIMIT error is reported whatever ORDER BY is, with the ORDER BY
        # errors a check reports of any relation without JOIN inputs, each
        # read of a nested field included.
        return _no_join_terminal(
            semantic_facts=semantic,
            base_entry=base_entry,
            reason=ProjectEffectiveOutputCompletionTerminalReason.LIMIT_NON_CONCRETE,
            blocker=limit,
            diagnostics=(
                *with_nested_references(
                    ordering.diagnostics
                    if type(ordering) is ProjectNonConcreteRelationOrdering
                    and ordering.reason in CHECKED_ORDER_REASONS
                    else (),
                    nested.order,
                ),
                *limit.diagnostics,
            ),
            upstream_entry=upstream_entry,
        )
    if nested.order or type(ordering) is ProjectNonConcreteRelationOrdering:
        return stop(
            _ORDER_STAGE,
            ProjectEffectiveOutputCompletionTerminalReason.ORDER_NON_CONCRETE,
            ordering,
            ordering.diagnostics
            if type(ordering) is ProjectNonConcreteRelationOrdering
            else (),
        )
    replay_root = ProjectNoJoinReplayRoot(
        owner=owner,
        base_entry=base_entry,
        upstream_entry=upstream_entry,
        semantic_facts=semantic,
    )
    replay = ProjectConcreteNoJoinReplay(
        owner=owner,
        replay_root=replay_root,
        base_entry=base_entry,
        upstream_entry=upstream_entry,
        semantic_facts=semantic,
        input_schema=input_schema,
        let_scope=let_scope,
        where=where,
        mode=mode,
        aggregate_readiness=aggregate_readiness,
        base_state=base_state,
        window_state=window_state,
        window_outputs=window_outputs,
        window_scope=window_scope,
        clause_dependencies=clause_dependencies,
        qualify=qualify,
        predicate_expressions=predicate_expressions,
    )
    schema = ProjectRowSchema(
        fields={output.output_name: output.field for output in fields}
    )
    return _finish_completed_output(
        completion=completion,
        owner=owner,
        base_entry=base_entry,
        root=replay,
        fields=fields,
        schema=schema,
        row_domain=_no_join_row_domain(
            upstream_entry=upstream_entry,
            mode=mode,
            readiness=aggregate_readiness,
        ),
        ordering=cast(ProjectRelationOrdering | None, ordering),
        limit=cast(ProjectRelationLimit | None, limit),
        dependencies=base_entry.dependencies,
    )


def _joined_consumer(
    completion: ProjectCompletion, owner: ProjectDeclarationOccurrence
) -> bool:
    """Whether a relation with JOIN inputs reads this producer, with a JOIN
    or with FROM."""

    for dependency in completion.dependencies:
        if dependency.target is not owner:
            continue
        definition = dependency.consumer.definition
        if (
            type(definition) in {TableDef, QueryDef}
            and cast(_DerivedRelation, definition).join_clauses
        ):
            return True
    return False


def _promoted_scalar_producer(
    *,
    completion: ProjectCompletion,
    base_entry: ProjectExistingEffectiveOutput,
    upstream: ProjectEffectiveOutputCompletionEntry,
) -> ProjectCompletedEffectiveOutput | ProjectEffectiveOutputCompletionTerminal | None:
    """Promote one existing no-JOIN producer body onto the current-input route.

    A current JOIN input keeps its exact value authority at its completed output
    field, so a producer whose retained relation lineage is an evidenced
    non-concrete fact needs the richer completed route rather than the historical
    source-root projection. The promotion reuses the existing replay builder and is
    adopted for exactly two admitted bodies: an ordinary scalar body, whose every
    selected output value is an ordinary scalar expression or a Collect read and
    which introduces no later stage at all, and a grouped or global aggregate body whose readiness is
    concrete and whose every selected output is that stage's own grouped result.
    A window or QUALIFY stage, selected or hidden, and a relation ORDER or LIMIT
    barrier still keep their established base route, its diagnostics and its
    historical properties, as does every other candidate. A replay that stops
    is returned when a relation with JOIN inputs reads the producer, which it
    reads on no other route; the producer keeps its base route for its other
    readers.
    """

    definition = base_entry.owner.definition
    if type(definition) not in {TableDef, QueryDef}:
        return None
    derived = cast(_DerivedRelation, definition)
    if derived.join_clauses or type(upstream) not in {
        ProjectExistingEffectiveOutput,
        ProjectCompletedEffectiveOutput,
        ProjectCompletedSetOutput,
    }:
        return None
    lineages = completion.plan.attribution.find_row_lineage(
        _declaration_identity(base_entry.owner)
    )
    # An absent or ambiguous lineage is not an evidenced non-concrete lineage.
    if (
        len(lineages) != 1
        or lineages[0].status is ProjectRelationRowSchemaStatus.CONCRETE
    ):
        return None
    resolution = _semantic_facts(completion, base_entry.owner).resolution
    if (
        resolution is None
        or len(base_entry.dependencies) != 1
        or base_entry.dependencies[0].evidence is not resolution
        or base_entry.dependencies[0].target is not upstream.owner
    ):
        return None
    replay = _complete_no_join_output(
        completion=completion,
        base_entry=base_entry,
        upstream_entry=cast(ProjectConcreteEffectiveOutputEntry, upstream),
    )
    if isinstance(replay, ProjectEffectiveOutputCompletionTerminal):
        return replay if _joined_consumer(completion, base_entry.owner) else None
    root = replay.root
    # Hidden and unselected later-stage values count: a scalar-looking select list
    # does not prove the body introduces no window or QUALIFY stage.
    if type(root) is not ProjectConcreteNoJoinReplay:
        return None
    qualify = root.qualify
    if root.window_outputs or qualify.kind is not ProjectNoJoinQualifyKind.ABSENT:
        # A completed window or QUALIFY body transports its own window results, so
        # the joined consumer reads the established stage output instead of the
        # historical source-root projection. Admission stays narrow: the QUALIFY
        # predicate must be concrete, every hidden attempt must have resolved to a
        # real computation rather than an unsupported or absent site, no relation
        # ORDER or LIMIT barrier may ride along, and an authored JOIN must actually
        # consume this producer. A selected output is then either an ordinary
        # carried scalar or this stage's own window result.
        if (
            replay.ordering is not None
            or replay.limit is not None
            or not qualify.concrete
            or any(
                type(attempt.analysis) not in _CONCRETE_COMPUTATIONS
                for attempt in qualify.hidden_attempts
            )
            or not _joined_consumer(completion, base_entry.owner)
        ):
            return None
        admitted = {
            ProjectNoJoinScalarExpression,
            ProjectModuleWindowOutputFact,
            ProjectModuleCollectReadFact,
            ProjectModuleNestedCarryFact,
        }
        if not replay.fields or any(
            type(item.source) not in admitted for item in replay.fields
        ):
            return None
        return replay
    if qualify.selected_windows or qualify.hidden_attempts:
        return None
    if root.mode is ProjectJoinedAggregationMode.ABSENT:
        if root.aggregate_readiness is not None:
            return None
        # A Collect read or carried nested field is an ordinary selected value.
        expected: frozenset[type] = frozenset(
            {
                ProjectNoJoinScalarExpression,
                ProjectModuleCollectReadFact,
                ProjectModuleNestedCarryFact,
            }
        )
    else:
        # A grouped or global result is admitted only with its own successful and
        # complete readiness, only where no result barrier rides along, and only
        # where an authored JOIN actually consumes this producer: the replayed
        # grain, not the raw source row, becomes the transported value, and every
        # other consumer keeps the producer's own historical properties.
        readiness = root.aggregate_readiness
        if (
            readiness is None
            or readiness.status
            is not ProjectAggregateGroupedClauseReadinessStatus.CONCRETE
            or replay.ordering is not None
            or replay.limit is not None
            or not _joined_consumer(completion, base_entry.owner)
        ):
            return None
        expected = frozenset({ProjectNoJoinGroupedOutput})
    if not replay.fields or any(
        type(item.source) not in expected for item in replay.fields
    ):
        return None
    return replay


def _joined_result_owner(
    result: ProjectJoinedQualifyResult,
) -> ProjectDeclarationOccurrence:
    return result.window_stage.input_aggregation.input_filter.entry.owner


def _current_region_for_result(
    result: ProjectJoinedQualifyResult,
) -> ProjectCurrentJoinRegion | None:
    source = (
        result.window_stage.input_aggregation.input_filter.joined_semantics.row_source
    )
    return source.region if type(source) is ProjectCurrentJoinedRowSource else None


def _validate_current_terminal(
    terminal: ProjectEffectiveOutputCompletionTerminal,
) -> None:
    region = terminal.current_region
    if (
        type(region) is not ProjectCurrentJoinRegion
        or region.ledger.owner is not terminal.owner
        or type(terminal.base_entry) is not ProjectEffectiveOutputTerminal
        or terminal.base_entry.cycle_blocker is not None
        or terminal.replay_root is not None
        or terminal.upstream_entry is not None
    ):
        raise ValueError("Current terminal requires exact local JOIN authority.")
    result = terminal.joined_qualify
    if result is None:
        blocker = terminal.blocker
        if (
            terminal.reason
            is not ProjectEffectiveOutputCompletionTerminalReason.CURRENT_JOIN_TAIL_NON_CONCRETE
            or type(blocker) is not ProjectNonConcreteJoinedRowSemantics
        ):
            raise ValueError("Current readiness terminal requires its exact blocker.")
        source = blocker.namespaces.binding_environment.row_source
        if (
            type(source) is not ProjectCurrentJoinedRowSource
            or source.region is not region
        ):
            raise ValueError("Current readiness blocker lost exact JOIN membership.")
    elif _current_region_for_result(result) is not region:
        raise ValueError("Current terminal cannot substitute an alternate tail root.")
    elif (
        terminal.reason
        is ProjectEffectiveOutputCompletionTerminalReason.JOINED_QUALIFY_NON_CONCRETE
    ):
        if (
            type(result) is not ProjectNonConcreteJoinedQualify
            or terminal.blocker is not result
        ):
            raise ValueError("Current terminal must retain its exact QUALIFY blocker.")
    elif type(result) is not ProjectConcreteJoinedQualify or terminal.reason not in {
        ProjectEffectiveOutputCompletionTerminalReason.DISTINCT_NON_CONCRETE,
        ProjectEffectiveOutputCompletionTerminalReason.PROJECTION_NON_CONCRETE,
        ProjectEffectiveOutputCompletionTerminalReason.ORDER_NON_CONCRETE,
        ProjectEffectiveOutputCompletionTerminalReason.LIMIT_NON_CONCRETE,
    }:
        raise ValueError(
            "Current terminal requires concrete tail evidence for finalization."
        )


def _validate_current_inventory(overlay: ProjectEffectiveOutputCompletion):
    historical = overlay.condition_authority
    if historical is None:
        if (
            overlay.current_regions
            or overlay.current_readiness
            or overlay.current_tails
            or overlay.input_scopes
            or overlay.allocation_events
            or overlay.operative_conditions is not None
        ):
            raise ValueError(
                "Current completion requires its exact condition authority."
            )
        return {}
    if historical.uses is not overlay.base.verification.root.join_regions.uses:
        raise ValueError(
            "Current completion roots must share exact historical authority."
        )
    operative = overlay.operative_conditions
    if operative is not historical and (
        type(operative) is not ProjectJoinConditionCompletion
        or operative.historical is not historical
    ):
        raise ValueError(
            "Current completion requires its exact operative condition tuple."
        )
    assert operative is not None
    scope_owners = tuple(scope.ledger.owner for scope in overlay.input_scopes)
    expected_scope_owners = tuple(
        owner
        for owner in overlay.schedule
        if any(owner is item for item in scope_owners)
    )
    if not _same_objects(scope_owners, expected_scope_owners):
        raise ValueError("Current input scopes require unique scheduled owner order.")
    entries = {id(entry.owner): entry for entry in overlay.entries}
    prefix = [entries[id(owner)] for owner in overlay.base.topology.blocked_owners]
    for owner in overlay.schedule:
        scopes = tuple(
            scope for scope in overlay.input_scopes if scope.ledger.owner is owner
        )
        if scopes:
            scope = scopes[0]
            if (
                scope.completion is not overlay.base
                or scope.uses is not historical.uses
                or not _same_objects(scope.available_entries, tuple(prefix))
            ):
                raise ValueError(
                    "Current input scope must retain the exact available prefix."
                )
            scope.__post_init__()
            for binding in scope.bindings:
                authority = binding.authority
                if authority is None:
                    continue
                if type(authority) is not ProjectEffectiveJoinInputAuthority:
                    raise TypeError(
                        "Current inputs require exact completed-entry adapters."
                    )
                authority.validate()
                original = authority.entry
                if isinstance(original, ProjectExistingEffectiveOutput):
                    valid = _same_objects(authority.fields, original.properties.fields)
                else:
                    valid = len(authority.fields) == len(original.fields) and all(
                        type(actual) is ProjectCurrentInputField
                        and actual.authority is authority
                        and actual.original is retained
                        and actual.evidence is retained.field
                        and actual.identity is retained.identity
                        and actual.field_position == position
                        for position, (actual, retained) in enumerate(
                            zip(authority.fields, original.fields, strict=True)
                        )
                    )
                if not valid:
                    raise ValueError(
                        "Current adapter fields cannot graft alternate producer evidence."
                    )
        prefix.append(entries[id(owner)])
    for condition in operative.entries:
        if condition.inputs is not None and not any(
            condition.inputs.scope is scope for scope in overlay.input_scopes
        ):
            raise ValueError("Operative condition lost its exact retained input scope.")
        if condition.inputs is not None:
            expected_prefix = tuple(
                item
                for item in operative.entries
                if item.ledger is condition.ledger
                and item.use.identity.join_position
                < condition.use.identity.join_position
            )
            if not _same_objects(condition.inputs.prefix, expected_prefix):
                raise ValueError(
                    "Operative condition cannot substitute an alternate prefix."
                )
    events = overlay.allocation_events
    event_regions = tuple(
        event for event in events if type(event) is ProjectCurrentJoinRegion
    )
    if not _same_objects(event_regions, overlay.current_regions) or len(
        overlay.current_regions
    ) != len(overlay.current_readiness):
        raise ValueError(
            "Current allocation ledger must retain every exact region once."
        )
    allocation = overlay.base.verification.root.join_regions.ending_allocation
    materialized: list[ProjectCurrentMaterializedInput] = []
    for event in events:
        if (
            type(event)
            not in {ProjectCurrentMaterializedInput, ProjectCurrentJoinRegion}
            or event.starting_allocation is not allocation
        ):
            raise ValueError(
                "Current allocations require exact contiguous construction roots."
            )
        allocation = event.ending_allocation
        if isinstance(event, ProjectCurrentMaterializedInput):
            if any(
                event.authority.entry is item.authority.entry for item in materialized
            ):
                raise ValueError(
                    "One current producer cannot have competing materializations."
                )
            materialized.append(event)
    for item in materialized:
        consumed = any(
            properties.output is item
            for region in overlay.current_regions
            for properties in region.input_properties
        ) or any(
            (other.incoming is not None and other.incoming.output is item)
            or any(parent.output is item for parent in other.set_inputs)
            for other in materialized
        )
        if not consumed:
            raise ValueError(
                "Current input materialization requires an exact consumer."
            )
    owners = tuple(region.ledger.owner for region in overlay.current_regions)
    expected = tuple(
        owner
        for owner in overlay.schedule
        if any(owner is current for current in owners)
    )
    if not _same_objects(owners, expected):
        raise ValueError("Current JOIN regions must retain complete scheduled order.")
    results = {}
    tails = iter(overlay.current_tails)
    for region, readiness in zip(
        overlay.current_regions, overlay.current_readiness, strict=True
    ):
        if (
            region.conditions is not historical
            or region.input_scope is None
            or not any(region.input_scope is scope for scope in overlay.input_scopes)
        ):
            raise ValueError(
                "Current JOIN region lost exact condition/input authority."
            )
        selected = tuple(
            item for item in operative.entries if item.ledger is region.ledger
        )
        if not _same_objects(region.operative, selected):
            raise ValueError("Current JOIN cannot consume stale condition readiness.")
        source = readiness.namespaces.binding_environment.row_source
        if (
            type(source) is not ProjectCurrentJoinedRowSource
            or source.region is not region
            or source.base_verification is not overlay.base.verification
        ):
            raise ValueError("Current readiness must retain its exact input region.")
        result = None
        if isinstance(readiness, ProjectConcreteJoinedRowSemantics):
            tail = next(tails, None)
            if tail is None or len(tail.results) != 1:
                raise ValueError(
                    "Current completion requires each exact local tail once."
                )
            filters = tail.window_set.aggregation_set.filter_set
            if (
                filters.completion is not overlay.base
                or filters.current_semantics is not readiness
            ):
                raise ValueError(
                    "Current tail cannot use foreign owner-local readiness."
                )
            result = tail.results[0]
        results[id(region.ledger.owner)] = (region, readiness, result)
    if next(tails, None) is not None:
        raise ValueError("Current completion cannot retain an unrelated tail.")
    return results


@dataclass(slots=True, kw_only=True)
class _CurrentJoinBuild:
    """Transient work state inside the existing completion schedule."""

    completion: ProjectCompletion
    conditions: ProjectJoinConditionSet
    allocation: ProjectIRAllocationState = field(init=False)
    providers: dict[int, ProjectEffectiveJoinInputAuthority] = field(
        default_factory=dict
    )
    materialized: dict[int, ProjectCurrentMaterializedInput] = field(
        default_factory=dict
    )
    operative: dict[int, ProjectJoinCondition] = field(init=False)
    scopes: list[ProjectCurrentJoinInputScope] = field(default_factory=list)
    events: list[ProjectCurrentMaterializedInput | ProjectCurrentJoinRegion] = field(
        default_factory=list
    )
    regions: list[ProjectCurrentJoinRegion] = field(default_factory=list)
    readiness: list[
        ProjectConcreteJoinedRowSemantics | ProjectNonConcreteJoinedRowSemantics
    ] = field(default_factory=list)
    tails: list[ProjectJoinedQualifySet] = field(default_factory=list)

    def __post_init__(self) -> None:
        if (
            self.conditions.uses
            is not self.completion.verification.root.join_regions.uses
        ):
            raise ValueError(
                "Current JOIN work requires exact completion/condition roots."
            )
        self.allocation = (
            self.completion.verification.root.join_regions.ending_allocation
        )
        self.operative = {id(item.use): item for item in self.conditions.entries}

    def provider(
        self, entry: ProjectConcreteEffectiveOutputEntry
    ) -> ProjectEffectiveJoinInputAuthority:
        key = id(entry)
        if key not in self.providers:
            self.providers[key] = ProjectEffectiveJoinInputAuthority(
                completion=self.completion, entry=entry
            )
        return self.providers[key]

    def materialize(
        self, authority: ProjectEffectiveJoinInputAuthority
    ) -> ProjectIROutputRelationalProperties:
        if authority.historical_properties is not None:
            return authority.historical_properties
        key = id(authority.entry)
        if key in self.materialized:
            result = self.materialized[key]
            if result.authority is not authority:
                raise ValueError(
                    "Current materialization cannot replace its exact producer."
                )
            return result.properties
        entry = authority.entry
        if not isinstance(
            entry,
            (
                ProjectCompletedEffectiveOutput,
                ProjectCompletedSetOutput,
                ProjectCompletedValuesOutput,
            ),
        ):
            raise TypeError("Materialization requires a completed producer.")
        set_inputs = (
            tuple(self.materialize(use.authority) for use in entry.root.uses)
            if isinstance(entry, ProjectCompletedSetOutput)
            else ()
        )
        incoming = None
        if isinstance(entry, ProjectCompletedEffectiveOutput) and isinstance(
            entry.root, ProjectConcreteNoJoinReplay
        ):
            incoming = self.materialize(self.provider(entry.root.upstream_entry))
        result = ProjectCurrentMaterializedInput(
            authority=authority,
            starting_allocation=self.allocation,
            incoming=incoming,
            set_inputs=set_inputs,
        )
        self.materialized[key] = result
        self.events.append(result)
        self.allocation = result.ending_allocation
        return result.properties

    def attempt(
        self,
        base_entry: ProjectEffectiveOutputTerminal,
        available: tuple[ProjectEffectiveOutputCompletionEntry, ...],
    ) -> ProjectEffectiveOutputCompletionEntry | None:
        ledgers = tuple(
            ledger
            for ledger in self.conditions.uses.ledgers
            if ledger.owner is base_entry.owner
        )
        if len(ledgers) != 1:
            return None
        ledger = ledgers[0]
        predicates = tuple(
            item for item in self.conditions.entries if item.ledger is ledger
        )
        by_owner = {id(entry.owner): entry for entry in available}
        changed_input = any(
            by_owner.get(id(dependency.target))
            is not self.completion.find_owner(dependency.target)[0]
            for dependency in base_entry.dependencies
        )
        if not changed_input and not any(
            item.use.clause.on_clause is not None
            or item.use.kind
            in {
                AuthoredJoinKind.CROSS,
                AuthoredJoinKind.RIGHT,
                AuthoredJoinKind.FULL,
                AuthoredJoinKind.SEMI,
                AuthoredJoinKind.ANTI,
            }
            for item in predicates
        ):
            return None
        bindings: list[ProjectCurrentBindingInput] = []
        for binding in ledger.bindings:
            dependencies = tuple(
                item for item in base_entry.dependencies if item.evidence is binding
            )
            if len(dependencies) != 1:
                bindings.append(
                    ProjectCurrentBindingInput(
                        binding=binding, dependency=None, blocker=binding
                    )
                )
                continue
            dependency = dependencies[0]
            source = by_owner.get(id(dependency.target))
            if source is None:
                raise ValueError(
                    "Scheduled current input lost its exact earlier producer."
                )
            if isinstance(
                source,
                (
                    ProjectExistingEffectiveOutput,
                    ProjectCompletedEffectiveOutput,
                    ProjectCompletedSetOutput,
                    ProjectCompletedValuesOutput,
                ),
            ):
                bindings.append(
                    ProjectCurrentBindingInput(
                        binding=binding,
                        dependency=dependency,
                        authority=self.provider(source),
                    )
                )
            else:
                bindings.append(
                    ProjectCurrentBindingInput(
                        binding=binding, dependency=dependency, blocker=source
                    )
                )
        scope = ProjectCurrentJoinInputScope(
            completion=self.completion,
            uses=self.conditions.uses,
            ledger=ledger,
            available_entries=available,
            bindings=tuple(bindings),
        )
        rebuilt: list[ProjectJoinCondition] = []
        for old in predicates:
            inputs = ProjectCurrentPreMatchInputs(
                scope=scope, use=old.use, prefix=tuple(rebuilt)
            )
            current = rebuild_project_join_condition(old, inputs)
            rebuilt.append(current)
            self.operative[id(old.use)] = current
        changed = any(
            current is not old for current, old in zip(rebuilt, predicates, strict=True)
        )
        unavailable = any(
            item.authority is None
            or item.binding.state is ProjectJoinUseState.AMBIGUOUS
            for item in bindings
        )
        supported = bool(rebuilt) and all(
            item.ready
            and (
                item.use.kind in {AuthoredJoinKind.INNER, AuthoredJoinKind.LEFT}
                and item.mode in {"M1", "M2", "M3", "M4"}
                or item.use.kind is AuthoredJoinKind.CROSS
                and item.mode == "M5"
                or item.use.kind
                in {
                    AuthoredJoinKind.RIGHT,
                    AuthoredJoinKind.FULL,
                    AuthoredJoinKind.SEMI,
                    AuthoredJoinKind.ANTI,
                }
                and item.mode in {"M1", "M2", "M3", "M4"}
            )
            for item in rebuilt
        )
        if (
            changed
            or unavailable
            or supported
            or any(not item.ready for item in rebuilt)
        ):
            self.scopes.append(scope)
        if unavailable:
            return _terminal(
                base_entry=base_entry,
                reason=ProjectEffectiveOutputCompletionTerminalReason.CURRENT_JOIN_INPUT_NON_CONCRETE,
                blocker=ProjectCurrentJoinInputFailure(scope=scope),
                current_inputs=scope,
                diagnostics=_semantic_facts(
                    self.completion, base_entry.owner
                ).helper_diagnostics,
            )
        failures = tuple(item for item in rebuilt if not item.ready)
        if failures:
            facts = _semantic_facts(self.completion, base_entry.owner)
            typed_ons: set[SourceLocation] = set()
            for position, condition in enumerate(rebuilt):
                clause, environment = condition.use.clause, condition.environment
                if (
                    not clause.uses_named_input
                    or condition.mode != "M3"
                    or clause.on_clause is None
                    or condition.value_type is None
                    or any(not prior.ready for prior in rebuilt[:position])
                    or environment.blocked_bindings
                    or not _same_objects(
                        environment.source_candidates, (ledger.bindings[0],)
                    )
                    or any(
                        reference.target is None for reference in condition.references
                    )
                ):
                    continue
                predicate = environment.predicate_expression
                prior_diagnostics = {
                    id(diagnostic)
                    for diagnostic in (
                        *(() if predicate is None else predicate.diagnostics),
                        *(
                            diagnostic
                            for value in environment.existence_values
                            for diagnostic in value.diagnostics
                        ),
                    )
                }
                # Exact rejected calls own this ON error; no successful admission follows.
                if not (predicate is not None and predicate.failed_calls) and not any(
                    diagnostic.severity is Severity.ERROR
                    and diagnostic.code != "PIE-S2335"
                    and id(diagnostic) not in prior_diagnostics
                    for diagnostic in condition.diagnostics
                ):
                    continue
                span = clause.on_clause.span
                typed_ons.add(
                    SourceLocation(
                        path=span.path,
                        line=span.line,
                        column=span.column,
                        end_line=span.end_line,
                        end_column=span.end_column,
                    )
                )
            # Retire only this owner's canonical ON gates, preserving all causes.
            retired = tuple(
                diagnostic
                for diagnostic in syntax_diagnostics(
                    _derived_definition(facts.owner), allow_distinct=True
                )
                if diagnostic.location in typed_ons
            )
            return _terminal(
                base_entry=base_entry,
                reason=ProjectEffectiveOutputCompletionTerminalReason.CURRENT_JOIN_CONDITION_NON_CONCRETE,
                blocker=failures,
                current_inputs=scope,
                diagnostics=tuple(
                    diagnostic
                    for diagnostic in facts.helper_diagnostics
                    if diagnostic not in retired
                ),
            )
        if not supported:
            return base_entry
        properties: list[ProjectIROutputRelationalProperties] = []
        completed = False
        for item in bindings:
            authority = item.authority
            if type(authority) is not ProjectEffectiveJoinInputAuthority:
                raise TypeError(
                    "Current input requires its exact effective-output adapter."
                )
            completed = completed or authority.historical_properties is None
            properties.append(self.materialize(authority))
        if completed:
            # An `on` matches a completed input's keys once it is
            # materialized (PL.61 (1)): analyze the conditions again over them.
            materialized: list[ProjectJoinCondition] = []
            for old in predicates:
                current = rebuild_project_join_condition(
                    old,
                    ProjectCurrentPreMatchInputs(
                        scope=scope,
                        use=old.use,
                        prefix=tuple(materialized),
                        materialized=tuple(properties),
                    ),
                )
                materialized.append(current)
                self.operative[id(old.use)] = current
            rebuilt = materialized
        region = ProjectCurrentJoinRegion(
            conditions=self.conditions,
            ledger=ledger,
            starting_allocation=self.allocation,
            input_scope=scope,
            input_properties=tuple(properties),
            operative=tuple(rebuilt),
        )
        self.events.append(region)
        self.regions.append(region)
        self.allocation = region.ending_allocation
        row_source = ProjectCurrentJoinedRowSource(
            base_verification=self.completion.verification, region=region
        )
        block = ProjectConcreteQueryBlock(
            compilation_mode=ProjectCompilationMode.EXPLICIT_MODULES,
            owner_bridge=ProjectQueryBlockOwnerBridge(owner=base_entry.owner),
            row_source=row_source,
        )
        readiness = build_project_joined_completion(
            block, self.completion.plan.attribution
        )
        if not isinstance(
            readiness,
            (ProjectConcreteJoinedRowSemantics, ProjectNonConcreteJoinedRowSemantics),
        ):
            raise TypeError("Current row source lost its exact semantic result.")
        self.readiness.append(readiness)
        if isinstance(readiness, ProjectNonConcreteJoinedRowSemantics):
            unreached = _joined_let_unreached_diagnostics(
                readiness,
                base_entry.owner,
                _semantic_facts(self.completion, base_entry.owner).scalar_read_types,
            )
            return _terminal(
                base_entry=base_entry,
                reason=ProjectEffectiveOutputCompletionTerminalReason.CURRENT_JOIN_TAIL_NON_CONCRETE,
                blocker=readiness,
                # The `let:` clause's own diagnostics come first.
                diagnostics=(
                    (*readiness.namespaces.diagnostics, *unreached) if unreached else ()
                ),
                current_region=region,
            )
        row_filter = build_project_joined_row_filter(
            self.completion, base_entry, current_semantics=readiness
        )
        filters = ProjectJoinedRowFilterSet(
            completion=self.completion,
            results=(row_filter,),
            current_semantics=readiness,
        )
        tail = build_project_joined_tail(filters)
        self.tails.append(tail)
        return _complete_joined_output(
            completion=self.completion, base_entry=base_entry, result=tail.results[0]
        )

    def attempt_optional(
        self,
        base_entry: ProjectEffectiveOutputTerminal,
        available: tuple[ProjectEffectiveOutputCompletionEntry, ...],
    ) -> ProjectCompletedEffectiveOutput | None:
        """Adopt only a completed output; any other attempt leaves no trace.

        The owner then keeps its established route, so its operative conditions,
        scopes and allocations stay those of that route.
        """
        saved = (
            self.allocation,
            dict(self.providers),
            dict(self.materialized),
            dict(self.operative),
            len(self.scopes),
            len(self.events),
            len(self.regions),
            len(self.readiness),
            len(self.tails),
        )
        result = self.attempt(base_entry, available)
        if type(result) is ProjectCompletedEffectiveOutput:
            return result
        (
            self.allocation,
            self.providers,
            self.materialized,
            self.operative,
            *sizes,
        ) = saved
        for items, size in zip(
            (self.scopes, self.events, self.regions, self.readiness, self.tails),
            sizes,
            strict=True,
        ):
            del items[size:]
        return None

    def condition_result(
        self,
    ) -> ProjectJoinConditionSet | ProjectJoinConditionCompletion:
        entries = tuple(
            self.operative[id(item.use)] for item in self.conditions.entries
        )
        if all(
            actual is old
            for actual, old in zip(entries, self.conditions.entries, strict=True)
        ):
            return self.conditions
        return ProjectJoinConditionCompletion(
            historical=self.conditions, entries=entries
        )


def build_project_effective_output_completion(
    completion: ProjectCompletion,
    joined_qualifies: ProjectJoinedQualifySet,
    *,
    join_conditions: ProjectJoinConditionSet | None = None,
) -> ProjectEffectiveOutputCompletion:
    """Complete recoverable outputs once in the exact Slice-7 schedule."""

    if (
        type(completion) is not ProjectCompletion
        or type(joined_qualifies) is not ProjectJoinedQualifySet
    ):
        raise TypeError("Effective-output completion requires exact Slice-7/11 roots.")
    if (
        joined_qualifies.window_set.aggregation_set.filter_set.completion
        is not completion
    ):
        raise ValueError("Effective-output completion roots must share one snapshot.")
    qualify_by_owner: dict[int, ProjectJoinedQualifyResult] = {}
    for result in joined_qualifies.results:
        owner = _joined_result_owner(result)
        if id(owner) in qualify_by_owner:
            raise ValueError("One joined owner cannot have multiple Slice-11 results.")
        qualify_by_owner[id(owner)] = result
    base_by_owner = {
        id(owner): entry
        for owner, entry in zip(
            completion.owners,
            completion.entries,
            strict=True,
        )
    }
    built_by_owner: dict[int, ProjectEffectiveOutputCompletionEntry] = {
        id(owner): base_by_owner[id(owner)]
        for owner in completion.topology.blocked_owners
    }
    replay_roots: list[ProjectNoJoinReplayRoot] = []
    joined_route_stops: list[ProjectEffectiveOutputCompletionTerminal] = []
    current_state = (
        None
        if join_conditions is None
        else _CurrentJoinBuild(completion=completion, conditions=join_conditions)
    )
    required_current = {
        id(owner)
        for owner in completion.owners
        if isinstance(owner.definition, SetRelationDef)
        or isinstance(owner.definition, (TableDef, QueryDef))
        and owner.definition.distinct_clause is not None
    }
    predicate_owners = {
        id(owner)
        for owner in completion.owners
        if isinstance(owner.definition, (TableDef, QueryDef))
        and not owner.definition.join_clauses
        and (
            bool(
                any_value_origins(
                    completion.verification.root.join_regions.uses.semantic_result,
                    owner,
                )
            )
            or project_owner_has_relationship_calls(
                completion.verification.root.join_regions.uses.semantic_result,
                owner,
            )
        )
    }
    required_current.update(predicate_owners)
    optional_current: set[int] = set()
    if join_conditions is not None:
        required_current |= {
            id(item.use.owner)
            for item in join_conditions.entries
            if item.use.clause.on_clause is not None
            or item.use.kind
            in {
                AuthoredJoinKind.CROSS,
                AuthoredJoinKind.RIGHT,
                AuthoredJoinKind.FULL,
                AuthoredJoinKind.SEMI,
                AuthoredJoinKind.ANTI,
            }
        }
        # A relationship-only `via` INNER/LEFT carries no ON clause, so the clause
        # and kind test above left its owner out of reach of its current pre-match
        # inputs. Those owners may now use the current route, but they keep their
        # established route whenever that attempt yields no completed output, so a
        # relationship guarantee that only the historical properties can justify
        # stays exactly as available as before.
        optional_current = {
            id(item.use.owner) for item in join_conditions.entries
        } - required_current
        for required_owner in reversed(completion.schedule):
            if id(required_owner) in required_current:
                required_current.update(
                    id(dependency.target)
                    for dependency in completion.dependencies
                    if dependency.consumer is required_owner
                )
            elif id(required_owner) in optional_current:
                optional_current.update(
                    id(dependency.target)
                    for dependency in completion.dependencies
                    if dependency.consumer is required_owner
                )
        optional_current -= required_current
    changed_current: set[int] = set()
    for owner in completion.schedule:
        base_entry = base_by_owner[id(owner)]
        definition = owner.definition
        optional_route = id(owner) in optional_current
        current_needed = (
            id(owner) in required_current
            or optional_route
            or any(
                id(dependency.target) in changed_current
                for dependency in base_entry.dependencies
            )
        )
        if isinstance(definition, SetRelationDef):
            entry = _complete_set_output(
                completion, base_entry, tuple(built_by_owner.values()), current_state
            )
            built_by_owner[id(owner)] = entry
            changed_current.add(id(owner))
            continue
        if isinstance(
            definition,
            (ValuesRelationDef, TableFunctionRelationDef, UnnestRelationDef),
        ):
            entry = _complete_values_output(completion, base_entry)
            built_by_owner[id(owner)] = entry
            if entry is not base_entry:
                changed_current.add(id(owner))
            continue
        current = (
            (
                current_state.attempt_optional
                if optional_route
                else current_state.attempt
            )(base_entry, tuple(built_by_owner.values()))
            if type(base_entry) is ProjectEffectiveOutputTerminal
            and current_state is not None
            and current_needed
            else None
        )
        if current is not None:
            entry = current
        elif type(base_entry) is ProjectExistingEffectiveOutput:
            changed_upstream = (
                current_needed
                and len(base_entry.dependencies) == 1
                and built_by_owner[id(base_entry.dependencies[0].target)]
                is not base_by_owner[id(base_entry.dependencies[0].target)]
            )
            if (
                type(definition) not in {TableDef, QueryDef}
                or cast(
                    _DerivedRelation,
                    definition,
                ).qualify_clause
                is None
                and not changed_upstream
                and id(owner) not in predicate_owners
                and cast(_DerivedRelation, definition).distinct_clause is None
                # An invalid LIMIT has no IR operator; the replay's LIMIT stage
                # owns its PIE-S2307.
                and type(_relation_limit(owner)) is not ProjectNonConcreteRelationLimit
                # A Collect output is completed from its read fact (D-S04-4).
                and not base_entry.fragment.semantic_facts.collect_reads
            ):
                promoted = (
                    _promoted_scalar_producer(
                        completion=completion,
                        base_entry=base_entry,
                        upstream=built_by_owner[id(base_entry.dependencies[0].target)],
                    )
                    if current_needed and len(base_entry.dependencies) == 1
                    else None
                )
                if type(promoted) is ProjectEffectiveOutputCompletionTerminal:
                    # The producer keeps its base route; its JOIN readers
                    # follow the stop.
                    joined_route_stops.append(promoted)
                    promoted = None
                entry: ProjectEffectiveOutputCompletionEntry = (
                    base_entry if promoted is None else promoted
                )
            else:
                dependency = base_entry.dependencies
                if len(dependency) != 1:
                    raise ValueError("Historical QUALIFY replay requires one upstream.")
                upstream = built_by_owner[id(dependency[0].target)]
                if type(upstream) in {
                    ProjectExistingEffectiveOutput,
                    ProjectCompletedEffectiveOutput,
                    ProjectCompletedSetOutput,
                    ProjectCompletedValuesOutput,
                }:
                    entry = _complete_no_join_output(
                        available=tuple(built_by_owner.values()),
                        completion=completion,
                        base_entry=base_entry,
                        upstream_entry=cast(
                            ProjectConcreteEffectiveOutputEntry, upstream
                        ),
                    )
                else:
                    entry = _terminal(
                        base_entry=base_entry,
                        reason=(
                            ProjectEffectiveOutputCompletionTerminalReason.UPSTREAM_EFFECTIVE_OUTPUT_NON_CONCRETE
                        ),
                        blocker=upstream,
                        upstream_entry=upstream,
                    )
        elif type(
            base_entry
        ) is ProjectEffectiveOutputTerminal and base_entry.reason is (
            ProjectEffectiveOutputTerminalReason.JOINED_TAIL_PENDING
        ):
            result = qualify_by_owner.get(id(owner))
            if result is None:
                raise ValueError("Joined-tail completion requires one Slice-11 result.")
            entry = _complete_joined_output(
                completion=completion,
                base_entry=base_entry,
                result=result,
            )
        elif type(base_entry) is ProjectEffectiveOutputTerminal and (
            base_entry.reason
            is ProjectEffectiveOutputTerminalReason.UPSTREAM_EFFECTIVE_OUTPUT_PENDING
            or (
                current_needed
                and isinstance(definition, (TableDef, QueryDef))
                and not definition.join_clauses
                and len(base_entry.dependencies) == 1
                and base_entry.fragment.semantic_facts.resolution
                is base_entry.dependencies[0].evidence
                and (
                    definition.distinct_clause is not None
                    or id(owner) in predicate_owners
                    or built_by_owner[id(base_entry.dependencies[0].target)]
                    is not base_by_owner[id(base_entry.dependencies[0].target)]
                )
            )
        ):
            if len(base_entry.dependencies) != 1:
                raise ValueError(
                    "Pending no-JOIN output requires one exact dependency."
                )
            upstream = built_by_owner[id(base_entry.dependencies[0].target)]
            if type(upstream) in {
                ProjectExistingEffectiveOutput,
                ProjectCompletedEffectiveOutput,
                ProjectCompletedSetOutput,
                ProjectCompletedValuesOutput,
            }:
                entry = _complete_no_join_output(
                    available=tuple(built_by_owner.values()),
                    completion=completion,
                    base_entry=base_entry,
                    upstream_entry=cast(ProjectConcreteEffectiveOutputEntry, upstream),
                )
            else:
                entry = _terminal(
                    base_entry=base_entry,
                    reason=(
                        ProjectEffectiveOutputCompletionTerminalReason.UPSTREAM_EFFECTIVE_OUTPUT_NON_CONCRETE
                    ),
                    blocker=upstream,
                    upstream_entry=upstream,
                )
        else:
            entry = base_entry
        replay_root = _entry_replay_root(entry)
        if replay_root is not None:
            replay_roots.append(replay_root)
        built_by_owner[id(owner)] = entry
        if current_needed and entry is not base_entry:
            changed_current.add(id(owner))
    entries = tuple(built_by_owner[id(owner)] for owner in completion.owners)
    if set(qualify_by_owner) != {
        id(entry.owner)
        for entry in completion.entries
        if type(entry) is ProjectEffectiveOutputTerminal
        and entry.reason is ProjectEffectiveOutputTerminalReason.JOINED_TAIL_PENDING
    }:
        raise ValueError("Slice-11 results must cover the exact joined-tail inventory.")
    return ProjectEffectiveOutputCompletion(
        base=completion,
        joined_qualifies=joined_qualifies,
        replay_roots=tuple(replay_roots),
        joined_route_stops=tuple(joined_route_stops),
        owners=completion.owners,
        dependencies=completion.dependencies,
        schedule=completion.schedule,
        entries=entries,
        current_regions=() if current_state is None else tuple(current_state.regions),
        current_readiness=()
        if current_state is None
        else tuple(current_state.readiness),
        current_tails=() if current_state is None else tuple(current_state.tails),
        condition_authority=join_conditions,
        operative_conditions=None
        if current_state is None
        else current_state.condition_result(),
        input_scopes=() if current_state is None else tuple(current_state.scopes),
        allocation_events=() if current_state is None else tuple(current_state.events),
    )


def _has_distinct(completed) -> bool:
    """Whether a completed root requires the deferred DISTINCT IR consumer."""
    return any(
        isinstance(owner.definition, (TableDef, QueryDef))
        and owner.definition.distinct_clause is not None
        for owner in completed.effective_outputs.owners
    )


def _has_set_outputs(completed) -> bool:
    return any(
        isinstance(owner.definition, SetRelationDef)
        for owner in completed.effective_outputs.owners
    )


def completed_set_admission_diagnostics(
    overlay: ProjectEffectiveOutputCompletion,
) -> tuple[Diagnostic, ...]:
    diagnostics: list[Diagnostic] = []
    for entry in overlay.entries:
        if isinstance(entry, ProjectCompletedSetOutput):
            facts = _semantic_facts(overlay.base, entry.owner)
            definition = entry.owner.definition
            if isinstance(
                definition,
                (ValuesRelationDef, TableFunctionRelationDef, UnnestRelationDef),
            ) or facts.helper_diagnostics != syntax_diagnostics(definition):
                raise ValueError(
                    "Set admission requires its exact owner-held temporary cause."
                )
            diagnostics.extend(facts.helper_diagnostics)
    return tuple(diagnostics)
