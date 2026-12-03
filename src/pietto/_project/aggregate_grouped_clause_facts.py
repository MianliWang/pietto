"""Private aggregate/grouped clause-readiness facts."""

from __future__ import annotations

from collections import Counter
from collections.abc import Iterable, Mapping
from dataclasses import InitVar, dataclass, field as dataclass_field, replace
from enum import StrEnum
from typing import TYPE_CHECKING

from pietto._project.aggregate_grouped_schema import (
    ProjectAggregateGroupedSchemaFinalization,
    ProjectAnyGroupKeyFact,
    ProjectComputedGroupKeyFact,
    ProjectGroupedSchemaFacts,
    ProjectGroupKeySchemaFacts,
    _build_project_group_key_schema_attempt,
    build_project_aggregate_grouped_schema_finalization,
    build_project_group_key_schema_facts,
)
from pietto._project.let_scope_facts import (
    ProjectLetScopeFactsStatus,
    ProjectRelationLetScopeFacts,
    admitted_let_expressions,
    build_project_relation_let_scope_facts,
    checked_let_values,
)
from pietto._project.model import (
    ProjectResolvedTypeKind,
    ProjectAnyAggregateResultFact,
    ProjectAggregateCompositionResultFact,
    ProjectRelationRowSchemaStatus,
    ProjectRowField,
    ProjectRowResultRole,
    ProjectRowSchema,
    ProjectSymbol,
)
from pietto._project.row_expression_type_facts import (
    admits_nested_key,
    is_nested_group_key,
    is_nested_relation_field,
    project_row_schema_to_semantic_row_schema,
)
from pietto import ast_nodes as ast
from pietto.ast_nodes import (
    BetweenExpr,
    BinaryExpr,
    CallExpr,
    CastExpr,
    ComparisonExpr,
    ConditionalExpr,
    DottedNameExpr,
    Expression,
    GroupByItem,
    IsNullExpr,
    LiteralExpr,
    MembershipExpr,
    ParameterRefExpr,
    NameExpr,
    OrderItem,
    QueryDef,
    Script,
    SelectItem,
    SourceDef,
    TableDef,
    UnaryExpr,
    WindowExpr,
)
from pietto.errors import Diagnostic, Severity
from pietto.semantic import group_by as semantic_group_by, relation_schemas
from pietto.semantic.analyzer import _within
from pietto.semantic import satisfying as semantic_satisfying
from pietto.semantic.aggregates import (
    FLOAT_STATISTIC_AGGREGATE_NAMES,
    MAX_AGGREGATE_NAME,
    MIN_AGGREGATE_NAME,
    ORDERED_VALUE_AGGREGATE_NAMES,
    aggregate_argument_can_use_let_scope,
    aggregate_composition_leaves,
    is_semantic_aggregate_call,
    child_expressions,
    contains_semantic_aggregate,
    effective_semantic_aggregate_argument_expression,
    is_count_distinct_tuple,
    is_supported_extrema_argument,
    semantic_aggregate_call_name,
)
from pietto.semantic.expressions import infer_row_expression, _infer
from pietto.semantic.let_bindings import admitted_relation_let_expressions
from pietto.semantic.model import (
    CheckMode,
    RowSchema,
    SatisfyingResultPredicateInfo,
    ValueType,
    ValueTypeKind,
)
from pietto.semantic.relation_limits import MAX_RELATION_LIMIT, check_relation_limits
from pietto.semantic.satisfying import check_satisfying_clauses

if TYPE_CHECKING:
    from pietto._project.project_final_outputs import ProjectNoJoinScalarExpression

__all__: tuple[str, ...] = ()

_KNOWN_EXPRESSIONS = frozenset(
    {
        ast.LiteralExpr,
        ast.ParameterRefExpr,
        ast.NameExpr,
        ast.DottedNameExpr,
        ast.CallExpr,
        ast.UnaryExpr,
        ast.ConditionalExpr,
        ast.MembershipExpr,
        ast.AnyExpr,
        ast.RelationExistsExpr,
        ast.RelationScalarExpr,
        ast.RelationMembershipExpr,
        ast.CastExpr,
        ast.BinaryExpr,
        ast.ComparisonExpr,
        ast.BetweenExpr,
        ast.IsNullExpr,
        ast.WindowExpr,
        ast.GeneratorExpr,
    }
)

_DerivedRelation = TableDef | QueryDef


class ProjectRelationClauseDependencyKind(StrEnum):
    """Private kinds of immediate clause dependency."""

    GROUP_KEY_INPUT = "group_key_input"
    SATISFYING_OUTPUT = "satisfying_output"
    GROUPED_ORDER_OUTPUT = "grouped_order_output"


class ProjectAggregateGroupedClauseReadinessStatus(StrEnum):
    """Private aggregate/grouped clause-readiness states."""

    CONCRETE = "concrete"
    UNKNOWN = "unknown"
    DEFERRED = "deferred"
    BLOCKED = "blocked"


class ProjectAggregateGroupedClauseReadinessReason(StrEnum):
    """Private deterministic clause-readiness reasons."""

    CLAUSES_READY = "clauses_ready"
    SCHEMA_FINALIZATION_NON_CONCRETE = "schema_finalization_non_concrete"
    UNAVAILABLE_CLAUSE_DEPENDENCY = "unavailable_clause_dependency"
    INVALID_CLAUSE_OUTPUT_REFERENCE = "invalid_clause_output_reference"
    INVALID_CLAUSE_EXPRESSION = "invalid_clause_expression"
    UNSUPPORTED_CLAUSE_FAMILY = "unsupported_clause_family"
    MISSING_REQUIRED_CLAUSE_FACT = "missing_required_clause_fact"
    CONFLICTING_CLAUSE_FACTS = "conflicting_clause_facts"


@dataclass(frozen=True, slots=True)
class ProjectRelationClauseDependencyFact:
    """One exact immediate dependency retained by the private helper layer."""

    kind: ProjectRelationClauseDependencyKind
    source_occurrence: GroupByItem | Expression | OrderItem
    target_occurrence: ProjectAnyGroupKeyFact | SelectItem
    target_field: ProjectRowField
    aggregate_result_fact: ProjectAnyAggregateResultFact | None

    def __post_init__(self) -> None:
        """Validate local shape and identity invariants."""

        if not isinstance(self.kind, ProjectRelationClauseDependencyKind):
            raise ValueError("Clause dependency fact requires a kind")
        if not isinstance(self.target_field, ProjectRowField):
            raise ValueError("Clause dependency fact requires a target field")

        if self.kind is ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT:
            if not isinstance(self.source_occurrence, GroupByItem):
                raise ValueError("Group dependency requires a group-by source")
            if not isinstance(self.target_occurrence, ProjectAnyGroupKeyFact):
                raise ValueError("Group dependency requires a group-key fact target")
            if self.target_occurrence.item is not self.source_occurrence:
                raise ValueError("Group dependency source/fact identity mismatch")
            if self.target_occurrence.key_field is not self.target_field:
                raise ValueError("Group dependency input-field identity mismatch")
            if self.aggregate_result_fact is not None:
                raise ValueError("Group dependency cannot carry an aggregate fact")
            return

        if not isinstance(self.target_occurrence, SelectItem):
            raise ValueError("Output dependency requires a select-item target")
        if self.kind is ProjectRelationClauseDependencyKind.SATISFYING_OUTPUT:
            if not isinstance(self.source_occurrence, (NameExpr, CallExpr)):
                raise ValueError("Satisfying dependency requires an expression source")
        elif self.kind is ProjectRelationClauseDependencyKind.GROUPED_ORDER_OUTPUT:
            if not isinstance(self.source_occurrence, OrderItem):
                raise ValueError(
                    "Grouped-order dependency requires an order-item source"
                )
            if not isinstance(self.source_occurrence.expression, NameExpr):
                raise ValueError("Grouped-order dependency requires a bare-name source")
        else:
            raise ValueError("Clause dependency fact has unsupported kind")

        output_name = _projection_output_name(self.target_occurrence)
        if output_name is None or output_name != self.target_field.name:
            raise ValueError("Output dependency selected/field identity mismatch")
        if self.target_field.result_role is ProjectRowResultRole.GROUP_KEY:
            if self.aggregate_result_fact is not None:
                raise ValueError("Group-key output cannot carry an aggregate fact")
            return
        if self.target_field.result_role is not ProjectRowResultRole.AGGREGATE_RESULT:
            raise ValueError("Output dependency requires a grouped output role")
        fact = self.aggregate_result_fact
        if not isinstance(fact, ProjectAnyAggregateResultFact):
            raise ValueError("Aggregate output dependency requires aggregate fact")
        if fact.output_name != self.target_field.name:
            raise ValueError("Aggregate output dependency fact identity mismatch")
        selected_expression = self.target_occurrence.expression
        if isinstance(fact, ProjectAggregateCompositionResultFact):
            if fact.expression is not selected_expression or not fact.grouped:
                raise ValueError("Aggregate composition dependency identity mismatch")
            return
        if (
            not isinstance(selected_expression, CallExpr)
            or semantic_aggregate_call_name(selected_expression) != fact.function
            or len(selected_expression.arguments) != fact.argument_count
            or fact.grouped is not True
        ):
            raise ValueError("Aggregate output dependency selected-call mismatch")


@dataclass(frozen=True, slots=True)
class ProjectAggregateGroupedClauseReadiness:
    """Atomic helper-only clause readiness over one Slice 7 finalization."""

    definition: TableDef | QueryDef
    finalization: ProjectAggregateGroupedSchemaFinalization
    status: ProjectAggregateGroupedClauseReadinessStatus
    reason: ProjectAggregateGroupedClauseReadinessReason
    dependency_facts: tuple[ProjectRelationClauseDependencyFact, ...]
    limit_present: bool
    # The errors a single file reports of the relation's aggregates, grouping
    # and grouped ORDER BY over the same input row, when it is not ready.
    diagnostics: tuple[Diagnostic, ...] = ()
    occurrence_facts: tuple[ProjectRelationClauseDependencyFact, ...] | None = (
        dataclass_field(default=None, init=False)
    )
    satisfying: SatisfyingResultPredicateInfo | None = dataclass_field(
        default=None, init=False
    )
    _construction: InitVar[
        tuple[
            tuple[ProjectRelationClauseDependencyFact, ...],
            SatisfyingResultPredicateInfo | None,
        ]
        | None
    ] = None

    def __post_init__(
        self,
        _construction: tuple[
            tuple[ProjectRelationClauseDependencyFact, ...],
            SatisfyingResultPredicateInfo | None,
        ]
        | None = None,
    ) -> None:
        """Defensively freeze facts and enforce cross-carrier coherence."""

        if _construction is not None:
            occurrences, satisfying = _construction
            object.__setattr__(self, "occurrence_facts", occurrences)
            object.__setattr__(self, "satisfying", satisfying)
        if not isinstance(self.definition, (TableDef, QueryDef)):
            raise ValueError("Clause readiness requires a derived relation")
        if not isinstance(
            self.finalization,
            ProjectAggregateGroupedSchemaFinalization,
        ):
            raise ValueError("Clause readiness requires a schema finalization")
        if not isinstance(self.status, ProjectAggregateGroupedClauseReadinessStatus):
            raise ValueError("Clause readiness requires a status")
        if not isinstance(self.reason, ProjectAggregateGroupedClauseReadinessReason):
            raise ValueError("Clause readiness requires a reason")
        if type(self.limit_present) is not bool:
            raise ValueError("Clause readiness requires exact limit-presence bool")

        dependency_facts = tuple(self.dependency_facts)
        object.__setattr__(self, "dependency_facts", dependency_facts)
        if not all(
            isinstance(fact, ProjectRelationClauseDependencyFact)
            for fact in dependency_facts
        ):
            raise ValueError("Clause readiness requires dependency facts")

        if self.occurrence_facts is not None:
            if (
                type(self.occurrence_facts) is not tuple
                or self.status
                is not ProjectAggregateGroupedClauseReadinessStatus.CONCRETE
            ):
                raise ValueError("Complete clause occurrences require ready authority")
            summary = _dedupe_facts(self.occurrence_facts)
            if len(summary) != len(dependency_facts) or any(
                a is not b for a, b in zip(summary, dependency_facts)
            ):
                raise ValueError(
                    "Clause occurrence ledger must retain the exact summary"
                )
            expected = (
                ()
                if self.definition.satisfying_clause is None
                else _satisfying_dependency_occurrences(
                    self.definition.satisfying_clause.expression
                )
            )
            actual = tuple(
                fact.source_occurrence
                for fact in self.occurrence_facts
                if fact.kind is ProjectRelationClauseDependencyKind.SATISFYING_OUTPUT
            )
            if len(actual) != len(expected) or any(
                a is not b for a, b in zip(actual, expected)
            ):
                raise ValueError(
                    "Satisfying references must retain every authored occurrence"
                )
            if bool(expected) and self.satisfying is None:
                raise ValueError(
                    "Satisfying occurrence evidence requires original typing"
                )
        if self.satisfying is not None and (
            self.status is not ProjectAggregateGroupedClauseReadinessStatus.CONCRETE
            or self.satisfying.clause is not self.definition.satisfying_clause
        ):
            raise ValueError("Satisfying typing requires its exact ready clause")
        nested_status = self.finalization.state.status
        if nested_status is not ProjectRelationRowSchemaStatus.CONCRETE:
            expected = _readiness_status(nested_status)
            if (
                self.status is not expected
                or self.reason
                is not ProjectAggregateGroupedClauseReadinessReason.SCHEMA_FINALIZATION_NON_CONCRETE
                or dependency_facts
                or self.limit_present
            ):
                raise ValueError(
                    "Non-concrete finalization must be mirrored atomically"
                )
            return

        if self.limit_present is not (self.definition.limit_clause is not None):
            raise ValueError("Concrete finalization requires exact limit presence")

        if self.status is ProjectAggregateGroupedClauseReadinessStatus.CONCRETE:
            if (
                self.reason
                is not ProjectAggregateGroupedClauseReadinessReason.CLAUSES_READY
            ):
                raise ValueError("Concrete clause readiness requires ready reason")
            _validate_complete_dependency_facts(
                self.definition,
                self.finalization,
                dependency_facts,
            )
            return

        if dependency_facts:
            raise ValueError("Non-ready clause readiness cannot carry partial facts")
        if self.status is ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN:
            if self.reason not in {
                ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY,
                ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_OUTPUT_REFERENCE,
                ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_EXPRESSION,
            }:
                raise ValueError("Unknown clause readiness reason mismatch")
            return
        if self.status is ProjectAggregateGroupedClauseReadinessStatus.DEFERRED:
            if (
                self.reason
                is not ProjectAggregateGroupedClauseReadinessReason.UNSUPPORTED_CLAUSE_FAMILY
                or self.definition.group_by_clause is not None
                or self.definition.order_by_clause is None
                or self.definition.satisfying_clause is not None
            ):
                raise ValueError("Deferred clause readiness reason mismatch")
            return
        if self.status is ProjectAggregateGroupedClauseReadinessStatus.BLOCKED:
            if self.reason not in {
                ProjectAggregateGroupedClauseReadinessReason.MISSING_REQUIRED_CLAUSE_FACT,
                ProjectAggregateGroupedClauseReadinessReason.CONFLICTING_CLAUSE_FACTS,
            }:
                raise ValueError("Blocked clause readiness reason mismatch")
            return
        raise ValueError("Concrete finalization has unsupported readiness status")


@dataclass(frozen=True, slots=True)
class _OutputTarget:
    item: SelectItem
    field: ProjectRowField
    aggregate_fact: ProjectAnyAggregateResultFact | None


@dataclass(frozen=True, slots=True)
class _Evidence:
    group_keys: tuple[ProjectAnyGroupKeyFact, ...]
    outputs: Mapping[str, _OutputTarget]
    missing: bool
    conflicting: bool


def with_single_file_grouping_diagnostics(
    readiness: ProjectAggregateGroupedClauseReadiness,
    input_schema: ProjectRowSchema,
    let_scope_facts: ProjectRelationLetScopeFacts | None,
) -> ProjectAggregateGroupedClauseReadiness:
    """``readiness``, carrying the errors a single file reports of its relation
    when it is not ready."""

    if readiness.status is ProjectAggregateGroupedClauseReadinessStatus.CONCRETE:
        return readiness
    diagnostics = _single_file_grouping_diagnostics(
        readiness.definition, input_schema, let_scope_facts
    )
    return replace(readiness, diagnostics=diagnostics) if diagnostics else readiness


def _single_file_grouping_diagnostics(
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    let_scope_facts: ProjectRelationLetScopeFacts | None,
) -> tuple[Diagnostic, ...]:
    """The errors a single file reports of a relation's aggregate calls and
    projection (PIE-S2311, PIE-S2312, PIE-S2314, PIE-S2315, PIE-S2104 and
    others), its grouping (PIE-S2318, PIE-S2319), its grouped ORDER BY
    (PIE-S2321), its `having` (PIE-S2323 to PIE-S2327) and its LIMIT
    (PIE-S2307), checked over the relation's input row as a single file
    checks them: also an unknown field (PIE-S2102) of an aggregate
    projection or a GROUP BY key and an aggregate's argument count
    (PIE-S2309), but no error of a projection without an aggregate, which
    the project types itself. A relation over a row of unknown type gets
    none. A `let:` name is read as its value, as a single file reads it, as
    an aggregate's argument or outside one. One that reads a nested relation
    field, a relation, a captured field, a query parameter or `any(...)` in
    those positions, also through a `let:` name, or a `let:` name as the
    whole argument of `min` or `max`, unless its known type is one they
    refuse, or that selects or projects a `let:` name under GROUP BY that a
    single file refuses (its PIE-S2329, or PIE-S2102 with a GROUP BY hint),
    which a project checks otherwise, gets only its generators' errors
    (`_generator_errors`) and the refusals of its `count_distinct(a, b, ...)`,
    `first` and `last` calls (`_call_argument_errors`)."""

    if input_schema.is_unknown:
        return ()
    schema = project_row_schema_to_semantic_row_schema(input_schema)
    lets = admitted_let_expressions(let_scope_facts, definition, schema)
    # As in a single file, a `let:` name as an aggregate's direct argument is
    # no unknown field: its binding's own error, or the PIE-S2329 that refused
    # it, stands alone.
    bound = (
        set()
        if definition.let_clause is None
        else {binding.name for binding in definition.let_clause.bindings}
    )
    # A read of a nested relation field reports its own PIE-S2805.
    nested = {
        name
        for name, row_field in input_schema.fields.items()
        if is_nested_relation_field(row_field)
    }
    # Each expression with whether it is in a `quantile` fraction, which is
    # never read: a `let` name there is the single file's PIE-S2104 at it;
    # and whether it is the whole argument of `min` or `max`, where a project
    # also admits a `let` name that a single file refuses.
    roots: list[tuple[Expression, bool, bool]] = [
        (item.expression, False, False) for item in definition.select_items
    ]
    if definition.group_by_clause is not None:
        roots.extend(
            (item.key, False, False) for item in definition.group_by_clause.items
        )
    # An admitted nested GROUP BY key, and a SELECT item naming it, is no
    # error (D73.05): the relation's other grouping errors are still checked.
    keyed = definition.group_by_clause is not None and any(
        admits_nested_key(item.key, definition, relation_let=False)
        for item in definition.group_by_clause.items
    )
    admitted = {
        id(root)
        for root, _, _ in roots
        if keyed
        and (
            (type(root) is NameExpr and root.name in nested)
            or (type(root) is DottedNameExpr and root.parts[-1] in nested)
        )
        and is_nested_group_key(root, definition)
    }
    if definition.order_by_clause is not None:
        roots.extend(
            (item.expression, False, False) for item in definition.order_by_clause.items
        )
    if definition.satisfying_clause is not None:
        roots.append((definition.satisfying_clause.expression, False, False))
    otherwise = False
    read: set[str] = set()
    while roots:
        node, in_fraction, wide = roots.pop()
        if (
            type(node) is CallExpr
            and semantic_aggregate_call_name(node) in FLOAT_STATISTIC_AGGREGATE_NAMES
            and node.arguments
            and type(node.arguments[0]) is NameExpr
            and node.arguments[0].name in lets
        ):
            # A Float statistic (`stddev`, `variance`, `pvariance`, `pstdev`,
            # `median`, `quantile`) takes no `let` name in a project either:
            # the single file's PIE-S2315 of that direct argument is its error.
            continue
        if id(node) in admitted:
            continue
        if (
            type(node) is NameExpr
            and node.name in lets
            and not in_fraction
            and not wide
        ):
            # As in a single file, a `let:` name is checked as its value reads.
            if node.name not in read:
                read.add(node.name)
                roots.append((lets[node.name], False, False))
            continue
        if (
            (
                type(node) is NameExpr
                and (node.name in nested or (wide and node.name in lets))
            )
            or (type(node) is DottedNameExpr and node.parts[-1] in nested)
            or type(node)
            in {
                ast.AnyExpr,
                ast.CapturedFieldExpr,
                ast.CollectRelationExpr,
                ast.RelationExistsExpr,
                ast.RelationMembershipExpr,
                ast.RelationScalarExpr,
                ast.ParameterRefExpr,
            }
        ):
            otherwise = True
            break
        fraction = (
            node.arguments[1]
            if type(node) is CallExpr
            and semantic_aggregate_call_name(node) == "quantile"
            and len(node.arguments) == 2
            else None
        )
        extremum = type(node) is CallExpr and semantic_aggregate_call_name(node) in {
            MIN_AGGREGATE_NAME,
            MAX_AGGREGATE_NAME,
        }
        # A `let` name of a known type that `min` and `max` refuse (`Text`,
        # `Bool`, `UUID`, an enum) is read as a single file reads it: its
        # PIE-S2314 at the call.
        argument = (
            node.arguments[0]
            if extremum and type(node) is CallExpr and len(node.arguments) == 1
            else None
        )
        if (
            type(argument) is NameExpr
            and argument.name in lets
            and let_scope_facts is not None
            and (known := let_scope_facts.binding_value_types.get(argument.name))
            is not None
            and known.kind is ValueTypeKind.KNOWN
            and not is_supported_extrema_argument(known)
        ):
            extremum = False
        # Inside an aggregate's expression argument a `let` name is read as
        # its value, as in a single file (`sum(d + 1)`, `min(d + 1)`).
        roots.extend(
            (
                child,
                in_fraction or child is fraction,
                wide or (extremum and type(child) is NameExpr),
            )
            for child in child_expressions(node)
        )
    qualifier = (
        definition.from_clause.binding_name or definition.from_clause.source_name
    )

    def checked_otherwise() -> tuple[Diagnostic, ...]:
        return tuple(
            sorted(
                (
                    *_generator_errors(
                        definition, schema, let_scope_facts, qualifier, refused=set()
                    ),
                    *_call_argument_errors(
                        definition, schema, let_scope_facts, qualifier
                    ),
                ),
                key=_order_key,
            )
        )

    if otherwise:
        return checked_otherwise()
    types: dict[Expression, ValueType] = (
        {} if let_scope_facts is None else dict(let_scope_facts.expression_value_types)
    )
    typed: list[Diagnostic] = []
    for item in definition.select_items:
        found: list[Diagnostic] = []
        if not is_semantic_aggregate_call(item.expression):
            for leaf in aggregate_composition_leaves(item.expression) or ():
                if is_semantic_aggregate_call(leaf):
                    _infer(
                        leaf,
                        schema,
                        types,
                        found,
                        report_unknown_name=True,
                        field_qualifier=qualifier,
                        allow_aggregate_projection=True,
                        bare_value_types=None
                        if let_scope_facts is None
                        else let_scope_facts.binding_value_types,
                        bare_value_expressions=lets,
                        suppressed_unknown_names=bound,
                    )
        infer_row_expression(
            item.expression,
            schema,
            types,
            found,
            report_unknown_name=True,
            field_qualifier=qualifier,
            bare_value_types=None
            if let_scope_facts is None
            else let_scope_facts.binding_value_types,
            bare_value_expressions=lets,
            suppressed_unknown_names=bound,
        )
        # Only an aggregate projection's own typing is the relation's
        # grouping error; any other read is checked where it is projected.
        if contains_semantic_aggregate(item.expression):
            typed.extend(found)
    output_schema, projected = relation_schemas._project_schema(
        definition,
        schema,
        mode=CheckMode.STRICT,
        expression_value_types=types,
        relation_let_expressions={definition: lets},
        type_expansions={},
        reported_errors=frozenset(typed),
        order_output_ports=True,
    )
    # A projection without an aggregate whose `let:` name read a single file
    # refuses (PIE-S2102 with a GROUP BY hint) and a project admits.
    plain_lets: set[tuple[str | None, int, int]] = set()
    pending = [
        item.expression
        for item in definition.select_items
        if not contains_semantic_aggregate(item.expression)
    ]
    while pending:
        node = pending.pop()
        pending.extend(child_expressions(node))
        if type(node) is NameExpr and node.name in lets:
            plain_lets.add(_span_key(node))
    if any(
        item.code == "PIE-S2102"
        and item.location is not None
        and (item.location.path, item.location.line, item.location.column) in plain_lets
        for item in projected
    ):
        return checked_otherwise()
    having: list[Diagnostic] = []
    if definition.satisfying_clause is not None:
        _, having = semantic_satisfying.check_satisfying_clauses(
            Script(span=definition.span, definitions=(definition,)),
            from_resolutions={},
            source_row_schemas={},
            relation_row_schemas={definition: output_schema},
            relation_let_expressions={definition: lets},
            relation_let_value_types={}
            if let_scope_facts is None
            else {definition: let_scope_facts.value_types},
            joined_inputs={definition: schema},
            projection_value_types=types,
        )
    # The project's window stage, which this check does not run, types a
    # selected window result; a single file orders by one under GROUP BY.
    window_outputs = {
        item.alias
        for item in definition.select_items
        if type(item.expression) is ast.WindowExpr
    }
    window_keys = {
        _span_key(item.expression)
        for item in (
            ()
            if definition.order_by_clause is None
            else definition.order_by_clause.items
        )
        if type(item.expression) is NameExpr and item.expression.name in window_outputs
    }
    # The projections without an aggregate, whose other errors the project
    # reports where it types them.
    plain = tuple(
        item.span
        for item in definition.select_items
        if not contains_semantic_aggregate(item.expression)
    )
    limits = check_relation_limits(
        Script(span=definition.span, definitions=(definition,))
    )

    # Of an aggregate projection's own typing, a single file reports its
    # grouping errors and an unknown field, and no other error.
    def kept(diagnostic: Diagnostic) -> bool:
        return (
            diagnostic.severity is Severity.ERROR
            and (
                diagnostic.code in _GROUPING_CODES
                or diagnostic in limits
                or (diagnostic in having and diagnostic.code in _HAVING_CODES)
                or (
                    diagnostic in projected
                    and not (
                        diagnostic.location is not None
                        and any(_within(diagnostic.location, span) for span in plain)
                    )
                )
            )
            and not (
                diagnostic.code == "PIE-S2321"
                and diagnostic.location is not None
                and (
                    diagnostic.location.path,
                    diagnostic.location.line,
                    diagnostic.location.column,
                )
                in window_keys
            )
        )

    first = [item for item in (*typed, *projected) if kept(item)]
    tested = [
        item
        for item in _generator_errors(
            definition,
            schema,
            let_scope_facts,
            qualifier,
            refused={
                (item.location.path, item.location.line, item.location.column)
                for item in first
                if item.location is not None
            },
        )
        if item not in first
    ]
    # The relation's errors in the single file's order.
    retained = tuple(
        sorted(
            (
                *first,
                *(
                    item
                    for item in typed
                    if item.code == "PIE-S2102" and item not in tested
                ),
                *tested,
                *(item for item in (*having, *limits) if kept(item)),
            ),
            key=_order_key,
        )
    )
    # A single file names the type an aggregate's field argument is declared
    # with, a type alias included, where the project row holds the type that
    # the alias expands to.
    declared: dict[tuple[str | None, int, int], tuple[str, str]] = {}
    nodes: list[Expression] = [item.expression for item in definition.select_items]
    while nodes:
        node = nodes.pop()
        nodes.extend(child_expressions(node))
        if type(node) is not CallExpr or len(node.arguments) != 1:
            continue
        argument = node.arguments[0]
        name = (
            argument.name
            if type(argument) is NameExpr
            else argument.parts[-1]
            if type(argument) is ast.DottedNameExpr and len(argument.parts) == 2
            else None
        )
        field = None if name is None else input_schema.fields.get(name)
        if field is not None and field.field_def is not None:
            written = field.field_def.type_expr.name
            if written != field.resolved_type.name:
                declared[_span_key(node)] = (field.resolved_type.name, written)
    return tuple(_declared_type_name(item, declared) for item in retained)


def _declared_type_name(
    diagnostic: Diagnostic,
    declared: Mapping[tuple[str | None, int, int], tuple[str, str]],
) -> Diagnostic:
    location = diagnostic.location
    if diagnostic.code != "PIE-S2314" or location is None:
        return diagnostic
    pair = declared.get((location.path, location.line, location.column))
    if pair is None or not diagnostic.message.endswith(f"got {pair[0]}"):
        return diagnostic
    return replace(
        diagnostic,
        message=diagnostic.message.removesuffix(f"got {pair[0]}") + f"got {pair[1]}",
    )


def _span_key(node: Expression) -> tuple[str | None, int, int]:
    return (node.span.path, node.span.line, node.span.column)


def _generator_errors(
    definition: _DerivedRelation,
    schema: RowSchema,
    let_scope_facts: ProjectRelationLetScopeFacts | None,
    qualifier: str | None,
    *,
    refused: set[tuple[str | None, int, int]],
) -> list[Diagnostic]:
    """The errors a single file reports of each generator call in a SELECT
    item, but a call at a position in ``refused``: a call projected by
    itself reports its own (PIE-S2314 at the call) if it has one, and
    otherwise each error in its test, such as an operator's PIE-S2105 or a
    test that is no Bool (PIE-S2202). Only this check types a generator's
    test, and a call reads nothing but its members' fields, so it is checked
    by itself, whatever else the relation reads."""

    lets = {} if let_scope_facts is None else dict(let_scope_facts.binding_expressions)
    found: list[Diagnostic] = []
    for item in definition.select_items:
        pending = [item.expression]
        while pending:
            node = pending.pop()
            pending.extend(child_expressions(node))
            tests = tuple(
                argument.condition
                for argument in (node.arguments if type(node) is CallExpr else ())
                if type(argument) is ast.GeneratorExpr
                and argument.condition is not None
            )
            if not tests or _span_key(node) in refused:
                continue
            types: dict[Expression, ValueType] = (
                {}
                if let_scope_facts is None
                else dict(let_scope_facts.expression_value_types)
            )
            typed: list[Diagnostic] = []
            infer_row_expression(
                node,
                schema,
                types,
                typed,
                report_unknown_name=True,
                field_qualifier=qualifier,
                bare_value_types=None
                if let_scope_facts is None
                else let_scope_facts.value_types,
                bare_value_expressions=lets,
            )
            own = (
                semantic_group_by._aggregate_output_field(
                    item,
                    definition=definition,
                    input_schema=schema,
                    output_name=item.alias,
                    expression_value_types=types,
                    let_expansions=lets,
                    type_expansions={},
                    let_extrema=False,
                )[1]
                if node is item.expression
                else []
            )
            found.extend(
                own
                or (
                    diagnostic
                    for diagnostic in typed
                    if diagnostic.severity is Severity.ERROR
                    and diagnostic.code not in _GROUPING_CODES
                    and diagnostic.location is not None
                    and any(_within(diagnostic.location, test.span) for test in tests)
                )
            )
    return found


def _call_argument_errors(
    definition: _DerivedRelation,
    schema: RowSchema,
    let_scope_facts: ProjectRelationLetScopeFacts | None,
    qualifier: str | None,
) -> list[Diagnostic]:
    """The refusal a single file reports of each call in a SELECT item that
    reads nothing but its arguments, each `let:` name in it read as its
    value: a `count_distinct(a, b, ...)` (`count_distinct_tuple_checked`:
    PIE-S2315, PIE-S2104, PIE-S2314 at the argument) and a `first` or `last`
    item (its own typing: PIE-S2315 or PIE-S2314 of its value, PIE-S2104
    without an `order by`; its order proof runs later, in
    `ordered_value_facts`). Such a call is checked by itself, whatever else
    the relation reads."""

    lets = admitted_let_expressions(let_scope_facts, definition, schema)
    found: list[Diagnostic] = []
    for item in definition.select_items:
        pending = [item.expression]
        while pending:
            node = pending.pop()
            pending.extend(child_expressions(node))
            ordered = (
                node is item.expression
                and semantic_aggregate_call_name(node) in ORDERED_VALUE_AGGREGATE_NAMES
            )
            if not ordered and not is_count_distinct_tuple(node):
                continue
            assert type(node) is CallExpr
            value = node.arguments[0] if ordered and node.arguments else None
            types: dict[Expression, ValueType] = (
                {}
                if let_scope_facts is None
                else dict(let_scope_facts.expression_value_types)
            )
            infer_row_expression(
                node,
                schema,
                types,
                [],
                report_unknown_name=True,
                field_qualifier=qualifier,
                bare_value_types=None
                if let_scope_facts is None
                # A `let:` name as the value is typed as a single file types it.
                else let_scope_facts.binding_value_types
                if type(value) is NameExpr and value.name in lets
                else let_scope_facts.value_types,
                bare_value_expressions=lets,
            )
            found.extend(
                semantic_group_by._aggregate_output_field(
                    item,
                    definition=definition,
                    input_schema=schema,
                    output_name=item.alias,
                    expression_value_types=types,
                    let_expansions=lets,
                    type_expansions={},
                    let_extrema=False,
                )[1]
                if ordered
                else semantic_group_by.count_distinct_tuple_checked(
                    node,
                    value_types=types,
                    type_expansions={},
                    let_expansions=lets,
                    unknown_row=False,
                )[1]
            )
    return found


def _order_key(diagnostic: Diagnostic) -> tuple[int, int, str]:
    """A single file's order of one relation's diagnostics."""

    location = diagnostic.location
    if location is None:
        return (0, 0, diagnostic.code)
    return (location.line, location.column, diagnostic.code)


# The single-file codes of an aggregate call or projection, a grouping (a
# grouped output without an aggregate included), a grouped ORDER BY and a
# `having` predicate.
_GROUPING_CODES = frozenset(
    {
        "PIE-S2104",
        "PIE-S2310",
        "PIE-S2311",
        "PIE-S2312",
        "PIE-S2313",
        "PIE-S2314",
        "PIE-S2315",
        "PIE-S2318",
        "PIE-S2319",
        "PIE-S2320",
        "PIE-S2321",
        "PIE-S2323",
        "PIE-S2324",
        "PIE-S2325",
        "PIE-S2326",
        "PIE-S2327",
    }
)
# What a single file also reports of a `having` predicate: an aggregate call
# in it, an operand error and a predicate that is no Bool.
_HAVING_CODES = frozenset({"PIE-S2105", "PIE-S2202", "PIE-S2308"})


def build_project_aggregate_grouped_clause_readiness(
    *,
    definition: TableDef | QueryDef,
    input_schema: ProjectRowSchema,
    upstream_symbol: ProjectSymbol,
    fallback_path: str,
    let_scope_facts: ProjectRelationLetScopeFacts | None = None,
    let_computed_keys: bool = False,
    pretyped_arguments: Mapping[Expression, ProjectNoJoinScalarExpression]
    | None = None,
) -> ProjectAggregateGroupedClauseReadiness:
    """Build atomic private clause facts over exactly one Slice 7 finalization."""

    finalization = build_project_aggregate_grouped_schema_finalization(
        pretyped_arguments=pretyped_arguments,
        definition=definition,
        input_schema=input_schema,
        upstream_symbol=upstream_symbol,
        fallback_path=fallback_path,
        let_scope_facts=let_scope_facts,
        let_computed_keys=let_computed_keys,
    )
    if finalization.state.status is not ProjectRelationRowSchemaStatus.CONCRETE:
        return ProjectAggregateGroupedClauseReadiness(
            definition=definition,
            finalization=finalization,
            status=_readiness_status(finalization.state.status),
            reason=(
                ProjectAggregateGroupedClauseReadinessReason.SCHEMA_FINALIZATION_NON_CONCRETE
            ),
            dependency_facts=(),
            limit_present=False,
        )

    evidence = _retained_evidence(
        definition=definition,
        input_schema=input_schema,
        upstream_symbol=upstream_symbol,
        fallback_path=fallback_path,
        finalization=finalization,
        let_scope_facts=let_scope_facts,
        let_computed_keys=let_computed_keys,
    )
    if evidence.missing:
        return _failed_readiness(
            definition,
            finalization,
            ProjectAggregateGroupedClauseReadinessStatus.BLOCKED,
            ProjectAggregateGroupedClauseReadinessReason.MISSING_REQUIRED_CLAUSE_FACT,
        )
    if evidence.conflicting:
        return _failed_readiness(
            definition,
            finalization,
            ProjectAggregateGroupedClauseReadinessStatus.BLOCKED,
            ProjectAggregateGroupedClauseReadinessReason.CONFLICTING_CLAUSE_FACTS,
        )

    satisfying: SatisfyingResultPredicateInfo | None = None
    satisfying_facts: tuple[ProjectRelationClauseDependencyFact, ...] = ()
    satisfying_status: ProjectAggregateGroupedClauseReadinessStatus | None = None
    satisfying_reason: ProjectAggregateGroupedClauseReadinessReason | None = None
    if definition.satisfying_clause is not None:
        satisfying_facts, satisfying_status, satisfying_reason, satisfying = (
            _satisfying_facts(
                definition=definition,
                input_schema=input_schema,
                upstream_symbol=upstream_symbol,
                finalization=finalization,
                outputs=evidence.outputs,
                let_scope_facts=let_scope_facts,
            )
        )

    order_facts: tuple[ProjectRelationClauseDependencyFact, ...] = ()
    order_status: ProjectAggregateGroupedClauseReadinessStatus | None = None
    order_reason: ProjectAggregateGroupedClauseReadinessReason | None = None
    if definition.group_by_clause is not None:
        order_facts, order_status, order_reason = _grouped_order_facts(
            definition=definition,
            input_schema=input_schema,
            group_keys=evidence.group_keys,
            outputs=evidence.outputs,
            let_scope_facts=let_scope_facts,
        )

    internal_reasons = (satisfying_reason, order_reason)
    if (
        ProjectAggregateGroupedClauseReadinessReason.MISSING_REQUIRED_CLAUSE_FACT
        in internal_reasons
    ):
        return _failed_readiness(
            definition,
            finalization,
            ProjectAggregateGroupedClauseReadinessStatus.BLOCKED,
            ProjectAggregateGroupedClauseReadinessReason.MISSING_REQUIRED_CLAUSE_FACT,
        )
    if ProjectAggregateGroupedClauseReadinessReason.CONFLICTING_CLAUSE_FACTS in (
        internal_reasons
    ):
        return _failed_readiness(
            definition,
            finalization,
            ProjectAggregateGroupedClauseReadinessStatus.BLOCKED,
            ProjectAggregateGroupedClauseReadinessReason.CONFLICTING_CLAUSE_FACTS,
        )

    facts = [
        ProjectRelationClauseDependencyFact(
            kind=ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT,
            source_occurrence=fact.item,
            target_occurrence=fact,
            target_field=fact.key_field,
            aggregate_result_fact=None,
        )
        for fact in evidence.group_keys
    ]

    if definition.satisfying_clause is not None:
        if satisfying_reason is not None:
            assert satisfying_status is not None
            return _failed_readiness(
                definition,
                finalization,
                satisfying_status,
                satisfying_reason,
            )
        facts.extend(satisfying_facts)

    if definition.group_by_clause is None:
        order_reason = _no_group_order_reason(
            definition=definition,
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            let_scope_facts=let_scope_facts,
        )
        if order_reason is not None:
            status = (
                ProjectAggregateGroupedClauseReadinessStatus.DEFERRED
                if order_reason
                is ProjectAggregateGroupedClauseReadinessReason.UNSUPPORTED_CLAUSE_FAMILY
                else ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN
            )
            return _failed_readiness(
                definition,
                finalization,
                status,
                order_reason,
            )
    else:
        if order_reason is not None:
            assert order_status is not None
            return _failed_readiness(
                definition,
                finalization,
                order_status,
                order_reason,
            )
        facts.extend(order_facts)

    if not _valid_limit(definition):
        return _failed_readiness(
            definition,
            finalization,
            ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN,
            ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_EXPRESSION,
        )

    return ProjectAggregateGroupedClauseReadiness(
        definition=definition,
        finalization=finalization,
        status=ProjectAggregateGroupedClauseReadinessStatus.CONCRETE,
        reason=ProjectAggregateGroupedClauseReadinessReason.CLAUSES_READY,
        dependency_facts=_dedupe_facts(facts),
        limit_present=definition.limit_clause is not None,
        _construction=(tuple(facts), satisfying),
    )


def _retained_evidence(
    *,
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    upstream_symbol: ProjectSymbol,
    fallback_path: str,
    finalization: ProjectAggregateGroupedSchemaFinalization,
    let_scope_facts: ProjectRelationLetScopeFacts | None = None,
    let_computed_keys: bool = False,
) -> _Evidence:
    missing = False
    conflicting = False
    group_keys: tuple[ProjectAnyGroupKeyFact, ...] = ()
    if definition.group_by_clause is not None:
        if let_scope_facts is None:
            group_facts = build_project_group_key_schema_facts(
                definition=definition,
                input_schema=input_schema,
                upstream_symbol=upstream_symbol,
                fallback_path=fallback_path,
            )
        else:
            group_attempt = _build_project_group_key_schema_attempt(
                definition=definition,
                input_schema=input_schema,
                upstream_symbol=upstream_symbol,
                fallback_path=fallback_path,
                let_scope_facts=let_scope_facts,
                let_computed_keys=let_computed_keys,
            )
            group_facts = (
                group_attempt.facts
                if isinstance(group_attempt.facts, ProjectGroupKeySchemaFacts)
                else None
            )
        if group_facts is None:
            missing = True
        elif not isinstance(group_facts, ProjectGroupKeySchemaFacts):
            conflicting = True
        else:
            group_keys = tuple(
                (_finalized_computed_key(fact, finalization) or fact)
                if isinstance(fact, ProjectComputedGroupKeyFact)
                else fact
                for fact in group_facts.group_keys
            )
            expected_items = tuple(definition.group_by_clause.items)
            if len(group_keys) < len(expected_items):
                missing = True
            elif len(group_keys) > len(expected_items):
                conflicting = True
            for index, fact in enumerate(group_keys[: len(expected_items)]):
                item = expected_items[index]
                if fact.item is not item:
                    conflicting = True
                if isinstance(fact, ProjectComputedGroupKeyFact):
                    assert let_scope_facts is not None
                    finalized = _finalized_computed_key(fact, finalization)
                    if finalized is not fact or not any(
                        fact.binding is binding for binding in let_scope_facts.bindings
                    ):
                        conflicting = True
                    continue
                retained = input_schema.fields.get(fact.field_identity)
                if retained is None:
                    missing = True
                elif fact.input_field is not retained:
                    conflicting = True

    outputs, output_missing, output_conflicting = _output_targets(
        definition,
        finalization,
    )
    return _Evidence(
        group_keys=group_keys,
        outputs=outputs,
        missing=missing or output_missing,
        conflicting=conflicting or output_conflicting,
    )


def _finalized_computed_key(
    fact: ProjectComputedGroupKeyFact,
    finalization: ProjectAggregateGroupedSchemaFinalization,
) -> ProjectComputedGroupKeyFact | None:
    """The finalized determinant object an equal re-derivation names, if any."""

    candidate = finalization.candidate
    matches = (
        ()
        if not isinstance(candidate, ProjectGroupedSchemaFacts)
        else tuple(
            key
            for key in candidate.group_keys
            if isinstance(key, ProjectComputedGroupKeyFact) and key.item is fact.item
        )
    )
    return matches[0] if len(matches) == 1 and matches[0] == fact else None


def _output_targets(
    definition: _DerivedRelation,
    finalization: ProjectAggregateGroupedSchemaFinalization,
) -> tuple[dict[str, _OutputTarget], bool, bool]:
    schema = finalization.state.schema
    if schema is None:
        return {}, True, False

    outputs: dict[str, _OutputTarget] = {}
    missing = False
    conflicting = False
    expected_names: list[str] = []
    for item in definition.select_items:
        if type(item.expression) is WindowExpr:
            continue
        output_name = _projection_output_name(item)
        if output_name is None:
            missing = True
            continue
        expected_names.append(output_name)
        if output_name in outputs:
            conflicting = True
            continue
        field = schema.fields.get(output_name)
        if field is None:
            missing = True
            continue
        aggregate_fact = finalization.aggregate_result_facts.get(output_name)
        if field.result_role is ProjectRowResultRole.GROUP_KEY:
            if aggregate_fact is not None:
                conflicting = True
        elif field.result_role is ProjectRowResultRole.AGGREGATE_RESULT:
            if aggregate_fact is None:
                missing = True
            elif aggregate_fact.output_name != output_name:
                conflicting = True
        else:
            conflicting = True
        outputs[output_name] = _OutputTarget(
            item=item,
            field=field,
            aggregate_fact=aggregate_fact,
        )

    if tuple(schema.fields) != tuple(expected_names):
        schema_names = tuple(schema.fields)
        if any(name not in schema.fields for name in expected_names):
            missing = True
        if any(name not in expected_names for name in schema_names) or (
            len(schema_names) != len(expected_names)
        ):
            conflicting = True
        if set(schema_names) == set(expected_names):
            conflicting = True
    aggregate_names = tuple(
        name
        for name in expected_names
        if (target := outputs.get(name)) is not None
        and target.field.result_role is ProjectRowResultRole.AGGREGATE_RESULT
    )
    if tuple(finalization.aggregate_result_facts) != aggregate_names:
        if any(
            name not in finalization.aggregate_result_facts for name in aggregate_names
        ):
            missing = True
        if set(finalization.aggregate_result_facts) != set(aggregate_names):
            conflicting = True
        elif tuple(finalization.aggregate_result_facts) != aggregate_names:
            conflicting = True
    return outputs, missing, conflicting


def _satisfying_facts(
    *,
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    upstream_symbol: ProjectSymbol,
    finalization: ProjectAggregateGroupedSchemaFinalization,
    outputs: Mapping[str, _OutputTarget],
    let_scope_facts: ProjectRelationLetScopeFacts | None = None,
) -> tuple[
    tuple[ProjectRelationClauseDependencyFact, ...],
    ProjectAggregateGroupedClauseReadinessStatus | None,
    ProjectAggregateGroupedClauseReadinessReason | None,
    SatisfyingResultPredicateInfo | None,
]:
    if definition.group_by_clause is None:
        return (
            (),
            ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN,
            ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_EXPRESSION,
            None,
        )
    output_schema = finalization.state.schema
    assert output_schema is not None
    semantic_input = project_row_schema_to_semantic_row_schema(input_schema)
    semantic_output = project_row_schema_to_semantic_row_schema(output_schema)
    upstream_definition = upstream_symbol.definition
    if not isinstance(upstream_definition, (SourceDef, TableDef, QueryDef)):
        return (
            (),
            ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN,
            ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY,
            None,
        )

    source_row_schemas: dict[SourceDef, RowSchema] = {}
    if isinstance(upstream_definition, SourceDef):
        source_row_schemas[upstream_definition] = semantic_input
    relation_row_schemas: dict[_DerivedRelation, RowSchema] = {
        definition: semantic_output
    }
    if isinstance(upstream_definition, (TableDef, QueryDef)):
        relation_row_schemas[upstream_definition] = semantic_input
    let_expressions = (
        let_scope_facts.binding_expressions
        if let_scope_facts is not None
        else admitted_relation_let_expressions(definition, semantic_input)
    )
    projection_types: dict[Expression, ValueType] = {}
    for analysis in finalization.analyses:
        projection_types.update(analysis.argument_value_types)
        projection_types[analysis.call] = analysis.result_value_type
    for fact in finalization.aggregate_result_facts.values():
        if isinstance(fact, ProjectAggregateCompositionResultFact):
            projection_types.update(fact.expression_value_types)
    result_predicates, diagnostics = check_satisfying_clauses(
        Script(
            span=definition.span,
            definitions=(definition,),
        ),
        from_resolutions={definition.from_clause: upstream_definition},
        source_row_schemas=source_row_schemas,
        relation_row_schemas=relation_row_schemas,
        projection_value_types=projection_types,
        relation_let_expressions={definition: let_expressions},
        relation_let_value_types=(
            None
            if let_scope_facts is None
            else {definition: let_scope_facts.value_types}
        ),
    )
    if diagnostics:
        codes = {diagnostic.code for diagnostic in diagnostics}
        if "PIE-S2324" in codes:
            reason = ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY
        elif codes & {"PIE-S2325", "PIE-S2326"}:
            reason = ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_OUTPUT_REFERENCE
        else:
            reason = (
                ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_EXPRESSION
            )
        return ((), ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN, reason, None)
    if definition not in result_predicates:
        return (
            (),
            ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN,
            ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_EXPRESSION,
            None,
        )

    assert definition.satisfying_clause is not None
    facts: list[ProjectRelationClauseDependencyFact] = []
    missing = False
    conflicting = False
    for occurrence in _satisfying_dependency_occurrences(
        definition.satisfying_clause.expression
    ):
        target = (
            outputs.get(occurrence.name)
            if isinstance(occurrence, NameExpr)
            else _matching_aggregate_output(
                occurrence,
                outputs=outputs,
                let_expressions=let_expressions,
            )
        )
        if target is None:
            missing = True
            continue
        if target.item is not _exact_select_item(definition, target.item):
            conflicting = True
            continue
        facts.append(
            ProjectRelationClauseDependencyFact(
                kind=ProjectRelationClauseDependencyKind.SATISFYING_OUTPUT,
                source_occurrence=occurrence,
                target_occurrence=target.item,
                target_field=target.field,
                aggregate_result_fact=target.aggregate_fact,
            )
        )
    if missing:
        return (
            (),
            ProjectAggregateGroupedClauseReadinessStatus.BLOCKED,
            ProjectAggregateGroupedClauseReadinessReason.MISSING_REQUIRED_CLAUSE_FACT,
            None,
        )
    if conflicting:
        return (
            (),
            ProjectAggregateGroupedClauseReadinessStatus.BLOCKED,
            ProjectAggregateGroupedClauseReadinessReason.CONFLICTING_CLAUSE_FACTS,
            None,
        )
    return (tuple(facts), None, None, result_predicates[definition])


def _satisfying_dependency_occurrences(
    expression: Expression,
) -> tuple[NameExpr | CallExpr, ...]:
    if type(expression) not in _KNOWN_EXPRESSIONS:
        raise ValueError(
            f"Unsupported satisfying expression: {type(expression).__name__}"
        )
    if isinstance(expression, NameExpr):
        return (expression,)
    if isinstance(expression, (LiteralExpr, ParameterRefExpr)):
        return ()
    if isinstance(expression, CallExpr):
        return (expression,)
    if isinstance(expression, ComparisonExpr):
        return (
            *_satisfying_dependency_occurrences(expression.left),
            *_satisfying_dependency_occurrences(expression.right),
        )
    if isinstance(expression, BinaryExpr) and expression.operator in {"and", "or"}:
        return (
            *_satisfying_dependency_occurrences(expression.left),
            *_satisfying_dependency_occurrences(expression.right),
        )
    return ()


def _matching_aggregate_output(
    expression: CallExpr,
    *,
    outputs: Mapping[str, _OutputTarget],
    let_expressions: Mapping[str, Expression],
) -> _OutputTarget | None:
    function_name = semantic_aggregate_call_name(expression)
    if function_name is None or len(expression.arguments) != 1:
        return None
    argument = expression.arguments[0]
    if not aggregate_argument_can_use_let_scope(
        function_name,
        argument,
        let_expressions,
    ):
        return None
    effective_argument = effective_semantic_aggregate_argument_expression(
        function_name,
        argument,
        let_expansions=let_expressions,
    )
    for target in outputs.values():
        selected_expression = target.item.expression
        if not isinstance(selected_expression, CallExpr):
            continue
        if semantic_aggregate_call_name(selected_expression) != function_name:
            continue
        if len(selected_expression.arguments) != 1:
            continue
        selected_argument = effective_semantic_aggregate_argument_expression(
            function_name,
            selected_expression.arguments[0],
            let_expansions=let_expressions,
        )
        if selected_argument == effective_argument:
            return target
    return None


def _grouped_order_facts(
    *,
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    group_keys: tuple[ProjectAnyGroupKeyFact, ...],
    outputs: Mapping[str, _OutputTarget],
    let_scope_facts: ProjectRelationLetScopeFacts | None = None,
) -> tuple[
    tuple[ProjectRelationClauseDependencyFact, ...],
    ProjectAggregateGroupedClauseReadinessStatus | None,
    ProjectAggregateGroupedClauseReadinessReason | None,
]:
    if definition.order_by_clause is None:
        return (), None, None
    semantic_input = project_row_schema_to_semantic_row_schema(input_schema)
    let_expressions = (
        let_scope_facts.binding_expressions
        if let_scope_facts is not None
        else admitted_relation_let_expressions(definition, semantic_input)
    )
    group_identities = {fact.field_identity for fact in group_keys}
    selected_group_targets: dict[str, _OutputTarget] = {}
    for target in outputs.values():
        if target.field.result_role is not ProjectRowResultRole.GROUP_KEY:
            continue
        selected = target.item.expression
        # A selected `let` name that renames a key's field selects that key.
        identity = _direct_field_identity(
            definition,
            (
                _effective_field_let_expression(
                    selected, let_expressions=let_expressions, seen=frozenset()
                )
                if type(selected) is NameExpr
                else None
            )
            or selected,
            input_schema,
        )
        if identity is not None and identity in group_identities:
            selected_group_targets.setdefault(identity, target)

    tentative: list[ProjectRelationClauseDependencyFact] = []
    unavailable = False
    invalid_output = False
    invalid_expression = False
    window_output_names = _unique_window_output_names(definition)
    for item in definition.order_by_clause.items:
        expression = item.expression
        if not isinstance(expression, NameExpr):
            invalid_expression = True
            continue
        target = outputs.get(expression.name)
        if target is None and expression.name in window_output_names:
            continue
        if target is None and expression.name in let_expressions:
            effective = _effective_field_let_expression(
                expression,
                let_expressions=let_expressions,
                seen=frozenset(),
            )
            if effective is None:
                invalid_expression = True
                continue
            identity = _direct_field_identity(
                definition,
                effective,
                input_schema,
            )
            if identity is None:
                invalid_expression = True
                continue
            selected_target = selected_group_targets.get(identity)
            if selected_target is not None:
                target = selected_target
            else:
                invalid_output = True
                continue
        if target is None:
            if expression.name in input_schema.fields:
                invalid_output = True
            else:
                unavailable = True
            continue
        tentative.append(
            ProjectRelationClauseDependencyFact(
                kind=ProjectRelationClauseDependencyKind.GROUPED_ORDER_OUTPUT,
                source_occurrence=item,
                target_occurrence=target.item,
                target_field=target.field,
                aggregate_result_fact=target.aggregate_fact,
            )
        )

    if unavailable:
        reason = (
            ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY
        )
    elif invalid_output:
        reason = (
            ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_OUTPUT_REFERENCE
        )
    elif invalid_expression:
        reason = ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_EXPRESSION
    else:
        return tuple(tentative), None, None
    return (), ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN, reason


def _no_group_order_reason(
    *,
    definition: _DerivedRelation,
    input_schema: ProjectRowSchema,
    upstream_symbol: ProjectSymbol,
    let_scope_facts: ProjectRelationLetScopeFacts | None = None,
) -> ProjectAggregateGroupedClauseReadinessReason | None:
    if definition.order_by_clause is None:
        return None
    upstream_definition = upstream_symbol.definition
    if not isinstance(upstream_definition, (SourceDef, TableDef, QueryDef)):
        return (
            ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY
        )
    let_facts = let_scope_facts
    if let_facts is None:
        let_facts = build_project_relation_let_scope_facts(
            definition=definition,
            input_schema=input_schema,
            upstream_definition=upstream_definition,
        )
    if let_facts.status not in {
        ProjectLetScopeFactsStatus.ABSENT,
        ProjectLetScopeFactsStatus.CONCRETE,
    }:
        return (
            ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY
        )

    semantic_input = project_row_schema_to_semantic_row_schema(input_schema)
    unavailable = False
    invalid = False
    value_types: dict[Expression, ValueType] = {}
    let_values = checked_let_values(let_facts, let_facts.binding_expressions)
    for item in definition.order_by_clause.items:
        if contains_semantic_aggregate(item.expression):
            invalid = True
            continue
        diagnostics: list[Diagnostic] = []
        infer_row_expression(
            item.expression,
            semantic_input,
            value_types,
            diagnostics,
            report_unknown_name=True,
            field_qualifier=definition.from_clause.binding_name
            or definition.from_clause.source_name,
            bare_value_types=let_facts.value_types,
            bare_value_expressions=let_values,
        )
        if any(diagnostic.code == "PIE-S2102" for diagnostic in diagnostics):
            unavailable = True
        elif diagnostics:
            invalid = True
    if unavailable:
        return (
            ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY
        )
    if invalid:
        return ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_EXPRESSION
    return ProjectAggregateGroupedClauseReadinessReason.UNSUPPORTED_CLAUSE_FAMILY


def _valid_limit(definition: _DerivedRelation) -> bool:
    clause = definition.limit_clause
    if clause is None:
        return True
    expression = clause.expression
    if not isinstance(expression, LiteralExpr):
        return False
    value = expression.value
    return type(value) is int and 0 <= value <= MAX_RELATION_LIMIT


def _projection_output_name(item: SelectItem) -> str | None:
    if item.alias is not None:
        return item.alias
    if isinstance(item.expression, NameExpr):
        return item.expression.name
    if isinstance(item.expression, DottedNameExpr):
        return item.expression.parts[-1]
    return None


def _direct_field_identity(
    definition: _DerivedRelation,
    expression: Expression,
    input_schema: ProjectRowSchema,
) -> str | None:
    if isinstance(expression, NameExpr):
        return expression.name if expression.name in input_schema.fields else None
    if isinstance(expression, DottedNameExpr):
        if (
            len(expression.parts) == 2
            and expression.parts[0]
            == (
                definition.from_clause.binding_name
                or definition.from_clause.source_name
            )
            and expression.parts[1] in input_schema.fields
        ):
            return expression.parts[1]
    return None


def _effective_field_let_expression(
    expression: NameExpr,
    *,
    let_expressions: Mapping[str, Expression],
    seen: frozenset[str],
) -> NameExpr | DottedNameExpr | None:
    if expression.name not in let_expressions:
        return expression
    if expression.name in seen:
        return None
    expanded = let_expressions[expression.name]
    if isinstance(expanded, DottedNameExpr):
        return expanded
    if isinstance(expanded, NameExpr):
        return _effective_field_let_expression(
            expanded,
            let_expressions=let_expressions,
            seen=seen | frozenset((expression.name,)),
        )
    return None


def _int_literal(expression: Expression) -> int | None:
    """An `Int` literal's value, a negative one (`-1`, a unary minus) too."""
    if type(expression) is UnaryExpr and expression.operator == "-":
        value = _int_literal(expression.operand)
        return None if value is None else -value
    if type(expression) is LiteralExpr and type(expression.value) is int:
        return expression.value
    return None


def _equality(conjunct: Expression) -> ComparisonExpr | None:
    """`a == b`, or the `a != b` of `not (a != b)`, which keeps the same rows
    under WHERE and HAVING: both are NULL where `a` or `b` is."""
    if type(conjunct) is UnaryExpr and conjunct.operator == "not":
        operand = conjunct.operand
        return (
            operand
            if type(operand) is ComparisonExpr and operand.operator == "!="
            else None
        )
    return (
        conjunct
        if type(conjunct) is ComparisonExpr and conjunct.operator == "=="
        else None
    )


def _fixing_literal(tag: str | None, expression: Expression) -> bool:
    """Whether `x == expression`, `x` a value of type `tag`, holds for one
    value of `x` at most: an `Int` literal for `Int`; a `Text` literal for
    `Text`, which every target compares under its binary collation (`COLLATE
    "C"`, `utf8mb4_0900_bin`, `BINARY`), so the rows it keeps hold one string,
    one group under any collation; for `Float(x)` of an `Int` (tag "Float"),
    an `Int` or `Float` literal below 2**53 in magnitude: each `Int` up to
    2**53 is its own double and any larger one rounds to 2**53 or beyond."""
    if tag == "Text":
        return type(expression) is LiteralExpr and type(expression.value) is str
    if tag == "Float":
        while type(expression) is UnaryExpr and expression.operator == "-":
            expression = expression.operand
        value = expression.value if type(expression) is LiteralExpr else None
        return (
            isinstance(value, (int, float))
            and type(value) is not bool
            and abs(value) < 2**53
        )
    return tag == "Int" and _int_literal(expression) is not None


def _injective_int_operand(
    expression: Expression,
    let_expressions: Mapping[str, Expression],
    seen: frozenset[str],
) -> NameExpr | DottedNameExpr | None:
    """The one name a closed `Int` form maps one to one: the name itself,
    `-x`, or `x + c`, `c + x`, `x - c`, `c - x`, `x * c`, `c * x` with `c` an
    `Int` literal, not 0 for `*`, through `let` names. On `Int` each is one to
    one, NULL only from NULL: an overflow fails the statement on PostgreSQL
    and MySQL, and SQLite emits no such arithmetic without a range proof."""
    if type(expression) is NameExpr and expression.name in let_expressions:
        if expression.name in seen:
            return None
        return _injective_int_operand(
            let_expressions[expression.name],
            let_expressions,
            seen | frozenset((expression.name,)),
        )
    if type(expression) in {NameExpr, DottedNameExpr}:
        return expression  # type: ignore[return-value]
    if type(expression) is UnaryExpr and expression.operator == "-":
        return _injective_int_operand(expression.operand, let_expressions, seen)
    if type(expression) is BinaryExpr and expression.operator in {"+", "-", "*"}:
        for value, constant in (
            (expression.left, expression.right),
            (expression.right, expression.left),
        ):
            literal = _int_literal(constant)
            if literal is not None and (expression.operator != "*" or literal != 0):
                return _injective_int_operand(value, let_expressions, seen)
    return None


def where_fixed_fields(
    owner: object, let_scope: ProjectRelationLetScopeFacts | None
) -> tuple[tuple[ProjectRowField, bool], ...]:
    """The input fields that a top-level `and` conjunct of the WHERE of
    `owner`'s body without JOIN fixes: to one value, True (`x == c` or
    `Float(x) == c` as `_fixing_literal` reads them, also as `not (x != c)`),
    or only to NULL, False (`x is None`). A name reads the field that it, or
    a `let` alias of it, names; a dotted name only the FROM input's. A
    capturing let's WHERE runs once per outer row: it fixes nothing, as its
    `limit` keeps no row bound (`limit_at_most_one`)."""
    if let_scope is None:
        return ()
    definition, schema = let_scope.definition, let_scope.input_schema
    let = getattr(owner, "authored_block", None)
    if (
        (type(let) is ast.LetRelationDef and let.captures)
        or definition is None
        or schema is None
        or definition.where_clause is None
        or definition.join_clauses
        or definition.join_filters
    ):
        return ()
    lets = let_scope.binding_expressions
    qualifier = (
        definition.from_clause.binding_name or definition.from_clause.source_name
    )

    def field(expression: Expression) -> ProjectRowField | None:
        resolved = (
            _effective_field_let_expression(
                expression, let_expressions=lets, seen=frozenset()
            )
            if type(expression) is NameExpr
            else expression
        )
        if type(resolved) is NameExpr and resolved.name not in let_scope.value_types:
            return schema.fields.get(resolved.name)
        if type(resolved) is DottedNameExpr and resolved.parts[:-1] == (qualifier,):
            return schema.fields.get(resolved.parts[-1])
        return None

    def tag(value: ProjectRowField | None) -> str | None:
        kind = None if value is None else value.resolved_type
        return (
            None
            if kind is None or kind.kind is not ProjectResolvedTypeKind.BUILTIN
            else kind.name
        )

    fixed: dict[str, tuple[ProjectRowField, bool]] = {}
    pending = [definition.where_clause.expression]
    while pending:
        conjunct = pending.pop()
        if type(conjunct) is BinaryExpr and conjunct.operator == "and":
            pending.extend((conjunct.right, conjunct.left))
        elif type(conjunct) is IsNullExpr and not conjunct.negated:
            found = field(conjunct.value)
            if found is not None and found.name not in fixed:
                fixed[found.name] = (found, False)
        elif (equality := _equality(conjunct)) is not None:
            for side, other in (
                (equality.left, equality.right),
                (equality.right, equality.left),
            ):
                found = field(side)
                kind = tag(found) if tag(found) in ("Int", "Text") else None
                if type(side) is CastExpr and side.target.name == "Float":
                    found = field(side.value)
                    kind = "Float" if tag(found) == "Int" else None
                if found is not None and _fixing_literal(kind, other):
                    fixed[found.name] = (found, True)
    return tuple(fixed.values())


def _is_int(field: ProjectRowField) -> bool:
    kind = field.resolved_type.kind
    return kind is ProjectResolvedTypeKind.BUILTIN and field.resolved_type.name == "Int"


def group_key_links(
    readiness: ProjectAggregateGroupedClauseReadiness,
    let_scope: ProjectRelationLetScopeFacts | None,
) -> tuple[tuple[ProjectRowField | None, ...], tuple[int, ...], tuple[bool, ...]]:
    """For each GROUP BY key of a body without JOIN, in GROUP BY order: the
    input field it is a one-to-one image of (its own field, or the `Int`
    field of a closed `Int` form, `_injective_int_operand`), the first key
    that WHERE or HAVING makes it equal to (itself when none), and whether
    they fix its value. A conjunct of `and` gives these facts when it is
    `a == b` of two `Int` keys, `a == c` of a key and a literal that holds
    for one value of it at most (`_fixing_literal`: `Int`, `Text`, and
    `Float(a)` of an `Int` key), either also as `not (a != b)`, or
    `a is None`; a HAVING name reads the output it names, a
    WHERE name the key it names through `let` aliases. A computed key that
    no fact makes equal to another, that is no image of a field, and whose
    value reads, of the input, only `Int` fields of keys no expression
    computes (`let g = key % 3`) is fixed by those keys: it leaves the key."""
    keys = tuple(
        fact.target_occurrence
        for fact in readiness.dependency_facts
        if fact.kind is ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT
        and isinstance(fact.target_occurrence, ProjectAnyGroupKeyFact)
    )
    lets = {} if let_scope is None else let_scope.binding_expressions
    schema = None if let_scope is None else let_scope.input_schema
    fields = {} if schema is None else schema.fields
    definition = readiness.definition
    qualifier = (
        definition.from_clause.binding_name or definition.from_clause.source_name
    )

    def field_name(expression: Expression | None) -> str | None:
        if type(expression) is NameExpr:
            expression = _effective_field_let_expression(
                expression, let_expressions=lets, seen=frozenset()
            )
        if type(expression) is NameExpr:
            return expression.name
        if type(expression) is DottedNameExpr and expression.parts[:-1] == (qualifier,):
            return expression.parts[-1]
        return None

    def source(key: ProjectAnyGroupKeyFact) -> ProjectRowField | None:
        if not isinstance(key, ProjectComputedGroupKeyFact):
            return key.input_field
        operand = _injective_int_operand(
            key.binding.expression, lets, frozenset((key.binding.name,))
        )
        field = fields.get(field_name(operand) or "")
        return field if field is not None and _is_int(field) else None

    def let_root(name: str) -> str:
        # The name a chain of `let` aliases (`let j = k`) ends at.
        seen = set()
        while type(alias := lets.get(name)) is NameExpr and name not in seen:
            seen.add(name)
            name = alias.name
        return name

    def where_index(expression: Expression) -> int | None:
        if type(expression) is NameExpr:
            named = tuple(
                i
                for i, key in enumerate(keys)
                if isinstance(key, ProjectComputedGroupKeyFact)
                and let_root(key.binding.name) == let_root(expression.name)
            )
            if named:
                return named[0] if len(named) == 1 else None
        name = field_name(expression)
        matches = tuple(
            i
            for i, key in enumerate(keys)
            if not isinstance(key, ProjectComputedGroupKeyFact)
            and key.field_identity == name
        )
        return matches[0] if len(matches) == 1 else None

    def having_index(expression: Expression) -> int | None:
        items = tuple(
            fact.target_occurrence
            for fact in readiness.dependency_facts
            if fact.kind is ProjectRelationClauseDependencyKind.SATISFYING_OUTPUT
            and fact.source_occurrence is expression
        )
        projected = tuple(
            key
            for item, key in readiness.finalization.group_projections
            if len(items) == 1 and item is items[0]
        )
        matches = tuple(
            i
            for i, key in enumerate(keys)
            if len(projected) == 1
            and key.item is projected[0].item
            and key.key_field is projected[0].key_field
        )
        return matches[0] if len(matches) == 1 else None

    def tag(index: int | None) -> str | None:
        # The builtin type of a key, or None.
        if index is None:
            return None
        key = keys[index]
        resolved = (
            key.value_type.resolved_type
            if isinstance(key, ProjectComputedGroupKeyFact)
            else key.input_field.resolved_type
        )
        return (
            # A computed key's type is a semantic one, of its own kind enum.
            resolved.name if resolved.kind == "builtin" else None
        )

    parent = list(range(len(keys)))
    fixed = [False] * len(keys)

    def root(index: int) -> int:
        while parent[index] != index:
            index = parent[index]
        return index

    for clause, index in (
        (definition.where_clause, where_index),
        (getattr(definition, "satisfying_clause", None), having_index),
    ):
        pending = [] if clause is None else [clause.expression]
        while pending:
            conjunct = pending.pop()
            if type(conjunct) is BinaryExpr and conjunct.operator == "and":
                pending.extend((conjunct.right, conjunct.left))
            elif type(conjunct) is IsNullExpr and not conjunct.negated:
                found = index(conjunct.value)
                if found is not None:
                    fixed[found] = True
            elif (equality := _equality(conjunct)) is not None:
                left, right = index(equality.left), index(equality.right)
                if left is not None and right is not None:
                    if tag(left) == tag(right) == "Int":
                        low, high = sorted((root(left), root(right)))
                        parent[high] = low
                    continue
                for found, side, other in (
                    (left, equality.left, equality.right),
                    (right, equality.right, equality.left),
                ):
                    # A `Float` key is no such key: `f == 0.0` keeps 0.0 and -0.0.
                    kind = tag(found) if tag(found) in ("Int", "Text") else None
                    if type(side) is CastExpr and side.target.name == "Float":
                        found = index(side.value)
                        kind = "Float" if tag(found) == "Int" else None
                    if found is not None and _fixing_literal(kind, other):
                        fixed[found] = True
    equal = tuple(root(i) for i in range(len(keys)))
    plain = {
        key.field_identity
        for key in keys
        if not isinstance(key, ProjectComputedGroupKeyFact) and _is_int(key.input_field)
    }

    def reads_plain(expression: Expression, seen: frozenset[str]) -> bool:
        if type(expression) is NameExpr and expression.name in lets:
            return expression.name not in seen and reads_plain(
                lets[expression.name], seen | frozenset((expression.name,))
            )
        if type(expression) in {NameExpr, DottedNameExpr}:
            return field_name(expression) in plain
        if type(expression) is CallExpr and type(expression.callee) is NameExpr:
            return all(reads_plain(item, seen) for item in expression.arguments)
        children = {
            LiteralExpr: (),
            UnaryExpr: ("operand",),
            BinaryExpr: ("left", "right"),
            ComparisonExpr: ("left", "right"),
            ConditionalExpr: ("when_true", "condition", "when_false"),
            CastExpr: ("value",),
            IsNullExpr: ("value",),
            BetweenExpr: ("value", "lower", "upper"),
            MembershipExpr: ("value", "options"),
        }.get(type(expression))
        values = () if children is None else (getattr(expression, n) for n in children)
        return children is not None and all(
            reads_plain(item, seen)
            for value in values
            for item in (value if type(value) is tuple else (value,))
        )

    sources = tuple(source(key) for key in keys)
    for i, key in enumerate(keys):
        if (
            isinstance(key, ProjectComputedGroupKeyFact)
            and sources[i] is None
            and equal.count(equal[i]) == 1
            and reads_plain(key.binding.expression, frozenset((key.binding.name,)))
        ):
            fixed[i] = True
    constant = tuple(
        any(fixed[j] for j in range(len(keys)) if equal[j] == equal[i])
        for i in range(len(keys))
    )
    return sources, equal, constant


def _dedupe_facts(
    facts: Iterable[ProjectRelationClauseDependencyFact],
) -> tuple[ProjectRelationClauseDependencyFact, ...]:
    retained: list[ProjectRelationClauseDependencyFact] = []
    seen: set[tuple[ProjectRelationClauseDependencyKind, int]] = set()
    for fact in facts:
        identity = (fact.kind, id(fact.target_occurrence))
        if identity in seen:
            continue
        seen.add(identity)
        retained.append(fact)
    return tuple(retained)


def _failed_readiness(
    definition: _DerivedRelation,
    finalization: ProjectAggregateGroupedSchemaFinalization,
    status: ProjectAggregateGroupedClauseReadinessStatus,
    reason: ProjectAggregateGroupedClauseReadinessReason,
) -> ProjectAggregateGroupedClauseReadiness:
    return ProjectAggregateGroupedClauseReadiness(
        definition=definition,
        finalization=finalization,
        status=status,
        reason=reason,
        dependency_facts=(),
        limit_present=definition.limit_clause is not None,
    )


def _readiness_status(
    status: ProjectRelationRowSchemaStatus,
) -> ProjectAggregateGroupedClauseReadinessStatus:
    if status is ProjectRelationRowSchemaStatus.CONCRETE:
        return ProjectAggregateGroupedClauseReadinessStatus.CONCRETE
    if status is ProjectRelationRowSchemaStatus.UNKNOWN:
        return ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN
    if status is ProjectRelationRowSchemaStatus.DEFERRED:
        return ProjectAggregateGroupedClauseReadinessStatus.DEFERRED
    if status is ProjectRelationRowSchemaStatus.BLOCKED:
        return ProjectAggregateGroupedClauseReadinessStatus.BLOCKED
    raise ValueError("Unsupported project row-schema status")


def _exact_select_item(
    definition: _DerivedRelation,
    target: SelectItem,
) -> SelectItem | None:
    return next((item for item in definition.select_items if item is target), None)


def _validate_complete_dependency_facts(
    definition: _DerivedRelation,
    finalization: ProjectAggregateGroupedSchemaFinalization,
    facts: tuple[ProjectRelationClauseDependencyFact, ...],
) -> None:
    if not _valid_limit(definition):
        raise ValueError("Concrete clause readiness requires a valid static limit")
    if definition.group_by_clause is None and (
        definition.satisfying_clause is not None
        or definition.order_by_clause is not None
    ):
        raise ValueError("Concrete no-group readiness has unsupported clauses")

    seen: set[tuple[ProjectRelationClauseDependencyKind, int]] = set()
    stages = {
        ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT: 0,
        ProjectRelationClauseDependencyKind.SATISFYING_OUTPUT: 1,
        ProjectRelationClauseDependencyKind.GROUPED_ORDER_OUTPUT: 2,
    }
    prior_stage = 0
    group_source_ids: list[int] = []
    satisfying_ids = (
        set()
        if definition.satisfying_clause is None
        else {
            id(expression)
            for expression in _walk_expression(definition.satisfying_clause.expression)
        }
    )
    order_ids = (
        set()
        if definition.order_by_clause is None
        else {id(item) for item in definition.order_by_clause.items}
    )
    schema = finalization.state.schema
    assert schema is not None

    for fact in facts:
        stage = stages[fact.kind]
        if stage < prior_stage:
            raise ValueError("Clause dependency fact order mismatch")
        prior_stage = stage
        identity = (fact.kind, id(fact.target_occurrence))
        if identity in seen:
            raise ValueError("Clause dependency facts require first-target dedupe")
        seen.add(identity)

        if fact.kind is ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT:
            assert isinstance(fact.source_occurrence, GroupByItem)
            group_source_ids.append(id(fact.source_occurrence))
            continue

        assert isinstance(fact.target_occurrence, SelectItem)
        if _exact_select_item(definition, fact.target_occurrence) is None:
            raise ValueError("Clause output target is outside the definition")
        output_name = _projection_output_name(fact.target_occurrence)
        if (
            output_name is None
            or schema.fields.get(output_name) is not fact.target_field
        ):
            raise ValueError("Clause output target field is not finalized field")
        expected_aggregate = finalization.aggregate_result_facts.get(output_name)
        if expected_aggregate is not fact.aggregate_result_fact:
            raise ValueError("Clause output aggregate fact is not finalized fact")
        if fact.kind is ProjectRelationClauseDependencyKind.SATISFYING_OUTPUT:
            if id(fact.source_occurrence) not in satisfying_ids:
                raise ValueError("Satisfying source is outside the definition")
        elif id(fact.source_occurrence) not in order_ids:
            raise ValueError("Grouped-order source is outside the definition")

    expected_group_ids = (
        []
        if definition.group_by_clause is None
        else [id(item) for item in definition.group_by_clause.items]
    )
    if group_source_ids != expected_group_ids:
        raise ValueError("Concrete grouped readiness requires every group occurrence")

    outputs, missing, conflicting = _output_targets(definition, finalization)
    if missing or conflicting:
        raise ValueError("Concrete clause readiness requires exact output evidence")
    expected_facts = [
        fact
        for fact in facts
        if fact.kind is ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT
    ]
    let_expressions = _definition_let_expressions(definition)
    if definition.satisfying_clause is not None:
        expression = definition.satisfying_clause.expression
        if not _satisfying_traversal_is_supported(expression):
            raise ValueError("Concrete readiness has invalid satisfying expression")
        for occurrence in _satisfying_dependency_occurrences(expression):
            target = (
                outputs.get(occurrence.name)
                if isinstance(occurrence, NameExpr)
                else _matching_aggregate_output(
                    occurrence,
                    outputs=outputs,
                    let_expressions=let_expressions,
                )
            )
            if target is None:
                raise ValueError("Concrete readiness has missing satisfying target")
            expected_facts.append(
                ProjectRelationClauseDependencyFact(
                    kind=ProjectRelationClauseDependencyKind.SATISFYING_OUTPUT,
                    source_occurrence=occurrence,
                    target_occurrence=target.item,
                    target_field=target.field,
                    aggregate_result_fact=target.aggregate_fact,
                )
            )

    if definition.order_by_clause is not None:
        window_output_names = _unique_window_output_names(definition)
        selected_group_targets: dict[str, _OutputTarget] = {}
        for target in outputs.values():
            if target.field.result_role is not ProjectRowResultRole.GROUP_KEY:
                continue
            selected = target.item.expression
            identity = _source_field_identity(
                definition,
                (
                    _effective_field_let_expression(
                        selected, let_expressions=let_expressions, seen=frozenset()
                    )
                    if type(selected) is NameExpr
                    else None
                )
                or selected,
            )
            if identity is not None:
                selected_group_targets.setdefault(identity, target)
        for item in definition.order_by_clause.items:
            expression = item.expression
            if not isinstance(expression, NameExpr):
                raise ValueError("Concrete readiness has invalid grouped order")
            target = outputs.get(expression.name)
            if target is None and expression.name in window_output_names:
                continue
            if target is None:
                if expression.name not in let_expressions:
                    raise ValueError(
                        "Concrete readiness has missing grouped order target"
                    )
                effective = _effective_field_let_expression(
                    expression,
                    let_expressions=let_expressions,
                    seen=frozenset(),
                )
                if effective is None:
                    raise ValueError("Concrete readiness has invalid grouped order let")
                identity = _source_field_identity(definition, effective)
                target = (
                    None if identity is None else selected_group_targets.get(identity)
                )
            if target is None:
                raise ValueError("Concrete readiness has missing grouped order target")
            expected_facts.append(
                ProjectRelationClauseDependencyFact(
                    kind=ProjectRelationClauseDependencyKind.GROUPED_ORDER_OUTPUT,
                    source_occurrence=item,
                    target_occurrence=target.item,
                    target_field=target.field,
                    aggregate_result_fact=target.aggregate_fact,
                )
            )

    expected = _dedupe_facts(expected_facts)
    if len(facts) != len(expected):
        raise ValueError("Concrete clause readiness requires a complete atomic tuple")
    for supplied, required in zip(facts, expected, strict=True):
        if (
            supplied.kind is not required.kind
            or supplied.source_occurrence is not required.source_occurrence
            or supplied.target_occurrence is not required.target_occurrence
            or supplied.target_field is not required.target_field
            or supplied.aggregate_result_fact is not required.aggregate_result_fact
        ):
            raise ValueError("Concrete clause readiness dependency identity mismatch")


def _unique_window_output_names(definition: _DerivedRelation) -> frozenset[str]:
    """Return unique exact window aliases owned by the later WINDOW stage."""

    output_names = tuple(
        _projection_output_name(item) for item in definition.select_items
    )
    counts = Counter(name for name in output_names if name is not None)
    return frozenset(
        item.alias
        for item in definition.select_items
        if type(item.expression) is WindowExpr
        and item.alias is not None
        and counts[item.alias] == 1
    )


def _definition_let_expressions(
    definition: _DerivedRelation,
) -> dict[str, Expression]:
    clause = definition.let_clause
    if clause is None:
        return {}
    expressions: dict[str, Expression] = {}
    for binding in clause.bindings:
        expressions.setdefault(binding.name, binding.expression)
    return expressions


def _satisfying_traversal_is_supported(expression: Expression) -> bool:
    if type(expression) not in _KNOWN_EXPRESSIONS:
        raise ValueError(
            f"Unsupported satisfying expression: {type(expression).__name__}"
        )
    if isinstance(expression, (NameExpr, LiteralExpr, ParameterRefExpr, CallExpr)):
        return True
    if isinstance(expression, ComparisonExpr):
        return isinstance(
            expression.left,
            (NameExpr, LiteralExpr, ParameterRefExpr, CallExpr),
        ) and isinstance(
            expression.right,
            (NameExpr, LiteralExpr, ParameterRefExpr, CallExpr),
        )
    if isinstance(expression, BinaryExpr) and expression.operator in {"and", "or"}:
        return _satisfying_traversal_is_supported(
            expression.left,
        ) and _satisfying_traversal_is_supported(
            expression.right,
        )
    return False


def _source_field_identity(
    definition: _DerivedRelation,
    expression: Expression,
) -> str | None:
    if isinstance(expression, NameExpr):
        return expression.name
    if (
        isinstance(expression, DottedNameExpr)
        and len(expression.parts) == 2
        and expression.parts[0]
        == (definition.from_clause.binding_name or definition.from_clause.source_name)
    ):
        return expression.parts[1]
    return None


def _walk_expression(expression: Expression) -> tuple[Expression, ...]:
    if type(expression) not in _KNOWN_EXPRESSIONS:
        raise ValueError(f"Unsupported expression: {type(expression).__name__}")
    children: tuple[Expression, ...]
    if isinstance(expression, CallExpr):
        children = expression.arguments
    elif isinstance(expression, UnaryExpr):
        children = (expression.operand,)
    elif isinstance(expression, BinaryExpr):
        children = (expression.left, expression.right)
    elif isinstance(expression, ComparisonExpr):
        children = (expression.left, expression.right)
    elif isinstance(expression, BetweenExpr):
        children = (expression.value, expression.lower, expression.upper)
    elif isinstance(expression, IsNullExpr):
        children = (expression.value,)
    elif isinstance(expression, ast.GeneratorExpr):
        children = child_expressions(expression)
    else:
        children = ()
    return (
        expression,
        *(item for child in children for item in _walk_expression(child)),
    )
