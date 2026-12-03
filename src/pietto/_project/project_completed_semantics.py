"""Private Phase-63 completed Project semantic result boundary."""

from __future__ import annotations

from pietto._asof_join import latest_row_ranges, missing_on_message
from pietto._project.project_compiled_schema import unnest_field_source

from collections import Counter
from collections.abc import Iterable, Mapping
import contextvars
import math
from typing import TYPE_CHECKING, cast

if TYPE_CHECKING:
    from pietto.ast_nodes import Expression
    from pietto._project.model import CompiledProjectInput, ProjectResolvedType
    from pietto._project.module_attribution import CompiledDeclarationOccurrence
    from pietto._project.nested_relation_facts import ProjectNestedRelationFactSet
    from pietto._project.project_compiled_schema import Address
    from pietto._project.project_sql_emission_rows import Realization
    from pietto.semantic.model import ValueType


from pietto._project.ordered_value_facts import ordered_value_project_diagnostics
from pietto._project.query_parameters import query_parameter_semantic_diagnostics
from pietto._project.project_set_operations import ProjectSetFailure
from pietto._project.module_relation_resolution import (
    ProjectModuleRelationResolutionIssueStatus,
    ProjectResolvedSetOperand,
)

from dataclasses import dataclass, field
from enum import StrEnum

from pietto._flat_relational_admission import syntax_diagnostics

from pietto._project import (
    aggregate_grouped_clause_facts,
    let_scope_facts,
    module_semantic_fact_preservation,
    project_final_outputs,
    project_grain,
    project_ir_joins,
    project_joined_aggregation,
    project_joined_qualify,
    project_joined_row_filter,
    project_joined_row_semantics,
    project_joined_windows,
    project_multifact,
    project_relationship_uses,
    project_row_keys,
    project_scalar_namespaces,
    project_value_fds,
)
from pietto._project.model import (
    project_declaration_occurrence_identity,
    ProjectRelationRowSchemaReason,
    ProjectSemanticResult,
    ProjectSymbolNamespace,
)
from pietto._project.module_catalog import ProjectDeclarationOccurrence
from pietto._project.module_carrier import ProjectCompilationMode
from pietto._project.project_completion import (
    ProjectCompletion,
    ProjectEffectiveOutputTerminal,
    ProjectExistingEffectiveOutput,
    build_project_completion,
)
from pietto._project.project_final_outputs import (
    ProjectCompletedSetOutput,
    ProjectCompletedValuesOutput,
    completed_set_admission_diagnostics,
    ProjectCompletedEffectiveOutput,
    ProjectEffectiveOutputCompletion,
    ProjectEffectiveOutputCompletionEntry,
    ProjectEffectiveOutputCompletionTerminal,
    build_project_effective_output_completion,
)
from pietto._project.project_ir import ProjectIRSnapshotScope
from pietto._project.project_ir_composition import build_project_ir_project_plan
from pietto._project.project_ir_construction import ProjectIRAllocationState
from pietto._project.project_ir_evaluation_context import (
    build_project_ir_evaluation_context_stage,
)
from pietto._project.project_ir_relational_properties import (
    build_project_ir_relational_property_stage,
)
from pietto._project.project_ir_verification import verify_project_ir_stage
from pietto._project.project_join_conditions import (
    ProjectJoinCondition,
    ProjectJoinConditionCompletion,
    ProjectJoinConditionSet,
    build_project_join_conditions,
)
from pietto._project.project_current_join_inputs import ProjectCurrentJoinInputFailure
from pietto._project.project_joined_qualify import build_project_joined_tail
from pietto._project.project_joined_row_filter import (
    build_project_joined_row_filters,
)
from pietto._project.project_phase62_verification import (
    ProjectPhase62VerificationResult,
    verify_project_phase62,
)
from pietto.ast_nodes import (
    AuthoredJoinKind,
    EnumDef,
    JoinClause,
    NameExpr,
    QueryDef,
    SetRelationDef,
    ShapeDef,
    SourceDef,
    Span,
    TableDef,
    TableFunctionRelationDef,
    ValuesRelationDef,
)
from pietto.errors import Diagnostic, Severity, SourceLocation
from pietto.semantic.analyzer import (
    _diagnostic_order,
    _duplicate_enum_member_diagnostics,
    _within,
    check_module_declarations,
    name_uncallable_calls,
)
from pietto.semantic.aggregates import ordered_value_result
from pietto.semantic.constructor_calls import builtin_shadows
from pietto.semantic.expressions import type_source_connector_arguments
from pietto.semantic.join_fanout import TWO_LEVEL_ROUTE
from pietto.semantic.source_connectors import (
    EXPLICIT_MODULE_CONNECTORS,
    check_source_connectors,
)
from pietto._project.project_relationship_predicates import (
    ProjectRelationshipPredicateCatalog,
)
from pietto._project.project_single_match import (
    ProjectSingleMatchRequest,
    ProjectSingleMatchSet,
)

__all__: tuple[str, ...] = ()


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedOrderFacts:
    """ORDER preparation for one exact existing or completed result boundary."""

    entry: ProjectExistingEffectiveOutput | ProjectCompletedEffectiveOutput
    ordering: project_final_outputs.ProjectRelationOrderingResult


def _completed_order_facts(
    effective: ProjectEffectiveOutputCompletion,
) -> tuple[ProjectCompletedOrderFacts, ...]:
    result = []
    for entry in effective.entries:
        definition = entry.owner.definition
        if (
            not isinstance(definition, (TableDef, QueryDef))
            or definition.order_by_clause is None
        ):
            continue
        if isinstance(entry, ProjectCompletedEffectiveOutput):
            ordering = entry.ordering
        elif isinstance(entry, ProjectExistingEffectiveOutput):
            facts = entry.fragment.semantic_facts
            if (
                facts.input_state is None
                or facts.input_state.schema is None
                or facts.let_scope_facts is None
            ):
                continue
            # Existing-entry ORDER has no earlier typed analysis carrier. Construct
            # it here once with the same semantic ORDER resolver and original input;
            # keep its outcome separate from the legacy completion's diagnostics.
            ordering = project_final_outputs._no_join_relation_ordering(
                owner=entry.owner,
                input_schema=facts.input_state.schema,
                let_scope=facts.let_scope_facts,
                mode=project_joined_aggregation._mode(definition),
                clause_dependencies=facts.clause_dependencies,
                window_outputs=facts.window_outputs,
            )
        else:
            continue
        result.append(ProjectCompletedOrderFacts(entry=entry, ordering=ordering))
    return tuple(result)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectCompletedRowReferenceFacts:
    """References retained once in the effective replay's actual environment."""

    entry: ProjectCompletedEffectiveOutput
    let_bindings: tuple[
        module_semantic_fact_preservation.ProjectModuleLetBindingFact, ...
    ]
    selections: tuple[
        tuple[
            module_semantic_fact_preservation.ProjectModuleExpressionReferenceFact, ...
        ],
        ...,
    ]
    where: tuple[
        module_semantic_fact_preservation.ProjectModuleExpressionReferenceFact, ...
    ]
    groups: tuple[
        tuple[
            module_semantic_fact_preservation.ProjectModuleExpressionReferenceFact, ...
        ],
        ...,
    ]


def _completed_row_references(
    effective: ProjectEffectiveOutputCompletion,
) -> tuple[ProjectCompletedRowReferenceFacts, ...]:
    facts = module_semantic_fact_preservation
    result: list[ProjectCompletedRowReferenceFacts] = []
    for entry in effective.entries:
        if not isinstance(entry, ProjectCompletedEffectiveOutput) or not isinstance(
            entry.root, project_final_outputs.ProjectConcreteNoJoinReplay
        ):
            continue
        root = entry.root
        definition = root.owner.definition
        assert isinstance(definition, (TableDef, QueryDef))

        qualifier = (
            definition.from_clause.binding_name or definition.from_clause.source_name
        )

        def references(expression, role, ordinal):
            return facts._expression_reference_facts(
                owner=root.owner,
                role=role,
                container_ordinal=ordinal,
                expression=expression,
                relation_qualifier=qualifier,
                input_schema=root.input_schema,
                input_status=facts.ProjectModuleCandidateBucketStatus.CONCRETE,
                let_scope=root.let_scope,
                let_candidates=root.let_scope.bindings,
                selected_items=(),
            )

        def selected_expression(item, output):
            if output.item is not item:
                raise ValueError(
                    "Completed row references require exact selected occurrences."
                )
            source = output.source
            if isinstance(source, project_final_outputs.ProjectNoJoinScalarExpression):
                return source.normalized_expression
            if isinstance(source, project_final_outputs.ProjectNoJoinGroupedOutput):
                analyses = tuple(
                    analysis
                    for analysis in source.readiness.finalization.analyses
                    if analysis.item is item
                )
                if len(analyses) > 1:
                    raise ValueError(
                        "Aggregate references require one exact argument analysis."
                    )
                if analyses and analyses[0].predicate_expression is not None:
                    return analyses[0].predicate_expression.expression
            return item.expression

        result.append(
            ProjectCompletedRowReferenceFacts(
                entry=entry,
                let_bindings=facts._let_binding_facts(
                    owner=root.owner,
                    definition=definition,
                    input_schema=root.input_schema,
                    input_status=facts.ProjectModuleCandidateBucketStatus.CONCRETE,
                    let_scope=root.let_scope,
                ),
                selections=tuple(
                    references(
                        selected_expression(item, output),
                        facts.ProjectModuleFactOccurrenceRole.SELECT_VALUE,
                        i,
                    )
                    for i, (item, output) in enumerate(
                        zip(definition.select_items, entry.fields, strict=True)
                    )
                ),
                groups=tuple(
                    references(
                        item.key, facts.ProjectModuleFactOccurrenceRole.GROUP_KEY, i
                    )
                    for i, item in enumerate(
                        ()
                        if definition.group_by_clause is None
                        else definition.group_by_clause.items
                    )
                ),
                where=()
                if root.where.expression_analysis is None
                else references(
                    root.where.expression_analysis.normalized_expression,
                    facts.ProjectModuleWhereReferenceRole.WHERE_VALUE,
                    0,
                ),
            )
        )
    return tuple(result)


class ProjectCompletedSemanticNonConcreteReason(StrEnum):
    """Closed direct-builder terminals."""

    LEGACY_FLAT_MODE = "legacy_flat_mode"
    PACKAGE_ROOT_MODE = "package_root_mode"
    MODULE_IMPORT_CYCLE = "module_import_cycle"


def _non_concrete_reason(
    semantic_result: ProjectSemanticResult,
) -> ProjectCompletedSemanticNonConcreteReason | None:
    """Return the terminal for roots outside the positive chain, or None."""
    if semantic_result.compilation_mode is ProjectCompilationMode.LEGACY_FLAT:
        return ProjectCompletedSemanticNonConcreteReason.LEGACY_FLAT_MODE
    if semantic_result.compilation_mode is ProjectCompilationMode.PACKAGE_ROOT:
        return ProjectCompletedSemanticNonConcreteReason.PACKAGE_ROOT_MODE
    graph = semantic_result.module_graph
    # Modules in an import cycle have no relation authority to complete.
    if graph is not None and graph.cycles:
        return ProjectCompletedSemanticNonConcreteReason.MODULE_IMPORT_CYCLE
    return None


def _without_latest_rows(
    semantic_result: ProjectSemanticResult,
    diagnostics: tuple[Diagnostic, ...],
) -> tuple[Diagnostic, ...]:
    """Drop what an asof JOIN's latest-row test restates of its authored `on`,
    so long as an error remains; without one, keep every diagnostic."""

    ranges = frozenset().union(
        *(
            latest_row_ranges(module.parsed_input.script)
            for module in semantic_result.modules
            if module.parsed_input is not None
        )
    )
    if not ranges:
        return diagnostics
    kept = tuple(
        item
        for item in diagnostics
        if (
            item.location.path,
            item.location.line,
            item.location.column,
            item.location.end_line,
            item.location.end_column,
        )
        not in ranges
    )
    if len(kept) == len(diagnostics) or not any(
        item.severity is Severity.ERROR for item in kept
    ):
        return diagnostics
    return kept


def _named_calls(
    semantic_result: ProjectSemanticResult,
    diagnostics: tuple[Diagnostic, ...],
) -> tuple[Diagnostic, ...]:
    """Name a call of a module's own constraint or derive as a single file
    does, and say where another module declares an unknown name."""

    from pietto._project.module_exports import ProjectModuleExportSurfaceSet
    from pietto._project.module_graph import import_hints

    parsed = tuple(
        module.parsed_input
        for module in semantic_result.modules
        if module.parsed_input is not None
    )

    def exports() -> ProjectModuleExportSurfaceSet:
        assert semantic_result.module_exports is not None
        return semantic_result.module_exports

    return import_hints(
        name_uncallable_calls(diagnostics, *(item.script for item in parsed)),
        parsed,
        exports,
    )


def _source_connector_diagnostics(
    semantic_result: ProjectSemanticResult,
) -> tuple[Diagnostic, ...]:
    """Validate every retained defining script once, before publishing its root."""
    catalogs = semantic_result.module_catalogs
    modules = semantic_result.modules
    if (
        catalogs is None
        or len(catalogs.catalogs) != len(modules)
        or any(
            catalog.module is not module
            for catalog, module in zip(catalogs.catalogs, modules, strict=True)
        )
    ):
        raise ValueError("Completed source validation requires exact module evidence.")
    diagnostics: list[Diagnostic] = []
    for module in modules:
        if module.parsed_input is None:
            raise ValueError(
                "Completed source validation requires every module script."
            )
        script = module.parsed_input.script
        value_types, expression_diagnostics = type_source_connector_arguments(script)
        diagnostics.extend(expression_diagnostics)
        diagnostics.extend(
            check_source_connectors(
                script, value_types, connectors=EXPLICIT_MODULE_CONNECTORS
            )
        )
    return tuple(diagnostics)


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectNonConcreteCompletedSemanticResult:
    """One typed non-positive result with no partial chain."""

    semantic_result: ProjectSemanticResult = field(
        repr=False,
        compare=False,
        hash=False,
    )
    reason: ProjectCompletedSemanticNonConcreteReason
    diagnostics: tuple[Diagnostic, ...] = field(init=False)
    verification: None = field(init=False, default=None)
    completion: None = field(init=False, default=None)
    effective_outputs: None = field(init=False, default=None)
    ok: bool = field(init=False, default=False)

    def __post_init__(self) -> None:
        if (
            type(self.semantic_result) is not ProjectSemanticResult
            or type(self.reason) is not ProjectCompletedSemanticNonConcreteReason
        ):
            raise TypeError("Completed Project terminal requires exact typed roots.")
        expected = _non_concrete_reason(self.semantic_result)
        if expected is None or self.reason is not expected:
            raise ValueError("Completed Project terminal must retain its exact reason.")
        diagnostics = self.semantic_result.diagnostics
        if self.reason is ProjectCompletedSemanticNonConcreteReason.MODULE_IMPORT_CYCLE:
            # Each module's source connectors are checked from its own script,
            # after the semantic diagnostics as on the positive chain.
            diagnostics = (
                *diagnostics,
                *_source_connector_diagnostics(self.semantic_result),
            )
        object.__setattr__(
            self, "diagnostics", _named_calls(self.semantic_result, diagnostics)
        )


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class _ProjectCompletedSemanticRoots:
    """Build and retain the exact Phase-61/62 through Slice-12 chain."""

    semantic_result: ProjectSemanticResult = field(
        repr=False,
        compare=False,
        hash=False,
    )
    row_references: tuple[ProjectCompletedRowReferenceFacts, ...] = field(
        init=False, repr=False
    )
    order_facts: tuple[ProjectCompletedOrderFacts, ...] = field(init=False, repr=False)
    verification: ProjectPhase62VerificationResult = field(
        init=False,
        repr=False,
        compare=False,
        hash=False,
    )
    completion: ProjectCompletion = field(
        init=False,
        repr=False,
        compare=False,
        hash=False,
    )
    effective_outputs: ProjectEffectiveOutputCompletion = field(
        init=False,
        repr=False,
        compare=False,
        hash=False,
    )
    join_conditions: ProjectJoinConditionSet | ProjectJoinConditionCompletion = field(
        init=False, repr=False
    )
    diagnostics: tuple[Diagnostic, ...] = field(init=False, repr=False)

    def __post_init__(self) -> None:
        if type(self.semantic_result) is not ProjectSemanticResult or (
            self.semantic_result.compilation_mode
            is not ProjectCompilationMode.EXPLICIT_MODULES
        ):
            raise TypeError("Completed Project semantics require exact concrete roots.")
        source_diagnostics = _source_connector_diagnostics(self.semantic_result)
        verification = _build_phase62_verification(self.semantic_result)
        join_conditions = build_project_join_conditions(
            verification.root.join_regions.uses
        )
        completion = build_project_completion(verification)
        filters = build_project_joined_row_filters(completion)
        qualifies = build_project_joined_tail(filters)
        effective_outputs = build_project_effective_output_completion(
            completion,
            qualifies,
            join_conditions=join_conditions,
        )
        object.__setattr__(self, "verification", verification)
        object.__setattr__(self, "completion", completion)
        object.__setattr__(self, "effective_outputs", effective_outputs)
        object.__setattr__(
            self, "row_references", _completed_row_references(effective_outputs)
        )
        object.__setattr__(
            self, "order_facts", _completed_order_facts(effective_outputs)
        )
        operative = effective_outputs.operative_conditions
        if operative is None:
            raise ValueError(
                "Completed roots lost their operative condition authority."
            )
        object.__setattr__(self, "join_conditions", operative)
        reported = (
            *_final_diagnostics(
                self.semantic_result,
                effective_outputs,
                retired=(
                    *(
                        diagnostic
                        for admission in effective_outputs.join_admissions
                        for diagnostic in admission.diagnostics
                    ),
                    *completed_set_admission_diagnostics(effective_outputs),
                ),
                shapes=(
                    verification.root.base_relational.origins.value_fds.row_keys.shape_diagnostics
                ),
                orders=self.order_facts,
            ),
            *source_diagnostics,
        )
        ordered = ordered_value_project_diagnostics(self.semantic_result, reported)
        object.__setattr__(
            self,
            "diagnostics",
            (
                # A fallback without a cause adds nothing beside an order
                # proof's error inside its relation (a `let:` order key), as
                # beside an earlier stage's (`_final_diagnostics`).
                *_in_source_order(
                    [
                        diagnostic
                        for diagnostic in reported
                        if not _bare_fallback_beside(
                            diagnostic, (error for _, error in ordered)
                        )
                    ],
                    ordered,
                ),
                *query_parameter_semantic_diagnostics(
                    self.semantic_result.module_relation_resolutions,
                    self.semantic_result.module_catalogs,
                    # Every concrete input, VALUES bodies included, names its
                    # fields; an entry kind with no schema reader fails closed.
                    {
                        entry.owner: frozenset(
                            project_final_outputs._entry_schema(entry).fields
                        )
                        for entry in effective_outputs.entries
                        if not isinstance(
                            entry,
                            (
                                ProjectEffectiveOutputTerminal,
                                ProjectEffectiveOutputCompletionTerminal,
                            ),
                        )
                    },
                ),
            ),
        )


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectConcreteCompletedSemanticResult:
    """One exact completed Project semantic chain and final diagnostic boundary."""

    roots: _ProjectCompletedSemanticRoots = field(
        repr=False,
        compare=False,
        hash=False,
    )
    single_match_requests: tuple[ProjectSingleMatchRequest, ...] = field(
        default=(), repr=False
    )
    single_matches: ProjectSingleMatchSet = field(init=False, repr=False)
    semantic_result: ProjectSemanticResult = field(init=False, repr=False)
    verification: ProjectPhase62VerificationResult = field(init=False, repr=False)
    completion: ProjectCompletion = field(init=False, repr=False)
    effective_outputs: ProjectEffectiveOutputCompletion = field(
        init=False,
        repr=False,
    )
    diagnostics: tuple[Diagnostic, ...] = field(init=False)
    ok: bool = field(init=False)

    def __post_init__(self) -> None:
        if type(self.roots) is not _ProjectCompletedSemanticRoots:
            raise TypeError("Completed Project result requires one exact root chain.")
        semantic_result = self.roots.semantic_result
        verification = self.roots.verification
        completion = self.roots.completion
        effective_outputs = self.roots.effective_outputs
        # Producers may restate one diagnostic for the same source occurrence
        # (an unknown direct field, a JOIN condition error that its relation
        # also reports, or a read in a comparison chain's inner operand, for
        # one); the public result reports each value once, in first-occurrence
        # order.
        diagnostics = _with_untyped_null_warnings(
            tuple(module.path for module in semantic_result.modules),
            self.roots.effective_outputs,
            _without_latest_rows(
                semantic_result, tuple(dict.fromkeys(self.roots.diagnostics))
            ),
        )
        single_matches = ProjectSingleMatchSet(
            root=effective_outputs, requests=self.single_match_requests
        )
        retained_ids = {id(diagnostic) for diagnostic in diagnostics}
        diagnostics = (
            *diagnostics,
            *(
                diagnostic
                for diagnostic in single_matches.diagnostics
                if id(diagnostic) not in retained_ids
            ),
        )
        object.__setattr__(self, "single_matches", single_matches)
        entries_are_concrete = all(
            type(entry)
            in {
                ProjectExistingEffectiveOutput,
                ProjectCompletedEffectiveOutput,
                ProjectCompletedSetOutput,
                ProjectCompletedValuesOutput,
            }
            for entry in effective_outputs.entries
        )
        object.__setattr__(self, "semantic_result", semantic_result)
        object.__setattr__(self, "verification", verification)
        object.__setattr__(self, "completion", completion)
        object.__setattr__(self, "effective_outputs", effective_outputs)
        object.__setattr__(
            self, "diagnostics", _named_calls(semantic_result, diagnostics)
        )
        object.__setattr__(
            self,
            "ok",
            entries_are_concrete
            and not any(
                diagnostic.severity is Severity.ERROR for diagnostic in diagnostics
            ),
        )


type ProjectCompletedSemanticResult = (
    ProjectConcreteCompletedSemanticResult | ProjectNonConcreteCompletedSemanticResult
)


def _with_untyped_null_warnings(
    module_paths: tuple[str, ...],
    effective_outputs: ProjectEffectiveOutputCompletion,
    diagnostics: tuple[Diagnostic, ...],
) -> tuple[Diagnostic, ...]:
    """``diagnostics`` with PIE-S2385 at each output of a relation without an
    error that its completion typed by `untyped_null_type` (the field's
    ``untyped_null`` provenance: `None`, `-None`, `amount + (-None)` or
    `same_value(coalesce(None, None), amount)`), which project SQL emission
    refuses on every target, as a single file warns where its emission
    refuses one; that includes a relation replayed for a JOIN or
    set-operation reader. Each is placed before the first later diagnostic
    of its module, or, in a module with none, before the first diagnostic of
    a later module in ``module_paths`` (selected-module) order; the others
    keep their order."""

    from pietto._project.model import ProjectResolvedTypeKind

    rank: dict[str | None, int] = {
        path: index for index, path in enumerate(module_paths)
    }
    result = list(diagnostics)
    for entry in effective_outputs.entries:
        if type(entry) is ProjectExistingEffectiveOutput:
            schema = entry.fragment.semantic_facts.state.schema
        elif type(entry) is ProjectCompletedEffectiveOutput and (
            type(entry.root) is project_final_outputs.ProjectConcreteNoJoinReplay
        ):
            schema = entry.schema
        else:
            continue
        definition = entry.owner.definition
        if (
            not isinstance(definition, (TableDef, QueryDef))
            or schema is None
            or schema.is_unknown
            or any(
                diagnostic.severity is Severity.ERROR
                and diagnostic.location is not None
                and _within(diagnostic.location, definition.span)
                for diagnostic in diagnostics
            )
        ):
            continue
        for item in definition.select_items:
            field = None if item.alias is None else schema.fields.get(item.alias)
            provenance = None if field is None else field.provenance
            if (
                field is None
                or provenance is None
                or provenance.location is None
                or not provenance.untyped_null
            ):
                continue
            location = provenance.location
            untyped = field.resolved_type.kind is ProjectResolvedTypeKind.UNKNOWN
            warning = Diagnostic(
                code="PIE-S2385",
                severity=Severity.WARNING,
                message=(
                    "Project SQL emission is unavailable because "
                    f"`{field.name}` "
                    + (
                        "is an untyped all-None output"
                        if untyped
                        else "reads an untyped all-None value"
                    )
                    + "; this warning does not change check's exit status, but "
                    "emit-sql will refuse this relation."
                ),
                location=location,
            )
            same = [
                (index, diagnostic.location)
                for index, diagnostic in enumerate(result)
                if diagnostic.location is not None
                and diagnostic.location.path == location.path
            ]
            later = [
                index
                for index, other in same
                if (other.line, other.column) > (location.line, location.column)
            ]
            if later:
                position = later[0]
            elif same:
                position = same[-1][0] + 1
            else:
                module = rank.get(location.path, len(rank))
                position = next(
                    (
                        index
                        for index, diagnostic in enumerate(result)
                        if diagnostic.location is not None
                        and rank.get(diagnostic.location.path, -1) > module
                    ),
                    len(result),
                )
            result.insert(position, warning)
    return tuple(result)


def _entry_error_diagnostics(
    entry: ProjectEffectiveOutputCompletionEntry,
) -> tuple[Diagnostic, ...]:
    retained: list[Diagnostic] = []
    retained_ids: set[int] = set()
    token = _VISITED_CARRIERS.set({})
    try:
        walked = _diagnostics_from_carrier(entry)
    finally:
        _VISITED_CARRIERS.reset(token)
    for diagnostic in walked:
        if diagnostic.severity is Severity.ERROR and id(diagnostic) not in retained_ids:
            retained.append(diagnostic)
            retained_ids.add(id(diagnostic))
    return tuple(retained)


# Carriers already walked by the current identity-deduplicating projection,
# kept alive so that no identity is reused. The authority graph shares upstream
# entries, so a layered chain reaches one carrier along exponentially many
# paths; a repeat visit only repeats diagnostics that its first, already
# finished visit returned.
_VISITED_CARRIERS: contextvars.ContextVar[dict[int, object] | None] = (
    contextvars.ContextVar("_VISITED_CARRIERS", default=None)
)


def _diagnostics_from_carrier(carrier: object | None) -> tuple[Diagnostic, ...]:
    """Project exact diagnostics from the closed terminal authority graph."""

    if carrier is None:
        return ()
    visited = _VISITED_CARRIERS.get()
    if visited is not None:
        if id(carrier) in visited:
            return ()
        visited[id(carrier)] = carrier
    if isinstance(carrier, ProjectSetFailure):
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.scope.base_entry),
            *_diagnostics_from_carrier(carrier.blockers),
        )
    if isinstance(carrier, ProjectResolvedSetOperand):
        return carrier.diagnostics
    if type(carrier) is ProjectCurrentJoinInputFailure:
        return _diagnostics_from_carrier(carrier.blockers)
    if type(carrier) is ProjectJoinCondition:
        return carrier.diagnostics
    if type(carrier) is tuple:
        return tuple(
            diagnostic
            for item in carrier
            for diagnostic in _diagnostics_from_carrier(item)
        )
    if type(carrier) is ProjectEffectiveOutputTerminal:
        cycle_diagnostics = (
            ()
            if carrier.cycle_blocker is None
            else tuple(
                diagnostic
                for cycle in carrier.cycle_blocker.cycles
                for diagnostic in cycle.diagnostics
            )
        )
        return (
            *cycle_diagnostics,
            *_diagnostics_from_carrier(carrier.fragment.semantic_facts),
            *_diagnostics_from_carrier(carrier.joined_completion),
            *_diagnostics_from_carrier(carrier.pending_entries),
        )
    if type(carrier) is ProjectEffectiveOutputCompletionTerminal:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.blocker),
            *_diagnostics_from_carrier(carrier.joined_qualify),
            *_diagnostics_from_carrier(carrier.replay_root),
            *_diagnostics_from_carrier(carrier.upstream_entry),
        )
    if type(carrier) is project_final_outputs.ProjectNoJoinReplayRoot:
        return _diagnostics_from_carrier(carrier.blocker)
    if type(carrier) is (
        module_semantic_fact_preservation.ProjectModuleRelationSemanticFacts
    ):
        return (
            *carrier.helper_diagnostics,
            *_ordinary_row_diagnostics(
                carrier, _diagnostics_from_carrier(carrier.window_outputs)
            ),
            *_diagnostics_from_carrier(carrier.aggregate_grouped_clause_readiness),
        )
    if type(carrier) is (
        module_semantic_fact_preservation.ProjectModuleWindowOutputFact
    ):
        return carrier.diagnostics

    if type(carrier) is project_joined_row_semantics.ProjectConcreteJoinedRowSemantics:
        return _diagnostics_from_carrier(carrier.namespaces)
    if (
        type(carrier)
        is project_joined_row_semantics.ProjectNonConcreteJoinedRowSemantics
    ):
        return _diagnostics_from_carrier(carrier.namespaces)
    if type(carrier) is project_scalar_namespaces.ProjectConcreteJoinedLetNamespaces:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.values),
        )
    if type(carrier) is project_scalar_namespaces.ProjectNonConcreteJoinedLetNamespaces:
        return carrier.diagnostics
    if type(carrier) is project_scalar_namespaces.ProjectJoinedLetValue:
        return carrier.diagnostics
    if type(carrier) is (
        project_scalar_namespaces.ProjectConcreteJoinedNamespaceExpression
    ):
        return carrier.diagnostics
    if type(carrier) is (
        project_scalar_namespaces.ProjectNonConcreteJoinedNamespaceExpression
    ):
        return carrier.diagnostics

    if type(carrier) is project_joined_row_filter.ProjectConcreteJoinedRowFilter:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.expression_analysis),
        )
    if type(carrier) is project_joined_row_filter.ProjectNonConcreteJoinedRowFilter:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.expression_analysis),
        )
    if type(carrier) is project_joined_aggregation.ProjectConcreteJoinedAggregation:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.input_filter),
            *_diagnostics_from_carrier(carrier.satisfying),
        )
    if type(carrier) is project_joined_aggregation.ProjectNonConcreteJoinedAggregation:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.input_filter),
            *_diagnostics_from_carrier(carrier.group_key_results),
            *_diagnostics_from_carrier(carrier.aggregate_results),
            *_diagnostics_from_carrier(carrier.selected_output_issues),
            *_diagnostics_from_carrier(carrier.satisfying),
        )
    if type(carrier) is project_joined_aggregation.ProjectJoinedGroupKeyIssue:
        return carrier.diagnostics
    if type(carrier) is project_joined_aggregation.ProjectJoinedAggregateIssue:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.argument_analysis),
        )
    if type(carrier) is project_joined_aggregation.ProjectJoinedSelectedOutputIssue:
        return carrier.diagnostics
    if type(carrier) is project_joined_aggregation.ProjectJoinedSatisfyingAnalysis:
        return carrier.diagnostics

    if type(carrier) is project_joined_windows.ProjectConcreteJoinedWindowStage:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.input_aggregation),
            *_diagnostics_from_carrier(carrier.computations),
        )
    if type(carrier) is project_joined_windows.ProjectNonConcreteJoinedWindowStage:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.input_aggregation),
            *_diagnostics_from_carrier(carrier.attempts),
        )
    if type(carrier) is project_joined_windows.ProjectConcreteWindowComputation:
        return carrier.diagnostics
    if type(carrier) is project_joined_windows.ProjectNonConcreteWindowComputation:
        return carrier.diagnostics
    if (
        type(carrier)
        is project_joined_windows.ProjectNonConcreteHiddenWindowComputation
    ):
        return ()

    if type(carrier) is project_joined_qualify.ProjectConcreteJoinedQualify:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.window_stage),
            *_diagnostics_from_carrier(carrier.hidden_computations),
        )
    if type(carrier) is project_joined_qualify.ProjectNonConcreteJoinedQualify:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.window_stage),
            *_diagnostics_from_carrier(carrier.hidden_attempts),
        )
    if type(carrier) is project_joined_qualify._ProjectQualifyPredicateAnalysis:
        return carrier.diagnostics

    if type(carrier) is project_final_outputs.ProjectNoJoinScalarExpression:
        return carrier.diagnostics
    if type(carrier) is project_final_outputs.ProjectConcreteNoJoinWhere:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.expression_analysis),
        )
    if type(carrier) is project_final_outputs.ProjectNoJoinHiddenWindowComputation:
        return carrier.diagnostics
    if type(carrier) is project_final_outputs.ProjectNoJoinQualify:
        return (
            *_diagnostics_from_carrier(carrier.predicate),
            *_diagnostics_from_carrier(carrier.hidden_attempts),
        )
    if type(carrier) is project_final_outputs.ProjectNonConcreteRelationOrdering:
        return (
            *carrier.diagnostics,
            *_diagnostics_from_carrier(carrier.blocker),
        )
    if type(carrier) is project_final_outputs.ProjectNonConcreteRelationLimit:
        return carrier.diagnostics
    if type(carrier) is let_scope_facts.ProjectRelationLetScopeFacts:
        return carrier.diagnostics
    if (
        type(carrier)
        is aggregate_grouped_clause_facts.ProjectAggregateGroupedClauseReadiness
    ):
        return carrier.diagnostics
    return ()


_BARE_FALLBACK = "Project relation semantic completion is unavailable: "


def _in_source_order(
    reported: list[Diagnostic], ordered: Iterable[tuple[Span, Diagnostic]]
) -> list[Diagnostic]:
    """``reported`` with each of ``ordered`` just before the first diagnostic
    inside its relation's span listed after every one there that precedes it
    in source, else last, as in `0.2.0`: a single file lists an order proof's
    error among its relation's in source order."""

    for span, diagnostic in ordered:
        assert diagnostic.location is not None
        here = (diagnostic.location.line, diagnostic.location.column)
        inside = [
            (index, (item.location.line, item.location.column) < here)
            for index, item in enumerate(reported)
            if item.location is not None
            and item.location.path == span.path
            and (span.line, span.column)
            <= (item.location.line, item.location.column)
            < (span.end_line, span.end_column)
        ]
        last = max((index for index, earlier in inside if earlier), default=-1)
        reported.insert(
            next((index for index, _ in inside if index > last), len(reported)),
            diagnostic,
        )
    return reported


def _bare_fallback_beside(diagnostic: Diagnostic, errors: Iterable[Diagnostic]) -> bool:
    """Whether ``diagnostic`` is a relation's fallback without a cause and
    one of ``errors`` lies inside that relation."""

    location = diagnostic.location
    return (
        location is not None
        and diagnostic.code == "PIE-S2333"
        and diagnostic.message.startswith(_BARE_FALLBACK)
        and "(" not in diagnostic.message
        and any(
            error.location is not None
            and error.location.path == location.path
            and (location.line, location.column)
            <= (error.location.line, error.location.column)
            < (location.end_line, location.end_column)
            for error in errors
        )
    )


def _fallback_diagnostic(entry: ProjectEffectiveOutputCompletionEntry) -> Diagnostic:
    if type(entry) not in {
        ProjectEffectiveOutputTerminal,
        ProjectEffectiveOutputCompletionTerminal,
    }:
        raise TypeError("Project completion fallback requires an exact terminal.")
    definition = entry.owner.definition
    if type(definition) not in {
        SourceDef,
        TableDef,
        QueryDef,
        ValuesRelationDef,
        TableFunctionRelationDef,
    }:
        raise TypeError("Project completion diagnostic requires a relation definition.")
    span = definition.span
    name = entry.owner.identity.declared_name
    # A source without a shape stops only itself; say what it needs.
    cause = (
        f" (source {name} has no shape, which a project needs to type its rows:"
        f" write `source {name}: <shape> = ...`)"
        if type(definition) is SourceDef
        and cast(SourceDef, definition).shape_name is None
        else _fanout_cause(entry)
    )
    return Diagnostic(
        code="PIE-S2333",
        severity=Severity.ERROR,
        message=f"{_BARE_FALLBACK}{name}{cause}",
        location=SourceLocation(
            path=span.path,
            line=span.line,
            column=span.column,
            end_line=span.end_line,
            end_column=span.end_column,
        ),
    )


def _join_causes(
    entry: ProjectEffectiveOutputCompletionEntry,
    conditions: ProjectJoinConditionSet | ProjectJoinConditionCompletion | None,
    nested: ProjectNestedRelationFactSet | None = None,
) -> tuple[tuple[JoinClause, str], ...]:
    """Name what each JOIN without `on` needs once its target is concrete.

    A declared relationship never joins by itself: only an `on` matches the
    rows of such a JOIN, so it names the inputs it would match. An Unnest
    occurrence whose field is typed is such a target too: like a table
    function's, its rows are complete only when completion reads them
    (D-S05-1), and its JOIN binds it by identity.
    """
    typed_unnests = (
        ()
        if nested is None
        else tuple(
            fact.occurrence
            for fact in nested.unnest_inputs
            if fact.nested_type is not None
        )
    )
    if conditions is None:
        return ()
    uses = conditions.uses
    found: list[tuple[JoinClause, str]] = []
    for ledger in uses.ledgers:
        if ledger.owner is not entry.owner:
            continue
        for use in ledger.uses:
            if project_relationship_uses.project_join_mode(use.clause) in {
                "M3",
                "M5",
            }:
                matching = tuple(
                    condition
                    for condition in conditions.entries
                    if condition.use is use
                )
                if len(matching) != 1:
                    raise ValueError(
                        "Named JOIN diagnostics require one exact operative condition."
                    )
                condition = matching[0]
                environment = condition.environment
                if (
                    condition.ledger is not ledger
                    or len(environment.source_candidates) != 1
                    or environment.source_candidates[0] is not ledger.bindings[0]
                    or not environment.bindings
                    or environment.bindings[-1] is not use.target_binding
                ):
                    raise ValueError(
                        "Named JOIN diagnostics lost their explicit input scope."
                    )
                # Terminal/resolution/condition errors remain in _final_diagnostics,
                # including its fallback for an unavailable input with no own error.
                continue
            target = use.target_binding.target
            if use.target_binding.output is None and not (
                target is not None
                and target.target_occurrence.unnest is not None
                and project_declaration_occurrence_identity(target.target_occurrence)
                in typed_unnests
            ):
                continue
            names = tuple(
                binding.name
                for binding in project_relationship_uses.project_join_visible_bindings(
                    ledger, use
                )
            )
            found.append(
                (
                    use.clause,
                    missing_on_message(names[0], use.clause.target_binding_name)
                    if use.clause.asof and names
                    else f"JOIN {use.clause.target_binding_name}: write `on` with the "
                    f"condition that matches {_or_list(names)} to "
                    f"{use.clause.target_relation_name}",
                )
            )
    return tuple(found)


def _join_cause_diagnostic(
    entry: ProjectEffectiveOutputCompletionEntry, clause: JoinClause, cause: str
) -> Diagnostic:
    """PIE-S2333 at a JOIN without `on`, with its cause."""
    span = clause.span
    return Diagnostic(
        code="PIE-S2333",
        severity=Severity.ERROR,
        message=(
            "Project relation semantic completion is unavailable: "
            f"{entry.owner.identity.declared_name} ({cause})"
        ),
        location=SourceLocation(
            path=span.path,
            line=span.line,
            column=span.column,
            end_line=span.end_line,
            end_column=span.end_column,
        ),
    )


def _or_list(names: tuple[str, ...]) -> str:
    return names[0] if len(names) == 1 else f"{', '.join(names[:-1])} or {names[-1]}"


def _refused_aggregation(
    entry: ProjectEffectiveOutputCompletionEntry,
) -> project_joined_aggregation.ProjectNonConcreteJoinedAggregation | None:
    """This relation's own joined aggregation when it is refused; a relation
    that merely reads a refused one has none."""

    qualify = (
        entry.joined_qualify
        if type(entry) is ProjectEffectiveOutputCompletionTerminal
        else None
    )
    if type(qualify) is not project_joined_qualify.ProjectNonConcreteJoinedQualify:
        return None
    stage = qualify.window_stage
    if type(stage) is not project_joined_windows.ProjectNonConcreteJoinedWindowStage:
        return None
    aggregation = stage.input_aggregation
    if (
        type(aggregation)
        is not project_joined_aggregation.ProjectNonConcreteJoinedAggregation
    ):
        return None
    return aggregation


def _fanout_cause(entry: ProjectEffectiveOutputCompletionEntry) -> str:
    """Name the JOINs that may repeat this relation's own aggregate rows.

    Only the relation whose own joined aggregation is refused for fan-out
    gets the clause; a relation that merely reads it keeps the bare message.
    """

    aggregation = _refused_aggregation(entry)
    # Fan-out is the refusal's root only when no other issue precedes it in
    # `ProjectNonConcreteJoinedAggregation`'s reason ladder; a mixed
    # projection (PIE-S2312) reports its fan-out at each aggregate instead.
    if aggregation is None or aggregation.reason is not (
        project_joined_aggregation.ProjectJoinedAggregationNonConcreteReason.AGGREGATE_ALGEBRA_REQUIRED
    ):
        return ""
    risky = _fanout_linkages(aggregation)
    clause = _fanout_clause(risky) if risky else _REPEATED_ROWS
    # PIE-S2333 names a cause only when it names a JOIN or a remedy.
    return "" if clause == _REPEATED_ROWS else f" ({clause})"


def _fanout_linkages(
    aggregation: project_joined_aggregation.ProjectNonConcreteJoinedAggregation,
) -> tuple[project_joined_aggregation.ProjectJoinedAggregateGrainLinkage, ...]:
    """The aggregates that may read rows a JOIN repeats, in SELECT order: those
    whose grain linkage has a multiplicity exposure, which
    `ProjectJoinedAggregateGrainLinkage` holds exactly when that linkage
    requires aggregate algebra, the requirement that refuses the aggregate."""

    return tuple(
        linkage
        for linkage in aggregation.grain_linkages
        if linkage.multiplicity_exposures
    )


def _entry_and_mixed_aggregate_diagnostics(
    entry: ProjectEffectiveOutputCompletionEntry,
    read_types: Mapping[Expression, ValueType] | None,
    completion: ProjectCompletion,
) -> tuple[Diagnostic, ...]:
    """The entry's own errors with `_mixed_aggregate_diagnostics` and
    `_twin_diagnostics` merged in source order. A single file sorts its
    diagnostics by position, then code (`analyzer._diagnostic_order`), so
    when either reports any, and the entry's own errors and those are all
    located in one file, they are sorted that way: a repeated dotted item's
    PIE-S2102 then precedes its PIE-S2305. Otherwise the merge order
    stands."""

    own = _entry_error_diagnostics(entry)
    mixed = (
        *_mixed_aggregate_diagnostics(entry, read_types),
        *_twin_diagnostics(entry, read_types, completion),
    )
    merged = module_semantic_fact_preservation.merge_in_source_order(own, mixed)
    paths = {
        diagnostic.location.path
        for diagnostic in merged
        if diagnostic.location is not None
    }
    if (
        not mixed
        or any(diagnostic.location is None for diagnostic in merged)
        or len(paths) > 1
    ):
        return merged
    return tuple(sorted(merged, key=_diagnostic_order))


def _twin_diagnostics(
    entry: ProjectEffectiveOutputCompletionEntry,
    read_types: Mapping[Expression, ValueType] | None,
    completion: ProjectCompletion,
) -> tuple[Diagnostic, ...]:
    """The errors of the clauses after a refused WHERE or `let:` clause, as
    the relation's twin analysed past it reports them, which a single file
    reports beside that refusal."""

    twin = (
        entry.twin
        if type(entry) is ProjectEffectiveOutputCompletionTerminal
        else project_final_outputs.joined_let_twin(completion, entry)
    )
    if type(twin) is not ProjectEffectiveOutputCompletionTerminal:
        return ()
    qualify = twin.joined_qualify
    namespace = (
        None
        if qualify is None
        else qualify.window_stage.input_aggregation.input_filter.namespace
    )
    # As in a single file, a read of a binding that PIE-S2329 refuses is no
    # unknown field anywhere, and one of any refused binding in an ANY
    # predicate reports nothing.
    rejected = frozenset() if namespace is None else namespace.rejected
    refused = frozenset() if namespace is None else namespace.refused_names
    return tuple(
        diagnostic
        for diagnostic in _entry_and_mixed_aggregate_diagnostics(
            twin, read_types, completion
        )
        if diagnostic.code != "PIE-S2102"
        or not (
            any(
                diagnostic.message == f"Unknown field: {name}"
                or diagnostic.message.startswith(f"Unknown field: {name};")
                for name in rejected
            )
            or any(
                diagnostic.message
                == f"Unknown or unavailable field in ANY predicate: {name}"
                for name in refused
            )
        )
    )


def _mixed_aggregate_diagnostics(
    entry: ProjectEffectiveOutputCompletionEntry,
    read_types: Mapping[Expression, ValueType] | None,
) -> tuple[Diagnostic, ...]:
    """What a single file also reports of a JOIN relation whose aggregate is
    mixed with another projection without GROUP BY (PIE-S2312), which stops
    it before its fan-out refusal, its other SELECT items, its QUALIFY and
    its ORDER BY: a PIE-S2381 at each aggregate that may read rows a JOIN
    repeats, naming what the fan-out cause names of that aggregate alone,
    unless a read fails there, and the errors of those SELECT items, windows,
    QUALIFY and ORDER BY keys, in a single file's order: by position, then by
    code."""

    aggregation = _refused_aggregation(entry)
    if aggregation is None or not any(
        issue.kind
        is project_joined_aggregation.ProjectJoinedSelectedOutputIssueKind.MIXED_GLOBAL_ROW_PROJECTION
        for issue in aggregation.selected_output_issues
    ):
        return ()
    found, read_fails = project_final_outputs.mixed_aggregate_diagnostics(
        aggregation, read_types
    )
    fanout: list[Diagnostic] = []
    # The aggregates whose fan-out `_fanout_cause` names when it is the
    # refusal's root; here PIE-S2312 is.
    for linkage in () if read_fails else _fanout_linkages(aggregation):
        # A cause that names no JOIN and no remedy is the bare one, as a
        # single file's PIE-S2381 states it, with its two-level route.
        cause = _fanout_clause((linkage,))
        span = linkage.aggregate.call.span
        fanout.append(
            Diagnostic(
                code="PIE-S2381",
                severity=Severity.ERROR,
                message=cause[0].upper() + cause[1:] + TWO_LEVEL_ROUTE,
                location=SourceLocation(
                    path=span.path,
                    line=span.line,
                    column=span.column,
                    end_line=span.end_line,
                    end_column=span.end_column,
                ),
            )
        )
    return tuple(
        sorted(
            (*fanout, *found),
            key=lambda item: (item.location.line, item.location.column, item.code),
        )
    )


type _Factors = frozenset[project_grain.ProjectGrainFactorIdentity]
type _Dependency = tuple[_Factors, _Factors]

_REPEATED_ROWS = "an aggregate may read rows that a JOIN repeats"


def _fanout_clause(
    risky: tuple[project_joined_aggregation.ProjectJoinedAggregateGrainLinkage, ...],
) -> str:
    """Name the repeating JOINs and only remedies the grain engine accepts,
    as the bare text of the fan-out cause: `_REPEATED_ROWS` alone when it
    names no JOIN and no remedy.

    Every remedy is checked with the engine's own dependency closure: applied
    alone, it must bring each refused aggregate's closure to the full JOIN
    grain. A group key is offered only for an input that has a strict key or
    is a source. A remedy that cannot be derived this way is left out.
    """

    from pietto._project.existence_values import ProjectAnyField

    region = risky[0].multifact_region
    index = region.grain_index
    joins = region.region.joins
    final_grain = risky[0].final_grain
    final = frozenset(final_grain.active)
    # Each refused aggregate's seed with the dependencies only it may use.
    seeds = tuple(
        (
            frozenset(linkage.combined_seed.factors),
            tuple(
                (frozenset(fact.determinants), frozenset(fact.dependents))
                for fact in project_joined_aggregation.orphan_free_dependencies(
                    linkage.aggregate
                )
            ),
        )
        for linkage in risky
    )

    def closure(factors: _Factors, extra: tuple[_Dependency, ...] = ()) -> _Factors:
        current = factors
        while True:
            closed = frozenset(
                project_grain.grain_dependency_closure(
                    index, project_multifact._factor_set(index, tuple(current))
                ).factors
            )
            grown = closed.union(*(rhs for lhs, rhs in extra if lhs <= closed))
            if grown == closed:
                return closed
            current = grown

    def localized(properties, use) -> _Factors:
        # The factors a strict key of this input protects (the engine's law);
        # an input the final grain does not carry (a SEMI or ANTI target)
        # protects nothing and fails closed to no factors.
        try:
            return frozenset(
                project_multifact._localized_input_factors(
                    grain=properties.grain,
                    introduction_use=use,
                    final_grain=final_grain,
                )
            )
        except ValueError:
            return frozenset()

    def source_shape(
        binding: project_relationship_uses.ProjectRelationBindingOccurrence,
    ) -> str | None:
        # A key can be declared only on a source, through its shape.
        target = binding.target
        if target is None or type(target.target_occurrence.definition) is not (
            SourceDef
        ):
            return None
        return target.target_occurrence.identity.declared_name

    def source_bindings(join):
        condition = join.condition
        read = {
            id(reference.target.binding)
            for reference in condition.references
            if reference.target is not None
            and reference.target.binding is not condition.use.target_binding
        }
        read.update(
            id(field.binding)
            for equality in condition.mandatory_equalities
            for field in (equality.left, equality.right)
            if field.binding is not condition.use.target_binding
        )
        # ANY is opaque to scalar references; its checked captures own outer reads.
        pending = list(reversed(condition.environment.existence_values))
        while pending:
            value = pending.pop()
            read.update(
                id(target.binding)
                for capture in value.captures
                if type(target := capture.target) is ProjectAnyField
                and target.binding is not condition.use.target_binding
            )
            pending.extend(reversed(value.nested))
        # Repeated reads share one binding edge; every distinct prior input remains.
        return tuple(
            binding
            for binding in condition.environment.bindings[:-1]
            if any(binding is prior for prior, _field in join.left_fields)
            and id(binding) in read
        )

    # Each named row input (the FROM binding and every JOIN binding), its
    # binding and its factors.
    from_binding = joins[0].condition.ledger.bindings[0]
    inputs: dict[
        str, tuple[project_relationship_uses.ProjectRelationBindingOccurrence, _Factors]
    ] = {
        from_binding.name: (
            from_binding,
            localized(joins[0].left_input, joins[0].input_uses[0]),
        )
    }
    edges = []
    disconnected = set()
    for join in joins:
        target = localized(join.right_input, join.input_uses[1])
        source_inputs = source_bindings(join)
        if not source_inputs:
            disconnected.add(join)
            source_inputs = tuple(
                binding
                for binding in join.condition.environment.bindings[:-1]
                if any(binding is prior for prior, _field in join.left_fields)
            )
        sources = tuple(
            inputs[binding.name][1]
            for binding in source_inputs
            if binding.name in inputs and inputs[binding.name][0] is binding
        )
        inputs[join.use.target_binding.name] = (join.use.target_binding, target)
        edges.extend((join, source, target) for source in sources)

    def grouped(picked: tuple[str, ...]) -> bool:
        protected = frozenset().union(*(inputs[name][1] for name in picked))
        return all(final <= closure(seed | protected, own) for seed, own in seeds)

    keyed = tuple(
        name
        for name, (binding, factors) in inputs.items()
        if factors
        and (
            source_shape(binding) is not None
            or (
                binding.output is not None
                and any(
                    key.strength is project_row_keys.ProjectRowUniquenessStrength.STRICT
                    for key in binding.output.keys
                )
            )
        )
    )
    # An `on` equality proves only the keys its condition can match, so only
    # a source or a query that keeps a key among its outputs is named.
    matchable = {
        id(binding)
        for join in joins
        for binding, properties in join.condition.match_inputs
        if properties.keys or source_shape(binding) is not None
    }
    picked = tuple(name for name in keyed if id(inputs[name][0]) in matchable)
    if grouped(picked):
        for name in picked:
            if grouped(rest_names := tuple(item for item in picked if item != name)):
                picked = rest_names
    else:
        picked = ()

    repeating = tuple(
        join
        for join in joins
        if (
            any(
                exposure.join is join
                for linkage in risky
                for exposure in linkage.multiplicity_exposures
            )
            if join in disconnected
            else any(
                source
                and target
                and any(
                    (source <= (reached := closure(seed, own))) != (target <= reached)
                    for seed, own in seeds
                )
                for edge, source, target in edges
                if edge is join
            )
        )
    )
    repeated = tuple(f"JOIN {join.use.target_binding.name}" for join in repeating)
    if repeating and all(join.use.clause.asof for join in repeating):
        # An asof JOIN already matches its keys in `on`.
        picked = ()
    remedies = []
    others = (
        "use `any(...)` for an input that only filters rows, or "
        "aggregate in a separate query first"
    )
    if picked:
        # A picked input whose key an `on` already matches needs no new match.
        # Where that JOIN NULL-extends the other side of the match (LEFT for
        # an earlier input, RIGHT or FULL for its own input), the match holds
        # only on rows the JOIN matched: the aggregate reads the rows it keeps
        # without a match. Nothing proves a FULL JOIN's match of an earlier
        # input's key, so an input only such JOINs match is not named. A LEFT
        # JOIN that keeps every row a refused aggregate reads without a match
        # (`unmatched_only_joins`) matches nothing there and proves no key.
        unmatched_only = frozenset().union(
            *(
                project_joined_aggregation.unmatched_only_joins(linkage.aggregate)
                for linkage in risky
            )
        )
        to_match: list[str] = []
        unmatched: set[int] = set()
        for name in picked:
            binding = inputs[name][0]
            matching = tuple(
                (position, join)
                for position, join in enumerate(joins)
                if position not in unmatched_only
                and any(
                    proof.binding is binding for proof in join.condition.key_matches
                )
            )
            outer = tuple(
                position
                for position, join in matching
                if (
                    join.kind is AuthoredJoinKind.LEFT
                    and binding is not join.use.target_binding
                )
                or (
                    join.kind in {AuthoredJoinKind.RIGHT, AuthoredJoinKind.FULL}
                    and binding is join.use.target_binding
                )
            )
            if outer:
                unmatched.update(outer)
            elif not matching or not all(
                join.kind is AuthoredJoinKind.FULL
                and binding is not join.use.target_binding
                for _, join in matching
            ):
                to_match.append(name)
        parts = []
        if to_match:
            # Grouping by such a key would pass too, but would change the
            # result's grain, so the remedies keep the authored GROUP BY.
            noun = "a unique key" if len(to_match) == 1 else "unique keys"
            parts.append(f"match {noun} of {_and_list(tuple(to_match))} in `on`")
        if unmatched:
            names = tuple(
                f"JOIN {join.use.target_binding.name}"
                for position, join in enumerate(joins)
                if position in unmatched
            )
            verb = "keeps" if len(names) == 1 else "keep"
            parts.append(f"read no row that {_and_list(names)} {verb} without a match")
        remedies.append(", ".join((*parts, others)))
    elif grouped(keyed):
        remedies.append(others)
    cause = (
        f"an aggregate may read rows repeated by {_and_list(tuple(dict.fromkeys(repeated)))}"
        if repeated
        else _REPEATED_ROWS
    )
    return f"{cause}{'; ' + ', or '.join(remedies) if remedies else ''}"


def _and_list(names: tuple[str, ...]) -> str:
    return names[0] if len(names) == 1 else f"{', '.join(names[:-1])} and {names[-1]}"


def _ordinary_row_diagnostics(
    facts: module_semantic_fact_preservation.ProjectModuleRelationSemanticFacts,
    windows: tuple[Diagnostic, ...] = (),
) -> tuple[Diagnostic, ...]:
    """Each carrier's diagnostics, its window computations' included, each with
    the PIE-S2805 of the nested field reads it types; those of QUALIFY, else
    ORDER BY, follow only when no earlier error stops the relation, as in its
    replay."""

    nested = facts.nested_references
    merge = module_semantic_fact_preservation.with_nested_references
    earlier = (
        *merge(
            () if facts.let_scope_facts is None else facts.let_scope_facts.diagnostics,
            nested.lets,
        ),
        *_read_diagnostics(facts),
        *merge(
            () if facts.where_fact is None else facts.where_fact.diagnostics,
            nested.where,
        ),
        *merge(
            tuple(
                diagnostic
                for selected in facts.select_expressions
                for diagnostic in selected.diagnostics
            ),
            # Only a body with JOIN inputs has `distinct`, and no `projection`.
            (*nested.projection, *nested.distinct),
        ),
        *merge(windows, nested.windows),
    )
    if any(
        diagnostic.severity is Severity.ERROR
        for diagnostic in (*facts.helper_diagnostics, *earlier)
    ):
        return earlier
    return (*earlier, *(nested.qualify or nested.order))


def _read_diagnostics(
    facts: module_semantic_fact_preservation.ProjectModuleRelationSemanticFacts,
) -> tuple[Diagnostic, ...]:
    """The owner's own scalar and Collect read refusals."""

    return (
        *(item.diagnostic for item in facts.scalar_reads if item.diagnostic),
        *(item.diagnostic for item in facts.collect_reads if item.diagnostic),
    )


def _enum_member_diagnostics(
    semantic_result: ProjectSemanticResult,
) -> tuple[Diagnostic, ...]:
    """Report each module's repeated enum members as single-file checks do."""

    diagnostics: list[Diagnostic] = []
    for module in semantic_result.modules:
        assert module.parsed_input is not None
        for definition in module.parsed_input.script.definitions:
            if type(definition) is EnumDef:
                diagnostics.extend(_duplicate_enum_member_diagnostics(definition))
    return tuple(diagnostics)


def _declaration_diagnostics(
    semantic_result: ProjectSemanticResult,
) -> tuple[Diagnostic, ...]:
    """Check each module's declarations as single-file checks do, each type
    name in its module's namespace, imported types included."""

    resolutions = semantic_result.module_type_source_resolutions
    if resolutions is None:
        raise ValueError("Declaration checks require resolved module types.")
    modules = []
    for module in semantic_result.modules:
        assert module.parsed_input is not None
        environments = resolutions.find_module_path(module.path)
        if len(environments) != 1:
            raise ValueError("Declaration checks require one exact module scope.")
        environment = environments[0]
        modules.append(
            (
                module.parsed_input.script,
                {
                    symbol.local_name: symbol.target_occurrence.definition
                    for symbol in environment.symbols
                    if symbol.namespace is ProjectSymbolNamespace.TYPE
                },
                environment.blocked_type_names,
            )
        )
    return check_module_declarations(modules)


def _final_diagnostics(
    semantic_result: ProjectSemanticResult,
    effective_outputs: ProjectEffectiveOutputCompletion,
    *,
    retired: tuple[Diagnostic, ...] = (),
    shapes: tuple[Diagnostic, ...] = (),
    orders: tuple[ProjectCompletedOrderFacts, ...] = (),
) -> tuple[Diagnostic, ...]:
    retired_ids = {id(diagnostic) for diagnostic in retired}
    # A check reports no other ORDER result of an existing entry.
    ambiguous_orders = {
        id(facts.entry): facts.ordering.diagnostics
        for facts in orders
        if type(facts.ordering)
        is project_final_outputs.ProjectNonConcreteRelationOrdering
        and facts.ordering.reason in project_final_outputs.CHECKED_ORDER_REASONS
    }
    # What stops the project route of a relation that a relation with JOIN
    # inputs reads only on that route: reported with the relation, whose
    # readers with JOIN inputs follow it and keep the errors of their JOIN
    # conditions.
    joined_stops = {
        id(stop.owner): _entry_error_diagnostics(stop)
        for stop in effective_outputs.joined_route_stops
    }
    terminals = {
        id(entry.owner): entry
        for entry in effective_outputs.entries
        if type(entry)
        in {ProjectEffectiveOutputTerminal, ProjectEffectiveOutputCompletionTerminal}
    }
    # An EXPLICIT_MODULES project never publishes the LEGACY_FLAT admission
    # text of a JOIN or set operation that does not complete: what stops it
    # is reported instead.
    admissions = {
        diagnostic
        for entry in terminals.values()
        for diagnostic in _legacy_admission_diagnostics(entry.owner.definition)
    }
    retained = [
        diagnostic
        for diagnostic in semantic_result.diagnostics
        if id(diagnostic) not in retired_ids and diagnostic not in admissions
    ]
    # Enum, shape and other declarations are checked before the relations
    # using them, each kind per module in selected-module order.
    retained.extend(_enum_member_diagnostics(semantic_result))
    retained.extend(shapes)
    retained.extend(_declaration_diagnostics(semantic_result))
    conditions = effective_outputs.operative_conditions
    # A relationship declaration's own errors precede the calls that cannot
    # use it, as in a single file.
    if conditions is not None:
        retained.extend(conditions.predicates.diagnostics)
    retained_ids = {id(diagnostic) for diagnostic in retained}
    # Module resolution reports a relation whose own name or FROM does not
    # resolve (a duplicate, unknown or ambiguous name); it gets no fallback
    # beside that error, as in a single file.
    resolution_reported = any(
        diagnostic.severity is Severity.ERROR for diagnostic in retained
    )
    nested = semantic_result.nested_relation_facts
    semantic_facts = semantic_result.module_semantic_facts
    owner_conditions = () if conditions is None else conditions.entries

    reported_values = {
        diagnostic for diagnostic in retained if diagnostic.severity is Severity.ERROR
    }
    # Each relation's expression reads (`any(...)`, `exists`, `scalar`, `in`)
    # with the issues of a read whose name does not resolve: the name's own,
    # or a relation cycle of the reader, which a read that closes it reports.
    resolutions = semantic_result.module_relation_resolutions
    type_sources = semantic_result.module_type_source_resolutions
    expression_reads: dict[int, list[ProjectDeclarationOccurrence | bool]] = {}
    for environment in () if resolutions is None else resolutions.environments:
        for item in environment.expression_reads:
            owner = item.read.owner
            issues = (
                *environment.find_scoped_issues(owner, item.read.relation_name),
                *(
                    issue
                    for issue in environment.issues
                    if any(member is owner for member in issue.relation_cycle)
                ),
            )
            expression_reads.setdefault(id(owner), []).append(
                item.target_symbol.target_occurrence
                if item.target_symbol is not None
                else any(
                    diagnostic in reported_values
                    for issue in issues
                    for diagnostic in (
                        *(() if issue.diagnostic is None else (issue.diagnostic,)),
                        *issue.suppressing_diagnostics,
                    )
                )
            )

    def shape_failure_reported(owner: ProjectDeclarationOccurrence) -> bool:
        """Whether an error reports why a source's shape does not resolve or
        has a field that does not: one in the source's own module (at the
        source or at the import that fails), or a root elsewhere, such as an
        export that the import's target module refuses or a field of the
        shape in another module."""

        source = cast(SourceDef, owner.definition)
        if any(item.location.path == source.span.path for item in reported_values):
            return True
        path = owner.identity.module_path
        roots: list[Diagnostic] = [
            root
            for environment in (
                () if resolutions is None else resolutions.find_module_path(path)
            )
            for issue in environment.issues
            if issue.status
            is ProjectModuleRelationResolutionIssueStatus.TYPE_SOURCE_DIAGNOSTIC_BLOCKED
            and any(item is owner for item in issue.occurrences)
            for root in issue.suppressing_diagnostics
        ]
        # A type name blocked by an import's own error, also one whose
        # target refuses the export: the shape name, or a field type of the
        # shape the source names.
        names: list[tuple[str, str | None]] = [(path, source.shape_name)]
        for environment in (
            () if type_sources is None else type_sources.find_module_path(path)
        ):
            for resolved in environment.find_source(source):
                shape = resolved.target_symbol.target_occurrence
                names.extend(
                    (shape.identity.module_path, field.type_expr.name)
                    for field in cast(ShapeDef, shape.definition).fields
                )
        for module_path, name in names:
            for environment in (
                ()
                if type_sources is None
                else type_sources.find_module_path(module_path)
            ):
                if name in environment.blocked_type_names:
                    roots.extend(
                        root
                        for issue in environment.issues
                        if issue.local_name == name
                        for root in issue.suppressing_diagnostics
                    )
        return any(root in reported_values for root in roots)

    def stops(
        entry: ProjectEffectiveOutputCompletionEntry,
    ) -> list[ProjectDeclarationOccurrence | bool]:
        """What stops this relation outside it: an input relation, or whether
        an error already reports a name that does not resolve or what stops
        the project route of an input that its JOIN reads."""

        found: list[ProjectDeclarationOccurrence | bool] = []
        definition = entry.owner.definition
        if isinstance(definition, (TableDef, QueryDef)) and definition.join_clauses:
            found.extend(
                bool(joined_stops.get(id(dependency.target)))
                for dependency in effective_outputs.dependencies
                if dependency.consumer is entry.owner
            )
        facts = () if semantic_facts is None else semantic_facts.find_owner(entry.owner)
        if len(facts) == 1:
            reason = facts[0].base_row_fact.state.reason
            resolution = facts[0].resolution
            if (
                reason is ProjectRelationRowSchemaReason.UNKNOWN_SCHEMA
                and type(entry.owner.definition) is SourceDef
            ):
                found.append(shape_failure_reported(entry.owner))
            elif resolution is not None:
                # The FROM relation stops this one when it fails, also one
                # whose row is known before a later clause of it fails.
                found.append(resolution.target_symbol.target_occurrence)
        for condition in owner_conditions:
            if condition.ledger.owner is entry.owner:
                found.extend(_blocked_inputs(condition, reported_values))
        found.extend(expression_reads.get(id(entry.owner), ()))
        # A set operation's operands that fail.
        blocker = getattr(entry, "blocker", None)
        if type(blocker) is ProjectSetFailure:
            found.extend(
                item.owner
                for item in blocker.blockers
                if isinstance(
                    item,
                    (
                        ProjectEffectiveOutputTerminal,
                        ProjectEffectiveOutputCompletionTerminal,
                    ),
                )
            )
        return found

    decided: dict[int, bool] = {}
    deciding: set[int] = set()

    def follows(entry: ProjectEffectiveOutputCompletionEntry) -> bool:
        """Whether a reported failure outside this relation stops it: a name
        whose error is reported, or a relation that fails, which reports its
        own error, its fallback or a failure it follows. Of a cycle of
        failed relations, the one that closes the cycle reports its
        fallback, which the others follow. The upstream relations are
        decided depth first with an explicit stack, however long the chain
        of failed relations is."""

        if id(entry.owner) in decided:
            return decided[id(entry.owner)]
        # Each relation being decided, its causes not yet read, and whether
        # one already stops it.
        stack = [(entry, iter(stops(entry)), False)]
        deciding.add(id(entry.owner))
        while stack:
            current, causes, stopped = stack[-1]
            upstream = None
            if not stopped:
                for cause in causes:
                    if type(cause) is bool:
                        stopped = cause
                    elif id(cause) in terminals and id(cause) not in deciding:
                        stopped = True
                        if id(cause) not in decided:
                            upstream = terminals[id(cause)]
                    if stopped:
                        break
            if upstream is not None:
                stack[-1] = (current, causes, True)
                deciding.add(id(upstream.owner))
                stack.append((upstream, iter(stops(upstream)), False))
                continue
            stack.pop()
            decided[id(current.owner)] = stopped
            deciding.discard(id(current.owner))
        return decided[id(entry.owner)]

    # The diagnostics of a JOIN condition that only say its input is
    # unavailable, when what stops that input is reported: a failed input or
    # an earlier JOIN of the relation that fails.
    unavailable_ids = {
        id(diagnostic)
        for condition in owner_conditions
        if id(condition.ledger.owner) in terminals
        and (
            any(
                cause if type(cause) is bool else id(cause) in terminals
                for cause in _blocked_inputs(condition, reported_values)
            )
            or any(
                not prior.ready
                for prior in owner_conditions
                if prior.ledger is condition.ledger
                and prior.use.identity.join_position
                < condition.use.identity.join_position
            )
        )
        for diagnostic in condition.unavailable_diagnostics
    }
    # A scalar or Collect read of a relation that fails says only that its
    # columns are not known; that relation reports its own failure.
    unavailable_ids.update(
        id(item.diagnostic)
        for entry in effective_outputs.entries
        for facts in (
            () if semantic_facts is None else semantic_facts.find_owner(entry.owner)
        )
        for item in (*facts.scalar_reads, *facts.collect_reads)
        if item.diagnostic is not None
        and item.diagnostic.code in {"PIE-S2348", "PIE-S2803"}
        and item.diagnostic.message.endswith(" are not known before completion.")
        and item.read.target_symbol is not None
        and id(item.read.target_symbol.target_occurrence) in terminals
    )
    # A Collect read that is not typed has its own error: relation resolution
    # reports its target or place, or its read facts PIE-S2803 or PIE-S2804.
    refused_collect_owners = frozenset(
        id(facts.owner)
        for environment in (
            () if semantic_facts is None else semantic_facts.environments
        )
        for facts in environment.relation_facts
        if any(item.nested_type is None for item in facts.collect_reads)
    )
    # An Unnest of one resolved binding whose field is not typed has its own
    # error (PIE-S2102, PIE-S2806) or its producer's: its JOIN reports nothing
    # of its own, and neither does the relation that writes it (D-S05-5). A
    # binding that several inputs share or that does not resolve explains no
    # field, so that JOIN reports what any JOIN reports (D-S05-2).
    untyped_unnests = (
        ()
        if nested is None
        else tuple(
            fact.occurrence
            for fact in nested.unnest_inputs
            if fact.nested_type is None and fact.source_target is not None
        )
    )
    unnest_conditions = tuple(
        condition
        for condition in (() if conditions is None else conditions.entries)
        if (target := condition.use.target_binding.target) is not None
        and target.target_occurrence.unnest is not None
        and project_declaration_occurrence_identity(target.target_occurrence)
        in untyped_unnests
    )
    unnest_owners = frozenset(id(item.ledger.owner) for item in unnest_conditions)
    # Only the JOIN's input diagnostics are retired; its other errors stay
    # (Gate-1 S05 section 5.1).
    unnest_join_ids = frozenset(
        id(item)
        for condition in unnest_conditions
        for item in condition.diagnostics
        if item.code in {"PIE-S2333", "PIE-S2334", "PIE-S2335"}
    )
    unnest_join_sites = frozenset(
        _site_key(span)
        for condition in unnest_conditions
        for span in (
            condition.use.clause.span,
            *(
                ()
                if condition.use.clause.on_clause is None
                else (condition.use.clause.on_clause.span,)
            ),
        )
    )

    def unnest_join_noise(diagnostic: Diagnostic) -> bool:
        return id(diagnostic) in unnest_join_ids or (
            diagnostic.code == "PIE-S2334"
            and diagnostic.location is not None
            and _location_key(diagnostic.location) in unnest_join_sites
        )

    final_entries = {id(entry.owner): entry for entry in effective_outputs.entries}

    def unnest_field_diagnostics(
        facts: tuple[
            module_semantic_fact_preservation.ProjectModuleRelationSemanticFacts, ...
        ],
    ) -> tuple[Diagnostic, ...]:
        """An Unnest whose producer's row only completion builds checks its
        field against that completed row; a producer that does not complete
        has its own error (D-S05-5)."""

        found: list[Diagnostic] = []
        for item in facts:
            fact = item.unnest_occurrence
            if fact is None or not fact.awaits_producer_row:
                continue
            assert fact.source_target is not None
            producer = final_entries[id(fact.source_target.target_occurrence)]
            if isinstance(
                producer,
                (
                    ProjectEffectiveOutputTerminal,
                    ProjectEffectiveOutputCompletionTerminal,
                ),
            ):
                continue
            diagnostic = module_semantic_fact_preservation.unnest_field_diagnostic(
                fact.query_let, project_final_outputs._entry_schema(producer)
            )
            if diagnostic is not None:
                found.append(diagnostic)
        return tuple(found)

    for entry in effective_outputs.entries:
        if type(entry) is ProjectExistingEffectiveOutput:
            for diagnostic in (
                *_ordinary_row_diagnostics(entry.fragment.semantic_facts),
                *ambiguous_orders.get(id(entry), ()),
                *joined_stops.get(id(entry.owner), ()),
            ):
                if id(diagnostic) not in retained_ids:
                    retained.append(diagnostic)
                    retained_ids.add(id(diagnostic))
            continue
        if type(entry) in {ProjectCompletedSetOutput, ProjectCompletedValuesOutput}:
            continue
        completed = type(entry) is ProjectCompletedEffectiveOutput
        if not completed and type(entry) not in {
            ProjectEffectiveOutputTerminal,
            ProjectEffectiveOutputCompletionTerminal,
        }:
            raise TypeError("Final diagnostics require exact effective entries.")
        # A JOIN reader or a reader of a set completes its row without its
        # facts, so the diagnostics of its scalar reads are retained here, as
        # are a JOIN body's Collect reads under SELECT DISTINCT, in source
        # order with the body's own diagnostics. A body without
        # JOIN inputs reports each nested field read with the carrier that
        # types it, in its module facts or its replay.
        owner_facts = (
            () if semantic_facts is None else semantic_facts.find_owner(entry.owner)
        )
        distinct = tuple(
            diagnostic
            for facts in owner_facts
            for diagnostic in facts.nested_references.distinct
        )
        read_types = owner_facts[0].scalar_read_types if len(owner_facts) == 1 else None
        errors = tuple(
            diagnostic
            for diagnostic in (
                *module_semantic_fact_preservation.merge_in_source_order(
                    ()
                    if completed
                    else _entry_and_mixed_aggregate_diagnostics(
                        entry, read_types, effective_outputs.base
                    ),
                    distinct,
                ),
                *unnest_field_diagnostics(owner_facts),
                *(
                    diagnostic
                    for facts in owner_facts
                    for diagnostic in _read_diagnostics(facts)
                ),
            )
            if id(diagnostic) not in retired_ids
            and id(diagnostic) not in unavailable_ids
            and diagnostic not in admissions
            and not unnest_join_noise(diagnostic)
        )
        # A JOIN without `on` names what it needs; a JOIN with `on` or a CROSS
        # JOIN retains its own condition diagnostics.
        causes = () if completed else _join_causes(entry, conditions, nested)
        errors = (
            *errors,
            *(_join_cause_diagnostic(entry, clause, cause) for clause, cause in causes),
        )
        unresolved = (
            type(entry) is ProjectEffectiveOutputTerminal
            and entry.fragment.semantic_facts.base_row_fact.state.reason
            is ProjectRelationRowSchemaReason.UNRESOLVED_RELATION_BLOCKED
        )
        named_input_error = conditions is not None and any(
            condition.ledger.owner is entry.owner
            and project_relationship_uses.project_join_mode(condition.use.clause)
            in {"M3", "M5"}
            and any(
                diagnostic.severity is Severity.ERROR
                and id(diagnostic) not in retired_ids
                and id(diagnostic) not in unavailable_ids
                for diagnostic in condition.diagnostics
            )
            for condition in conditions.entries
        )
        if (
            not errors
            and not completed
            and not named_input_error
            and not (unresolved and resolution_reported)
            and not follows(entry)
            and id(entry.owner) not in refused_collect_owners
            # An Unnest whose field is untyped has its producer's error.
            and entry.owner.unnest is None
            and id(entry.owner) not in unnest_owners
        ):
            fallback = _fallback_diagnostic(entry)
            # A fallback without a cause adds nothing beside an error that an
            # earlier stage already reports inside the relation.
            span = entry.owner.definition.span
            if (
                fallback.message != _BARE_FALLBACK + entry.owner.identity.declared_name
                or not any(
                    diagnostic.location is not None
                    and _within(diagnostic.location, span)
                    for diagnostic in reported_values
                )
            ):
                errors = (fallback,)
        for diagnostic in errors:
            if id(diagnostic) in retained_ids:
                continue
            retained.append(diagnostic)
            retained_ids.add(id(diagnostic))
    # The JOIN condition diagnostics follow the relations' own.
    if conditions is not None:
        retained.extend(
            diagnostic
            for diagnostic in conditions.diagnostics
            if id(diagnostic) not in unavailable_ids
            and id(diagnostic) not in retained_ids
            and not unnest_join_noise(diagnostic)
        )
    # A call of a relationship that a failed import alone stops follows that
    # reported error.
    predicates = (
        ProjectRelationshipPredicateCatalog(semantic_result=semantic_result)
        if conditions is None
        else conditions.predicates
    )
    selected_keys = _selected_unknown_group_keys(terminals.values(), retained)
    return _one_report_per_nested_read(
        [
            diagnostic
            for diagnostic in retained
            if not (
                diagnostic.code == "PIE-S2604"
                and predicates.follows_failed_import(diagnostic)
            )
            and id(diagnostic) not in selected_keys
        ]
    )


def _selected_unknown_group_keys(
    entries: Iterable[ProjectEffectiveOutputCompletionEntry],
    diagnostics: list[Diagnostic],
) -> set[int]:
    """The PIE-S2102 errors at a select item that names a GROUP BY key whose
    own PIE-S2102 is reported: a single file reports that key once, at the
    key."""

    unknown = [
        diagnostic
        for diagnostic in diagnostics
        if diagnostic.code == "PIE-S2102" and diagnostic.location is not None
    ]
    found: set[int] = set()
    for entry in entries:
        definition = entry.owner.definition
        if not isinstance(definition, (TableDef, QueryDef)):
            continue
        group_by = definition.group_by_clause
        if group_by is None:
            continue
        keys = {
            item.key.name: item.key.span
            for item in group_by.items
            if type(item.key) is NameExpr
        }
        for item in definition.select_items:
            name = item.expression
            if type(name) is not NameExpr or name.name not in keys:
                continue
            message = f"Unknown field: {name.name}"
            # The key's own may name its remedy (a computed `let` value).
            if any(
                (
                    diagnostic.message == message
                    or diagnostic.message.startswith(f"{message};")
                )
                and _within(cast(SourceLocation, diagnostic.location), keys[name.name])
                for diagnostic in unknown
            ):
                found.update(
                    id(diagnostic)
                    for diagnostic in unknown
                    if diagnostic.message == message
                    and _within(cast(SourceLocation, diagnostic.location), name.span)
                )
    return found


def _legacy_admission_diagnostics(definition: object) -> tuple[Diagnostic, ...]:
    """The temporary LEGACY_FLAT admission diagnostics a relation's semantic
    facts hold until its JOIN or set operation completes."""

    if type(definition) in {TableDef, QueryDef}:
        return syntax_diagnostics(
            cast(TableDef | QueryDef, definition), allow_distinct=True
        )
    if type(definition) is SetRelationDef:
        return syntax_diagnostics(cast(SetRelationDef, definition))
    return ()


def _blocked_inputs(
    condition: ProjectJoinCondition, reported: set[Diagnostic]
) -> list[ProjectDeclarationOccurrence | bool]:
    """For each binding that a JOIN condition reads and that has no input to
    read, its relation, or whether an error in ``reported`` reports its name
    that does not resolve."""

    return [
        any(
            diagnostic in reported
            for issue in binding.relation_issues
            for diagnostic in (
                *(() if issue.diagnostic is None else (issue.diagnostic,)),
                *issue.suppressing_diagnostics,
            )
        )
        if binding.target is None
        else binding.target.target_occurrence
        for binding in condition.environment.blocked_bindings
    ]


def _site_key(span: Span) -> tuple[str | None, int, int, int | None, int | None]:
    return (span.path, span.line, span.column, span.end_line, span.end_column)


def _location_key(
    location: SourceLocation,
) -> tuple[str | None, int, int, int | None, int | None]:
    return (
        location.path,
        location.line,
        location.column,
        location.end_line,
        location.end_column,
    )


def _one_report_per_nested_read(
    diagnostics: list[Diagnostic],
) -> tuple[Diagnostic, ...]:
    """Each read of a nested field reports PIE-S2805 once, however many of the
    carriers that analyze its expression report it."""

    seen: set[tuple[object, ...]] = set()
    result: list[Diagnostic] = []
    for diagnostic in diagnostics:
        if diagnostic.code == "PIE-S2805" and diagnostic.location is not None:
            location = diagnostic.location
            key = (
                location.path,
                location.line,
                location.column,
                location.end_line,
                location.end_column,
            )
            if key in seen:
                continue
            seen.add(key)
        result.append(diagnostic)
    return tuple(result)


def _build_phase62_verification(
    semantic_result: ProjectSemanticResult,
) -> ProjectPhase62VerificationResult:
    semantic_facts = semantic_result.module_semantic_facts
    attribution = semantic_result.module_attribution_facts
    if semantic_facts is None or attribution is None:
        raise ValueError(
            "Completed Project semantics require exact explicit-module sidecars."
        )
    row_keys = project_row_keys.build_project_row_keys(semantic_result)
    value_fds = project_value_fds.build_project_value_fds(row_keys)
    plan = build_project_ir_project_plan(
        semantic_facts=semantic_facts,
        attribution=attribution,
        allocation=ProjectIRAllocationState(scope=ProjectIRSnapshotScope()),
    )
    evaluation = build_project_ir_evaluation_context_stage(plan)
    origins = project_grain.build_project_grain_origins(value_fds, evaluation)
    base_verification = verify_project_ir_stage(evaluation)
    base_relational = build_project_ir_relational_property_stage(
        origins, base_verification
    )
    uses = project_relationship_uses.build_project_relationship_uses(
        semantic_result, base_relational
    )
    join_regions = project_ir_joins.build_project_ir_join_region(
        base_plan=plan,
        base_relational=base_relational,
        uses=uses,
        allocation=plan.ending_allocation,
    )
    analysis = project_multifact.build_project_multifact_analysis(
        evaluation=evaluation,
        base_relational=base_relational,
        join_regions=join_regions,
    )
    return verify_project_phase62(analysis)


def build_project_completed_semantic_result(
    semantic_result: ProjectSemanticResult,
) -> ProjectCompletedSemanticResult:
    """Complete explicit-module Project semantics through existing private stages."""

    if type(semantic_result) is not ProjectSemanticResult:
        raise TypeError("Completed Project semantics require an exact semantic result.")
    reason = _non_concrete_reason(semantic_result)
    if reason is not None:
        return ProjectNonConcreteCompletedSemanticResult(
            semantic_result=semantic_result,
            reason=reason,
        )

    parsed = tuple(
        module.parsed_input
        for module in semantic_result.modules
        if module.parsed_input is not None
    )
    with builtin_shadows(
        *(item.script for item in parsed),
        defs=(item for module in parsed for item in module.scalar_callables),
        imported=(span for module in parsed for span in module.imported_nodes),
    ):
        return ProjectConcreteCompletedSemanticResult(
            roots=_ProjectCompletedSemanticRoots(
                semantic_result=semantic_result,
            )
        )


def with_project_single_match_requests(
    completed: ProjectConcreteCompletedSemanticResult,
    requests: tuple[ProjectSingleMatchRequest, ...],
) -> ProjectConcreteCompletedSemanticResult:
    """Check explicit private requests against the same parsed/completed roots."""
    if type(completed) is not ProjectConcreteCompletedSemanticResult:
        raise TypeError(
            "Single-match requests require an explicit-module completed result."
        )
    return ProjectConcreteCompletedSemanticResult(
        roots=completed.roots,
        single_match_requests=requests,
    )


@dataclass(frozen=True, slots=True, eq=False)
class CompiledScalarFact:
    """A fresh original-law result at one resolved compiled expression address."""

    root: CompiledProjectInput = field(repr=False)
    address: Address
    value_type: ValueType
    value: object = field(default=None, repr=False)
    operator: tuple[str, str] | None = None
    operands: tuple[Address, ...] = field(default=(), repr=False)
    realization: Realization | None = field(kw_only=True, repr=False)
    origin: str = field(kw_only=True, default="unsupported")
    parameters: tuple[int, int] | None = field(kw_only=True, default=None)
    introduction: Address | None = field(kw_only=True, default=None)
    nulling: tuple[Address, ...] = field(kw_only=True, default=())
    # Phase71 S09: the NESTED_RELATION type of a Collect and of each port or
    # read carrying it, rebuilt from records (I-S04-C1); its value type names
    # no builtin and it has no realization, so a scalar reader fails closed.
    nested: ProjectResolvedType | None = field(kw_only=True, default=None, repr=False)

    def require_realization(self) -> Realization:
        from pietto._project.project_sql_emission_rows import Realization
        from pietto._project.project_compiled_schema import CompiledError

        if type(self.realization) is not Realization:
            raise CompiledError("COMPILED_LOGICAL_ONLY_FACT")
        return self.realization


@dataclass(frozen=True, slots=True, eq=False)
class CompiledCompletedSemanticResult:
    """A compiled-input branch, never a fabricated source semantic result."""

    root: CompiledProjectInput = field(repr=False)
    values: tuple = field(repr=False)
    declarations: tuple[CompiledDeclarationOccurrence, ...] = field(repr=False)
    facts: tuple[CompiledScalarFact, ...] = field(repr=False)
    retention: tuple = field(repr=False)
    single_match_requests: tuple = field(default=(), repr=False)
    # Header parameter values in header order; None is the unbound template.
    parameters: tuple | None = field(default=None, repr=False)


def _captured(records, read, typed, realized):
    """A captured field read widened to nullable by the capture rule."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import captured_logical
    from pietto.semantic.model import EffectiveNullability, ValueType

    if captured_logical(records, read)[1] != "nullable":
        return typed, realized
    return ValueType(typed.resolved_type, EffectiveNullability.NULLABLE), (
        None if realized is None else replace(realized, nullable=True)
    )


def compiled_collected_ports(records, operation):
    """The ports of the terminal result unit one Collect operation reads, in
    order: its one expression block use names that unit (Phase71 S09)."""
    from pietto._project.project_compiled_schema import CompiledError

    uses = tuple(
        r
        for r in records.values()
        if r.address.kind == "expression_block_use" and r.get("operation") == operation
    )
    if len(uses) != 1:
        raise CompiledError("COMPILED_BLOCK_READ")
    return tuple(
        r.address
        for r in records.values()
        if r.address.kind == "port" and r.get("owner") == uses[0].get("producer")
    )


def compiled_nested_value():
    """The value type of a nested fact: no builtin, never NULL (D71.04)."""
    from pietto._project.model import NESTED_RELATION_TYPE_NAME
    from pietto.semantic.model import (
        EffectiveNullability,
        ResolvedType,
        TypeKind,
        ValueType,
    )

    return ValueType(
        ResolvedType(NESTED_RELATION_TYPE_NAME, TypeKind.UNKNOWN),
        EffectiveNullability.NON_NULL,
    )


def _compiled_nested_type(records, operation, children):
    """A Collect's S04 descriptor from compiled records alone: its let's
    occurrence and the scalar facts of that let's terminal ports (I-S04-C1)."""
    from pietto._project.model import (
        ProjectDeclarationOccurrenceIdentity,
        ProjectModuleRowFieldIdentity,
        ProjectModuleRowFieldKind,
        ProjectNestedRelationElementField,
        ProjectNestedRelationType,
        ProjectNominalDeclarationIdentity,
        ProjectResolvedType,
        ProjectResolvedTypeKind,
        ProjectRowField,
        ProjectRowFieldNullability,
        ProjectSymbolKind,
        ProjectSymbolNamespace,
        nested_relation_type,
    )
    from pietto._project.project_compiled_schema import CompiledError

    (use,) = (
        r
        for r in records.values()
        if r.address.kind == "expression_block_use" and r.get("operation") == operation
    )
    module, module_position, position, namespace, kind, label, let = records[
        records[use.get("producer")].get("owner")
    ].values
    if not children or any(child.nested is not None for child in children):
        raise CompiledError("COMPILED_COLLECT_ELEMENT")
    try:
        relation = ProjectDeclarationOccurrenceIdentity(
            identity=ProjectNominalDeclarationIdentity(
                module_path=module,
                namespace=ProjectSymbolNamespace(namespace),
                declaration_kind=ProjectSymbolKind(kind),
                declared_name=label,
            ),
            module_position=module_position,
            declaration_position=position,
            let_position=let,
        )
        fields = []
        for ordinal, child in enumerate(children):
            name = records[child.address].get("label")
            evidence = ProjectRowField(
                name,
                ProjectResolvedType(
                    child.value_type.resolved_type.name,
                    ProjectResolvedTypeKind.BUILTIN,
                ),
                ProjectRowFieldNullability(child.value_type.nullability.value),
            )
            fields.append(
                ProjectNestedRelationElementField(
                    position=ordinal,
                    identity=ProjectModuleRowFieldIdentity(
                        owner=relation,
                        kind=ProjectModuleRowFieldKind.RELATION_OUTPUT,
                        field_position=ordinal,
                        name=name,
                    ),
                    field=evidence,
                    effective_nullability=evidence.nullability,
                )
            )
        return nested_relation_type(
            ProjectNestedRelationType(
                element_relation=relation, element_fields=tuple(fields)
            )
        )
    except (TypeError, ValueError):
        raise CompiledError("COMPILED_COLLECT_ELEMENT") from None


def _compiled_parameter_values(records, parameters, family):
    """Header records in order; a binding gives every one a valid value."""
    from pietto._project.project_compiled_schema import CompiledError
    from pietto._project.project_sql_emission_parameters import parameter_valid

    declared = tuple(r for r in records.values() if r.address.kind == "parameter")
    if parameters is None:
        return declared, None
    if type(parameters) is not tuple or len(parameters) != len(declared):
        raise CompiledError("COMPILED_BINDING_PARAMETERS")
    for record, value in zip(declared, parameters, strict=True):
        if not (
            record.get("nullable")
            if value is None
            else parameter_valid(
                record.get("tag"), value, family, record.get("decimal")
            )
        ):
            raise CompiledError("COMPILED_BINDING_PARAMETERS")
    return declared, {r.address: v for r, v in zip(declared, parameters, strict=True)}


def _null_arithmetic_type(token, typed, operand_kinds):
    """Arithmetic with a NULL operand, which takes the other operand's type, is
    NULL on every row: of the operator's result type, nullable (D-12)."""
    from pietto.semantic.model import EffectiveNullability, ValueType, ValueTypeKind

    if (
        token in ("+", "-", "*")
        and typed.kind is ValueTypeKind.KNOWN
        and "null_literal" in operand_kinds
    ):
        return ValueType(typed.resolved_type, EffectiveNullability.NULLABLE)
    return typed


def _compiled_reads_row(records, address) -> bool:
    """The compiled row-read test of the comparison law: only a literal, a
    header parameter or an operation over only those reads no row."""
    record = records[address]
    kind = record.address.kind
    if kind in {"literal", "null_literal", "parameter_read"}:
        return False
    if kind != "operation" or not record.get("operands"):
        return True
    return any(_compiled_reads_row(records, child) for child in record.get("operands"))


def _compiled_float_literal(records, address) -> bool:
    """The operand a static Float fold reads, as emission and plain
    verification read it: a direct, possibly signed, literal, never a let or
    port read, whose fact carries its literal's origin and value."""
    record = records[address]
    while record.address.kind == "operation" and record.get("operator") in {
        ("unary", "+"),
        ("unary", "-"),
    }:
        record = records[record.get("operands")[0]]
    return record.address.kind == "literal"


def _compiled_float_membership(records, use, value_type) -> bool:
    """R01 from the bundle's records (emission: rows.mysql_float_memberships):
    the relation membership read ``use`` of a ``value_type`` value is a Float
    read of a let with capture lines (a capture record names the read) that
    is no SELECT item: its consumer is not a projection row whose values reach
    the read's operation through operations other than ANY or a list
    operation. Derivation and the compiled verifier both ask; the caller
    checks the MySQL family."""
    if value_type.resolved_type.name != "Float" or not any(
        r.address.kind == "capture_use" and r.get("read") == use.address
        for r in records.values()
    ):
        return False
    consumer = records[use.get("consumer")]
    if consumer.address.kind != "row" or consumer.get("stage") != "projection":
        return True
    # An emitted projection row's values reach its read; the stop at ANY or a
    # list operation and the final True refuse forged records, untested.
    pending = list(consumer.get("values"))
    while pending:
        item = pending.pop()
        if item == use.get("operation"):
            return False
        if item.kind == "operation" and records[item].get("operator")[0] not in (
            "exists",
            "list",
        ):
            pending.extend(records[item].get("operands"))
    return True


# The record kinds a Phase77 S06 cell's bundle may hold; any other (a let,
# parameter, aggregate, window, result, set, block read, ...) is never a cell.
_FLOAT_CELL_KINDS = frozenset(
    {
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
    }
)


def _compiled_declared_null(records, address):
    """MC E4B: whether the source field a read carries through JOIN values is
    declared nullable (its contract representation), or None."""
    import json

    for _ in range(3):
        read = records.get(address)
        if read is None or read.address.kind != "read":
            return None
        port = records[read.get("port")]
        holder, source = records[port.get("owner")], records[port.get("source")]
        if holder.address.kind == "source":
            try:
                return json.loads(source.get("physical"))["nullable"] is True
            except (KeyError, TypeError, ValueError):
                return None
        if holder.address.kind == "join" and source.address.kind == "join_value":
            address = source.get("input")
        elif holder.address.kind == "row" and source.address.kind == "read":
            address = source.address
        else:
            return None
    return None


def _compiled_float_cell(records, address):
    """The cell (rows.MYSQL_FLOAT_ROW_CELLS) of the MySQL Float comparison or
    `same_value` call at ``address``, re-derived from the bundle's own records
    as emission derives it from its plan (Phase77 S06): one source under a
    projection, or under a WHERE and a projection, the tree the whole WHERE or
    one SELECT item's whole value; or one INNER or LEFT JOIN of two sources of
    different tables under one projection, the tree its whole ON or, before
    `and`, one `==` of two Text keys of different inputs; or (ANTI, Phase77
    R02) one source O under a WHERE and a projection, the whole WHERE `not`
    over the `exists` of the bundle's one expression block use, of another
    source I of another table, whose predicate is the tree or, before `and`,
    one `==` of two Text keys, each `==` of one field of I (an `any` read)
    and one of O. The tree is the operation at ``address`` or `not` over it,
    its two operands read different qualified Float fields (of different
    inputs in a JOIN or ANTI), the keys qualified keys of one width, every
    other SELECT item reads a carrier rows.mysql_float_cell_items admits, each
    source has the fields of a qualification table (rows.MYSQL_FLOAT_CELL_TABLES;
    ANTI: O only, in any order), every read is a direct read of a source
    field and the bundle holds no other operation, literal or unit.
    None outside every cell. A relation alias `let`, an unused named window
    or an inlined `def`, which emission refuses, changes the records only in
    source positions, so this reader cannot tell it from the direct program.
    A JOIN `on` `same_value` call of a null-safe JOIN cell has that cell
    (_compiled_nullsafe_cell), as rows.mysql_float_cell gives it."""
    from pietto._project import project_sql_emission_rows as physical

    nullsafe = _compiled_nullsafe_cell(records, address)
    if nullsafe is not None:
        return nullsafe
    by_kind: dict[str, list] = {}
    for record in records.values():
        by_kind.setdefault(record.address.kind, []).append(record)
    sources, joins, rows = (by_kind.get(kind, []) for kind in ("source", "join", "row"))
    uses = by_kind.get("expression_block_use", [])
    # MC E4B's P9: SELECT items that are E4B operations over the JOIN row,
    # each read as one of its fields, so the rest is S06's cell or main's
    # (MC.03), with their own signs and literals.
    computed = (
        physical.mysql_compiled_float_join_statement(
            records, records[by_kind["entry"][0].address]
        )
        if joins and len(by_kind.get("entry", ())) == 1
        else frozenset()
    )
    extra = sum(
        1 + sum(item.kind == "operation" for item in records[cell].get("operands"))
        for cell in computed
    )
    if (
        not set(by_kind)
        <= _FLOAT_CELL_KINDS
        | ({"expression_block_use", "any_value"} if uses else set())
        or len(by_kind.get("operation", ())) > 5 + extra
        or len(by_kind.get("entry", ())) != 1
        or any(
            record.get("site") not in records
            or records[record.get("site")].get("role")
            not in ("connector", *(("select",) if computed else ()))
            for record in by_kind.get("literal", ())
        )
    ):
        return None

    def operation(item):
        record = records.get(item)
        return (
            record
            if record is not None and record.address.kind == "operation"
            else None
        )

    # Every path below binds these before reading them; the checker cannot
    # tell that `joins or uses` holds exactly where the else branch does not.
    kind, keys, shape = "same_row", (), ("same_row", "select")
    if joins:
        if len(joins) != 1 or len(sources) != 2 or len(rows) != 1:
            return None
        join, projection = joins[0], rows[0]
        inputs = join.get("inputs")
        producers = {records[use].get("producer") for use in inputs}
        root = operation(join.get("predicate"))
        if (
            join.get("kind") not in ("inner", "left")
            or join.get("equalities")
            or len(inputs) != 2
            or producers != {source.address for source in sources}
            or len({(s.get("namespace"), s.get("name")) for s in sources}) != 2
            or projection.get("stage") != "projection"
            or projection.get("input") != join.address
            or root is None
        ):
            return None
        selected, kind, inner = projection.get("values"), join.get("kind"), None
        if computed:
            substituted = []
            for item in selected:
                if item in computed:
                    reads = [
                        operand
                        for operand in records[item].get("operands")
                        if operand.kind == "read"
                    ]
                    nulls = [_compiled_declared_null(records, read) for read in reads]
                    chosen = [
                        read for read, null in zip(reads, nulls) if null == any(nulls)
                    ]
                    if not chosen or None in nulls:
                        return None
                    item = chosen[0]
                substituted.append(item)
            selected = tuple(substituted)
    else:
        inner = uses[0].get("producer") if uses else None
        outer = tuple(s.address for s in sources if s.address != inner)
        if (
            len(sources) != 1 + bool(uses)
            or len(rows) not in ((2,) if uses else (1, 2))
            or uses
            and len({(s.get("namespace"), s.get("name")) for s in sources}) != 2
        ):
            return None
        projection, upstream, place = rows[-1], outer[0], "select"
        if len(rows) == 2:
            where = rows[0]
            if where.get("stage") != "where" or where.get("input") != upstream:
                return None
            root = operation(where.get("predicate"))
            upstream, place = where.address, "where"
            selected = projection.get("values")
        else:
            trees = tuple(
                item for item in projection.get("values") if item.kind == "operation"
            )
            root = operation(trees[0]) if len(trees) == 1 else None
            selected = tuple(
                item for item in projection.get("values") if item.kind != "operation"
            )
        if (
            projection.get("stage") != "projection"
            or projection.get("input") != upstream
        ):
            return None
        shape, keys = ("same_row", place), ()
        if uses:
            exists = (
                operation(root.get("operands")[0])
                if root is not None
                and root.get("operator") == ("not", "not")
                and len(root.get("operands")) == 1
                else None
            )
            if (
                exists is None
                or exists.get("operator") != ("exists", "exists")
                or len(exists.get("operands")) != 1
            ):
                return None
            root, kind = operation(exists.get("operands")[0]), "anti"
    if joins or uses:
        if root is None:
            return None
        keys, place = (), "none"
        if root.get("operator") == ("binary", "and"):
            if len(root.get("operands")) != 2:
                return None
            root, key = (operation(item) for item in root.get("operands"))
            if key is None or key.get("operator") != ("comparison", "=="):
                return None
            keys, place = key.get("operands"), "text"
        shape = (kind, place)
    if root is None or projection.get("predicate") is not None:
        return None
    negated = root.get("operator") == ("not", "not") and len(root.get("operands")) == 1
    node = operation(root.get("operands")[0]) if negated else root
    if node is None or node.address != address or len(node.get("operands")) != 2:
        return None
    form = {
        ("comparison", "=="): "==",
        ("comparison", "!="): "!=",
        ("scalar_call", "same_value"): "same_value",
    }.get(node.get("operator"))
    if form is None or len(by_kind["operation"]) != (
        1 + negated + 2 * bool(keys) + 2 * bool(uses) + extra
    ):
        return None

    def field(item):
        # A read of a source port, or of a WHERE row's or JOIN's port that
        # carries one through its own read or JOIN value; also an ANTI `any`
        # read of a field of I (loading refuses one outside an exists scope).
        for _ in range(3):
            read = records.get(item)
            if read is None or read.address.kind != "read":
                return None
            port = records[read.get("port")]
            owner, carried = records[port.get("owner")], records[port.get("source")]
            if read.get("role") == "any":
                return port, carried
            if read.get("role") != "value":
                return None
            if owner.address.kind == "source":
                return port, carried
            if owner.address.kind == "join" and carried.address.kind == "join_value":
                item = carried.get("input")
            elif owner.address.kind == "row" and carried.address.kind == "read":
                item = carried.address
            else:
                return None
        return None

    found = tuple(field(item) for item in (*node.get("operands"), *keys, *selected))
    reads = tuple(item for item in found if item is not None)
    if len(reads) != len(found):
        return None
    carriers = tuple(
        physical.mysql_float_cell_carrier(record.get("physical")) for _, record in reads
    )
    owners = tuple(port.get("owner") for port, _ in reads)
    cell = (*shape, "not " + form if negated else form)
    allowed = physical.mysql_float_cell_items(cell)
    table = physical.MYSQL_FLOAT_CELL_TABLES[cell[0]]

    def held(source):
        found = tuple(
            physical.mysql_float_cell_carrier(records[item].get("physical"))
            for item in source.get("fields")
        )
        # ANTI: O's fields in any order; I's other fields never reach the SQL.
        return Counter(found) if uses else found

    if (
        any(
            held(source) != (Counter(table) if uses else table)
            for source in sources
            if source.address != inner
        )
        or carriers[:2] != ("float", "float")
        or reads[0][0].address == reads[1][0].address
        or any(carrier not in allowed for carrier in carriers[2 + len(keys) :])
        or (joins or uses)
        and owners[0] == owners[1]
        or keys
        and (
            carriers[2] != carriers[3]
            or carriers[2] not in physical.MYSQL_FLOAT_CELL_KEY_WIDTHS
            or owners[2] == owners[3]
        )
    ):
        return None
    return cell


def _ranked_values(records, entry, family):
    """The `first` and `last` of the one MySQL aggregate that compiled replay
    finds in the S13 statement class (`ranked_records`), by address."""
    from pietto._project import project_sql_emission_aggregation as grouping

    aggregate = None if family != "mysql" else grouping.ranked_records(records, entry)
    return frozenset(() if aggregate is None else records[aggregate].get("values"))


# The record kinds a Phase77 S07 cell's bundle may hold; any other (a let,
# parameter, window, JOIN, WHERE, order, result, set, ...) is never a cell.
_FLOAT_KEY_KINDS = frozenset(
    {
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
    }
)


def _compiled_float_key_cell(records):
    """The Phase77 S07 cell (rows.MYSQL_FLOAT_KEY_CELLS) of a bundle,
    re-derived from its own records as emission derives it from its plan:
    one source, an aggregate over it grouped by one to three direct reads
    with one `count()` of no argument, and one projection row reading the
    aggregate's outputs in order. The keys read different fields whose
    carriers (rows.mysql_float_key_carrier) give the cell; the declarations
    are the source's and the statement's relations and the source's types (a
    unique key's shape, a field's type arguments), none with a `let`, the
    only literals are the connector's and those type arguments, and the
    bundle holds no other record kind (_FLOAT_KEY_KINDS). MC E4B's P8 also
    puts a `let` row per computed key between the source and the aggregate:
    each computes one narrow operation of compiled replay's E4B law
    (rows.mysql_compiled_float_statement) with a `let` literal, and its key
    reads that operation's field instead, so the rest is S07's cell (MC.03).
    None outside every cell. A relation alias `let`, an unused named window
    or an inlined `def`, which emission refuses, changes the records only in
    source positions, so this reader cannot tell it from the direct
    program."""
    from pietto._project import project_sql_emission_rows as physical

    by_kind: dict[str, list] = {}
    for record in records.values():
        by_kind.setdefault(record.address.kind, []).append(record)
    sources, rows = by_kind.get("source", []), by_kind.get("row", [])
    entries = by_kind.get("entry", [])
    aggregates = by_kind.get("aggregate", [])
    values = by_kind.get("aggregate_value", [])
    declarations = by_kind.get("declaration", [])
    lets = [row for row in rows if row.get("stage") == "let"]
    cells = (
        physical.mysql_compiled_float_statement(records, records[entries[0].address])
        if lets and len(entries) == 1
        else frozenset()
    )
    if (
        not set(by_kind) <= _FLOAT_KEY_KINDS | ({"operation"} if lets else set())
        or len(aggregates) != 1
        or len(values) != 1
        or len(sources) != 1
        or len(rows) != 1 + len(lets)
        or len(entries) != 1
        or lets
        and not cells
        or [item.get("namespace") for item in declarations].count("relation") != 2
        or any(
            item.get("namespace") not in ("relation", "type")
            or item.get("let") is not None
            for item in declarations
        )
        or any(
            record.get("site") not in records
            or records[record.get("site")].get("role")
            not in ("connector", "type_argument", *(("let",) if lets else ()))
            for record in by_kind.get("literal", ())
        )
    ):
        return None
    source = sources[0]
    (projection,) = [row for row in rows if row.get("stage") != "let"]
    aggregate, value = aggregates[0], values[0]
    keys, outputs = aggregate.get("keys"), aggregate.get("outputs")

    def at(address, name):
        record = records.get(address)
        return None if record is None else record.get(name)

    def reads_port(item, port):
        read = records.get(item)
        return (
            read is not None
            and read.address.kind == "read"
            and read.get("role") == "value"
            and read.get("port") == port
        )

    def field(item, computed=True):
        # A read of a source port, directly or through the `let` rows' ports,
        # or of a computed key's operation's one field: (port, field record).
        for _ in range(len(lets) + 1):
            read = records.get(item)
            if (
                read is None
                or read.address.kind != "read"
                or read.get("role") != "value"
            ):
                return None
            port = records.get(read.get("port"))
            if port is None:
                return None
            if port.get("owner") == source.address:
                return port.address, records.get(port.get("source"))
            if port.get("owner") not in {row.address for row in lets}:
                return None
            item = port.get("source")
            if item is not None and item.kind == "operation":
                reads = [
                    operand
                    for operand in records[item].get("operands")
                    if operand.kind == "read"
                ]
                if not computed or item not in cells or len(reads) != 1:
                    return None
                return field(reads[0], False)
        return None

    if (
        aggregate.get("mode") != "grouped"
        or aggregate.get("input") != (lets[-1] if lets else source).address
        or not 0 < len(keys) <= 3
        or aggregate.get("values") != (value.address,)
        or value.get("function") != "count"
        or value.get("arguments")
        or value.get("order_by")
        or len(outputs) != len(keys) + 1
        or tuple(at(port, "source") for port in outputs) != (*keys, value.address)
        or projection.get("input") != aggregate.address
        or len(projection.get("values")) != len(outputs)
        or not all(
            reads_port(item, port)
            for item, port in zip(projection.get("values"), outputs, strict=True)
        )
        or projection.get("stage") != "projection"
        or projection.get("predicate") is not None
        or entries[0].get("terminal") != projection.address
    ):
        return None
    found = tuple(field(item) for item in keys)
    reads = tuple(item for item in found if item is not None and item[1] is not None)
    if len(reads) != len(keys) or len({port for port, _ in reads}) != len(reads):
        return None
    cell = (
        "group",
        tuple(
            physical.mysql_float_key_carrier(
                record.get("logical")[0], record.get("physical")
            )
            for _, record in reads
        ),
    )
    return cell if cell in physical.MYSQL_FLOAT_KEY_CELLS else None


def compiled_float_key_admitted(records, realization) -> bool:
    """Whether a compiled MySQL Float GROUP BY key emits: its carrier is the
    finite binary64 DOUBLE and the bundle is an S07 cell
    (_compiled_float_key_cell)."""
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_compiled_schema import Address

    target = records.get(Address("target", 0))
    return (
        target is not None
        and target.get("family") == "mysql"
        and realization is not None
        and physical.float_carrier(realization, "mysql")
        and _compiled_float_key_cell(records) is not None
    )


def _compiled_in_on(records, address) -> bool:
    """Whether the operation at ``address`` lies in a JOIN's `on` tree."""
    pending = [
        record.get("predicate")
        for record in records.values()
        if record.address.kind == "join" and record.get("predicate") is not None
    ]
    seen = set()
    while pending:
        item = pending.pop()
        if item == address:
            return True
        record = records.get(item)
        if item in seen or record is None or record.address.kind != "operation":
            continue
        seen.add(item)
        pending.extend(record.get("operands"))
    return False


def _compiled_nullsafe_cell(records, address):
    """The cell (rows.NULLSAFE_JOIN_CELLS) of the JOIN `on` `same_value` call
    at ``address``, re-derived from the bundle's own records as emission
    derives it from its plan (rows.nullsafe_join_cell): one INNER, LEFT or
    RIGHT JOIN of two sources of different tables, no source key, under one
    projection whose values read every JOIN output in order; its whole `on`
    one of rows.NULLSAFE_JOIN_STRUCTURES over direct reads of each input's
    fields, the call one of its `same_value` operations; each source has the
    fields rows.nullsafe_join_fields gives for the carrier of the left
    input's second field; the bundle holds no other operation, literal or
    unit. None outside every cell. A relation alias `let`, an unused named
    window or an inlined `def`, which emission refuses, changes the records
    only in source positions, so this reader cannot tell it from the direct
    program."""
    from pietto._project import project_sql_emission_rows as physical

    by_kind: dict[str, list] = {}
    for record in records.values():
        by_kind.setdefault(record.address.kind, []).append(record)
    sources, joins, rows = (by_kind.get(kind, []) for kind in ("source", "join", "row"))
    targets = by_kind.get("target", ())
    if (
        not set(by_kind) <= _FLOAT_CELL_KINDS - {"source_unique"}
        or len(by_kind.get("operation", ())) > 7
        or len(by_kind.get("entry", ())) != 1
        or len(targets) != 1
        or len(joins) != 1
        or len(sources) != 2
        or len(rows) != 1
        or any(
            # A source's connector or a Decimal(p, s) type argument only.
            record.get("site") not in records
            or records[record.get("site")].get("role")
            not in ("connector", "type_argument")
            for record in by_kind.get("literal", ())
        )
    ):
        return None
    family, join, projection = targets[0].get("family"), joins[0], rows[0]
    inputs = tuple(records[use] for use in join.get("inputs"))
    kind = join.get("kind")
    if (
        kind not in ("inner", "left", "right")
        or join.get("equalities")
        or len(inputs) != 2
        or tuple(item.get("producer") for item in inputs)
        not in {
            (sources[0].address, sources[1].address),
            (sources[1].address, sources[0].address),
        }
        or len({(s.get("namespace"), s.get("name")) for s in sources}) != 2
        or projection.get("stage") != "projection"
        or projection.get("input") != join.address
        or projection.get("predicate") is not None
    ):
        return None
    sides = (
        {"o": inputs[1], "i": inputs[0]}
        if kind == "right"
        else {
            "o": inputs[0],
            "i": inputs[1],
        }
    )
    seen, calls = set(), []

    def signature(item):
        record = records.get(item)
        if record is None or item in seen or record.address.kind != "operation":
            return None
        seen.add(item)
        operator, operands = record.get("operator"), record.get("operands")
        if operator in (("binary", "and"), ("binary", "or")) and len(operands) == 2:
            return (operator[1], *(signature(child) for child in operands))
        if operator == ("not", "not") and len(operands) == 1:
            return ("not", signature(operands[0]))
        if operator == ("scalar_call", "same_value"):
            calls.append(item)
        elif operator != ("comparison", "=="):
            return None
        return (operator[1], *(read(child) for child in operands))

    def read(item):
        record = records.get(item)
        if (
            record is None
            or record.address.kind != "read"
            or record.get("role") != "value"
        ):
            return None
        for side, use in sides.items():
            if record.get("use") == use.address and record.get("port") in use.get(
                "ports"
            ):
                return (side, use.get("ports").index(record.get("port")))
        return None

    structure = physical.NULLSAFE_JOIN_STRUCTURES.get(signature(join.get("predicate")))
    fields = tuple(
        tuple(
            records[item].get("physical")
            for item in records[use.get("producer")].get("fields")
        )
        for use in inputs
    )

    def carried(item):
        # A projection value reads a JOIN output whose value reads an input port.
        read = records.get(item)
        port = records.get(read.get("port")) if read is not None else None
        value = records.get(port.get("source")) if port is not None else None
        if (
            read is None
            or read.address.kind != "read"
            or port is None
            or port.get("owner") != join.address
            or value is None
            or value.address.kind != "join_value"
        ):
            return None
        return records[value.get("input")].get("port")

    carrier = next(
        (
            name
            for name in physical.NULLSAFE_JOIN_CARRIERS.get(family, {})
            if len(fields[0]) > 1
            and _json_value(fields[0][1])
            == physical.nullsafe_join_fields(family, "S1", name)[1]
        ),
        None,
    )
    if (
        structure is None
        or carrier is None
        or address not in calls
        or len(by_kind["operation"]) != len(seen)
        or tuple(carried(item) for item in projection.get("values"))
        != (*inputs[0].get("ports"), *inputs[1].get("ports"))
        or any(
            tuple(_json_value(item) for item in source)
            != physical.nullsafe_join_fields(family, structure, carrier)
            for source in fields
        )
        or (family, kind, structure, carrier) not in physical.NULLSAFE_JOIN_CELLS
    ):
        return None
    return (family, kind, structure, carrier)


def _json_value(text):
    import json

    try:
        return json.loads(text)
    except (TypeError, ValueError):
        return None


def _reads_a_parameter(records, function, address):
    """Whether this argument of aggregate ``function`` reads a query
    parameter, below an operation or through a `let:` value, which
    compile_query refuses (PIE-S2355) except through a `let:` name that is
    the whole argument of `count`, `avg`, `min` or `max`."""
    if address.kind == "read" and function in ("count", "avg", "min", "max"):
        return False
    address = _let_value(records, address)
    return address.kind == "parameter_read" or (
        address.kind == "operation"
        and any(
            _reads_a_parameter(records, None, o)
            for o in records[address].get("operands")
        )
    )


def _let_value(records, address):
    """What ``address`` holds when it reads a `let:` name of its own
    statement: the `let:` value, through the stages that carry it on, a
    GROUP BY key included; ``address`` itself for a read of an input field,
    of an aggregate value or of any other record."""
    if address.kind != "read":
        return address
    owner = records[records[records[address].get("use")].get("consumer")].get("owner")
    while address.kind == "read":
        port = records[records[address].get("port")]
        stage = port.get("owner")
        if (
            stage.kind not in ("row", "window", "aggregate")
            or records[stage].get("owner") != owner
        ):
            break
        if port.get("source").kind != "read" and (
            stage.kind != "row" or records[stage].get("stage") != "let"
        ):
            break
        address = port.get("source")
    return address


def _reads_a_let_value(records, address):
    """Whether ``address`` reads a computed `let:` value of its own statement,
    itself or below its operations. compile_query refuses a `let:` name as
    an aggregate order key (PIE-S2104, PIE-S2333), in a generator, which
    reads only fields of its member (PIE-S2102, PIE-S2334), and in a window's
    value (PIE-S2103, PIE-S2104); an alias `let:` name reads as the field it
    renames, a known equivalence of that field's form."""
    if address.kind == "operation":
        return any(
            _reads_a_let_value(records, o) for o in records[address].get("operands")
        )
    return address.kind == "read" and _let_value(records, address).kind != "read"


def _field_operands(function, operands):
    """The operands of aggregate ``function`` that compile_query writes over
    fields alone, so that none reads a computed `let:` value
    (`_reads_a_let_value`): each input of a conditional count or sum and of a
    test of the group, whose generator reads only fields of its member
    (PIE-S2102, PIE-S2334). A `string_agg` delimiter reads a `let:` name
    anywhere in it as its value, as the first argument does (PL.48 (1))."""
    from pietto._project import project_sql_emission_aggregation as grouping

    return operands if function in grouping.FILTERED_FUNCTIONS else ()


def _source_argument(records, function, argument):
    """Whether compile_query admits this aggregate argument: the semantic
    shape law (`is_supported_semantic_aggregate_argument_expression`)
    restated over the records, without building a source expression. A read
    is a field, a literal or a query parameter a constant (PIE-S2355 is
    `_reads_a_parameter`'s), and a row operation an operator or call over
    them; any other record is no admitted form. A `let:` name that is the
    whole argument is its value, as the semantic layer expands it, except
    under `min` and `max`, which read the name as a field. Inside the
    argument a `let:` name is its value too under `count`, `count_distinct`,
    `sum`, `avg`, `string_agg`, `first` and `last` (PL.48 (1)). Of these,
    `sum`, `avg`, `count` and `count_distinct` admit an operation, whose
    `leaves` follow each operand's value, so the law judges the value written
    in place, `sum(d + 1)` with `let d = value * 2` as `sum(value * 2 + 1)`;
    `string_agg` admits any `Text` argument; `first`, `last` and every other
    aggregate admit no operation."""
    from pietto.semantic.aggregates import (
        is_supported_count_argument,
        is_supported_numeric_argument,
    )
    from pietto.semantic.model import TypeKind

    def leaves(address, unary, binary, calls):
        """The reads and constants below ``address``, a `let:` value already
        followed, through these operators and one-argument calls, following
        each operand's `let:` value; None for any other form."""
        if address.kind != "operation":
            return (records[address],)
        role, token = records[address].get("operator")
        operands = tuple(
            _let_value(records, o) for o in records[address].get("operands")
        )
        if not (
            (role, len(operands)) == ("unary", 1)
            and token in unary
            or (role, len(operands)) == ("binary", 2)
            and token in binary
            and (
                # An arithmetic `null` has no type of its own (count's law).
                token in ("and", "or")
                or all(o.kind != "null_literal" for o in operands)
            )
            or (role, len(operands)) == ("scalar_call", 1)
            and token in calls
        ):
            return None
        found = tuple(leaves(o, unary, binary, calls) for o in operands)
        return None if None in found else sum(found, ())

    def builtin(*names):
        resolved = argument.value_type.resolved_type
        return resolved.kind is TypeKind.BUILTIN and resolved.name in names

    address = argument.address
    if function not in ("min", "max"):
        address = _let_value(records, address)
    if address.kind == "read":
        return True
    if function in ("sum", "avg"):
        found = leaves(address, ("+", "-"), ("+", "-", "*"), ())
        if not found or all(r.address.kind != "read" for r in found):
            return False
        constants = tuple(r for r in found if r.address.kind != "read")
        if not constants:
            return is_supported_numeric_argument(argument.value_type)
        return builtin("Int", "Float") and all(
            r.address.kind == "literal"
            and type(r.get("value").value) in (int, float)
            or r.address.kind == "parameter_read"
            and records[r.get("parameter")].get("tag") in ("Int", "Float")
            for r in constants
        )
    if function == "count":
        found = leaves(
            address,
            ("+", "-"),
            ("+", "-", "*", "%", "and", "or"),
            ("lower", "trim", "len"),
        )
        kinds = ("read", "literal", "null_literal", "parameter_read")
        return (
            bool(found)
            and any(r.address.kind == "read" for r in found)
            and all(r.address.kind in kinds for r in found)
            and is_supported_count_argument(argument.value_type)
        )
    if function == "count_distinct":
        found = leaves(address, (), (), ("lower", "trim"))
        return builtin("Text") and found is not None and found[0].address.kind == "read"
    return function == "string_agg" and builtin("Text")


def _ordered_value_type(records, record, typed):
    """The result type of one compiled aggregate value: a `first` or `last` of
    an aggregation without GROUP BY may read an empty input, which gives None;
    None when its aggregation's mode is not one of the two."""
    if typed is None or record.get("function") not in ("first", "last"):
        return typed
    modes = {
        parent.get("mode")
        for parent in records.values()
        if parent.address.kind == "aggregate" and record.address in parent.get("values")
    }
    if modes not in ({"grouped"}, {"global"}):
        return None
    return ordered_value_result(typed, grouped=modes == {"grouped"})


def _spread_cell(records, entry, family):
    """The S05 cell of a MySQL bundle, from its records alone; None elsewhere."""
    if family != "mysql":
        return None
    from pietto._project.project_sql_emission_aggregation import (
        mysql_compiled_spread_cell,
    )

    return mysql_compiled_spread_cell(records, entry)


def derive_compiled_semantics(root, values, parameters=None):
    """Derive resolved scalar inputs without calling any source elaborator.

    ``parameters`` is None for the unbound template; a binding re-derives every
    fact from its exact values."""
    import json
    from pietto._project.project_sql_emission_contract import canonical
    from pietto._project.model import CompiledProjectInput
    from pietto._project import project_sql_emission_paired as pairing
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_sql_emission_parameters import literal_representation
    from pietto._project.module_attribution import compiled_declarations
    from pietto._project.project_compiled_schema import (
        COLLECT_OPERATOR,
        Address,
        CompiledError,
        Scalar,
        scalar_read_port,
    )
    from pietto._project.project_sql_emission_parameters import value_valid
    from pietto.semantic.expressions import (
        resolved_literal_value_type,
        resolved_unary_value_type,
        resolved_binary_value_type,
        resolved_comparison_value_type,
        resolved_like_value_type,
    )
    from pietto.semantic.model import (
        EffectiveNullability,
        ResolvedType,
        TypeKind,
        ValueType,
        ValueTypeKind,
    )

    if type(root) is not CompiledProjectInput or type(values) is not tuple:
        raise CompiledError("COMPILED_BINDING_INPUT")
    root.verify()
    records = root.records
    from pietto._project.project_compiled_schema import selected_records

    executable = selected_records(records, records[root.description.query])
    slots = tuple(r for r in records.values() if r.address.kind == "slot")
    family = records[Address("target", 0)].get("family")
    spread_cell = _spread_cell(records, records[root.description.query], family)
    mysql_cells = (
        physical.mysql_compiled_scalar_cells(records, records[root.description.query])
        if family == "mysql"
        else {}
    )
    if family == "mysql" and not physical.mysql_compiled_typed_cells(
        records, records[root.description.query]
    ):
        raise CompiledError("COMPILED_PHYSICAL_DOMAIN")
    ranked = _ranked_values(records, records[root.description.query], family)
    mysql_checked, mysql_sums, mysql_remainders, mysql_divisions, mysql_floats = (
        physical.mysql_compiled_cells(records, records[root.description.query])
        if family == "mysql"
        else (frozenset(), frozenset(), frozenset(), frozenset(), frozenset())
    )
    if family == "mysql":
        mysql_floats |= physical.mysql_compiled_float_statement(
            records, records[root.description.query]
        ) | physical.mysql_compiled_float_join_statement(
            records, records[root.description.query]
        )
    mysql_s03 = (
        physical.mysql_s03_compiled(records, records[root.description.query])
        if family == "mysql"
        else frozenset()
    )
    from pietto._project import project_sql_emission_joins as joining

    if family != "postgres":
        problem = joining.compiled_sited_problem(records, executable)
        # This reader's own S14 pairing check.
        if problem is not None and pairing.compiled_form(records) is None:
            raise CompiledError(problem)
    if joining.compiled_joined_sited(records, executable):
        raise CompiledError("COMPILED_OPERATOR")
    if len(values) != len(slots):
        raise CompiledError("COMPILED_BINDING_SLOTS")
    replacements = {}
    for slot, value in zip(slots, values, strict=True):
        if not value_valid(slot.get("tag"), value, family):
            raise CompiledError("COMPILED_BINDING_VALUE")
        replacements[slot.get("literal")] = value
    _declared, bound = _compiled_parameter_values(records, parameters, family)
    from pietto._project import project_sql_emission_windows as window_counts

    # A header parameter read as a window offset, bucket count or position.
    counts = {
        address: role
        for r in records.values()
        if r.address.kind == "window_value"
        for role, address in r.get("arguments")
        if role in window_counts.COUNT_ROLES and address.kind == "parameter_read"
    }
    facts, active = {}, set()
    null_parents = {}
    for record in records.values():
        if record.address.kind != "operation":
            continue
        for position, operand in enumerate(record.get("operands")):
            if operand.kind == "null_literal":
                null_parents.setdefault(operand, []).append((record, position))

    def declared(value):
        if (
            type(value) is not tuple
            or len(value) != 2
            or value[0]
            not in (
                "Int",
                "Bool",
                "Float",
                "Text",
                "Decimal",
                "Date",
                "Timestamp",
                "UUID",
            )
            or value[1] not in ("non_null", "nullable", "unknown")
        ):
            raise CompiledError("COMPILED_LOGICAL_TYPE")
        return ValueType(
            ResolvedType(value[0], TypeKind.BUILTIN),
            EffectiveNullability(value[1]),
        )

    def dependencies(record) -> tuple[Address, ...]:
        kind, get = record.address.kind, record.get
        if kind == "field":
            forwarded = unnest_field_source(records, record)
            return () if forwarded is None else (forwarded,)
        if kind == "operation" and get("operator") == COLLECT_OPERATOR:
            # A Collect reads its let's whole terminal result unit (S09).
            if get("operands"):
                raise CompiledError("COMPILED_BLOCK_READ")
            return compiled_collected_ports(records, record.address)
        if kind == "operation" and get("operator") == ("scalar", "scalar"):
            # A scalar read reads the one producer output its block use names.
            port = scalar_read_port(records, record.address)
            if port is None or get("operands"):
                raise CompiledError("COMPILED_BLOCK_READ")
            return (port,)
        if kind == "operation":
            return get("operands")
        if kind == "aggregate_value":
            return get("arguments")
        if kind == "set_value":
            return get("inputs")
        if kind == "join_value" or (
            kind == "port"
            and get("owner").kind == "join"
            and get("source").kind == "port"
        ):
            join = records[get("owner")]
            return (
                get("input") if kind == "join_value" else get("source"),
                *(
                    a
                    for e in join.get("equalities")
                    for a in (records[e].get("left"), records[e].get("right"))
                ),
                *(
                    (join.get("predicate"),)
                    if join.get("predicate") is not None
                    else ()
                ),
            )
        if kind == "window_value":
            spec = records[get("specification")]
            return (
                *get("inputs"),
                *(a for _, a in get("arguments") if a.kind != "null_literal"),
                *spec.get("partition"),
                *(a for a, _, _ in spec.get("ordering")),
            )
        if kind == "port":
            return (get("source"),)
        if kind == "read":
            return (get("port"),)
        return ()

    scalar_kinds = {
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
    }
    for address in records:
        if address.kind not in scalar_kinds:
            continue
        if address.kind == "null_literal":
            # A contextual NULL has no leaf type. Its retained parent edge supplies
            # the only admitted local constraint after the non-NULL siblings exist.
            continue
        pending = [(address, False)]
        while pending:
            ref, returning = pending.pop()
            if ref in facts:
                continue
            record = records[ref]
            if not returning:
                if ref in active:
                    raise CompiledError("COMPILED_VALUE_CYCLE")
                active.add(ref)
                pending.append((ref, True))
                children = dependencies(record)
                if type(children) is not tuple or any(
                    type(child) is not Address
                    or child not in records
                    or child.kind not in scalar_kinds
                    for child in children
                ):
                    raise CompiledError("COMPILED_VALUE_DEPENDENCY")
                pending.extend(
                    (child, False)
                    for child in reversed(
                        tuple(
                            sorted(
                                children,
                                key=lambda child: child.kind == "null_literal",
                            )
                        )
                    )
                )
                continue
            active.remove(ref)
            kind, get = record.address.kind, record.get
            value, operator, operands = None, None, dependencies(record)
            physical_required = ref in executable
            origin = "unsupported"
            type_parameters = None
            introduction, nulling = None, ()
            nested = None
            if kind == "field":
                origin = "field"
                type_parameters = get("decimal")
                typed = declared(get("logical"))
                if operands:
                    child = facts[operands[0]]
                    if (
                        child.value_type != typed
                        or child.nested is not None
                        or child.parameters != type_parameters
                    ):
                        raise CompiledError("COMPILED_UNNEST_FIELD")
                    realized = child.realization if physical_required else None
                    if physical_required:
                        described = json.loads(get("physical"))
                        if realized is None or canonical(described) != canonical(
                            {
                                "storage": realized.storage,
                                "nullable": realized.nullable,
                                "domain": realized.domain,
                            }
                        ):
                            raise CompiledError("COMPILED_UNNEST_FIELD")
                elif physical_required:
                    described = json.loads(get("physical"))
                    realized = physical.source_realization(
                        physical.Realization(
                            typed.resolved_type.name,
                            described["storage"],
                            described["nullable"],
                            described["domain"],
                        )
                    )
                    if realized is None:
                        raise CompiledError("COMPILED_FIELD_DOMAIN")
                else:
                    realized = None
            elif kind == "literal":
                origin = "literal"
                original = get("value")
                if type(original) is not Scalar:
                    raise CompiledError("COMPILED_LITERAL")
                value = replacements.get(ref, original.value)
                if not value_valid(original.tag, value, family):
                    raise CompiledError("COMPILED_BINDING_VALUE")
                typed = resolved_literal_value_type(value)
                if physical_required:
                    described = literal_representation(original.tag, value, family)
                    realized = physical.Realization(
                        original.tag,
                        described["storage"],
                        described["nullable"],
                        described["domain"],
                        (value, value)
                        if original.tag == "Int" and type(value) is int
                        else None,
                    )
                else:
                    realized = None
            elif kind == "parameter_read":
                origin = "parameter"
                declaration = records[get("parameter")]
                nullable = declaration.get("nullable")
                typed = ValueType(
                    ResolvedType(declaration.get("tag"), TypeKind.BUILTIN),
                    EffectiveNullability.NULLABLE
                    if nullable
                    else EffectiveNullability.NON_NULL,
                )
                if not physical_required:
                    realized = None
                elif ref in counts:
                    if declaration.get("tag") != "Int" or nullable:
                        raise CompiledError("COMPILED_WINDOW_PARAMETER")
                    realized = window_counts.count_realization(
                        family,
                        counts[ref],
                        bound=bound is not None,
                        value=None if bound is None else bound[declaration.address],
                    )
                    if realized is None:
                        raise CompiledError("COMPILED_PHYSICAL_DOMAIN")
                else:
                    realized = physical.parameter_realization(
                        family,
                        declaration.get("tag"),
                        nullable,
                        bound=bound is not None,
                        value=None if bound is None else bound[declaration.address],
                        decimal=declaration.get("decimal"),
                    )
            elif kind == "null_literal":
                site = records[get("site")]
                if site.get("reason") != "contextual_typed_null":
                    raise CompiledError("COMPILED_NULL_CONTEXT")
                candidates = []
                for parent, position in null_parents.get(ref, ()):
                    role, token = parent.get("operator")
                    parent_operands = parent.get("operands")
                    if (
                        role == "exists"
                        and token == "exists"
                        and position == 0
                        and len(parent_operands) == 1
                    ):
                        candidates.append("Bool")
                    elif role == "conditional" and position == 1:
                        candidates.append("Bool")
                    elif role == "conditional" and position in (0, 2):
                        sibling = parent_operands[2 if position == 0 else 0]
                        if sibling in facts:
                            candidates.append(facts[sibling].value_type)
                    elif (
                        role == "binary"
                        and token in ("+", "-", "*", "/", "%")
                        and len(parent_operands) == 2
                    ):
                        # An arithmetic NULL takes its other operand's type (D-12),
                        # the Int its rendering CASTs to.
                        sibling = parent_operands[1 - position]
                        if sibling in facts:
                            candidates.append(facts[sibling].value_type)
                    elif role in {"membership", "scalar_call"} and (
                        role == "membership" or token in {"coalesce", "nullif"}
                    ):
                        candidates.extend(
                            facts[operand].value_type
                            for operand in parent_operands
                            if operand != ref and operand in facts
                        )
                    elif role == "relation_membership" and position == 0:
                        # A bare NULL left value takes the read column's type.
                        candidates.extend(
                            declared(port.get("logical"))
                            for use in records.values()
                            if use.address.kind == "expression_block_use"
                            and use.get("operation") == parent.address
                            for port in records.values()
                            if port.address.kind == "port"
                            and port.get("owner") == use.get("producer")
                        )
                    elif role == "scalar_call":
                        from pietto.semantic.catalog import builtin_signature

                        signature = builtin_signature(token, len(parent_operands))
                        if signature is not None and position < len(
                            signature.parameter_types
                        ):
                            candidates.append(signature.parameter_types[position])
                resolved = []
                for candidate in candidates:
                    if isinstance(candidate, str):
                        if candidate in {"Int|Decimal", "T"}:
                            continue
                        candidate = ValueType(
                            ResolvedType(candidate, TypeKind.BUILTIN),
                            EffectiveNullability.NULLABLE,
                        )
                    if candidate.kind is ValueTypeKind.KNOWN:
                        resolved.append(candidate.resolved_type)
                if not resolved or any(item != resolved[0] for item in resolved[1:]):
                    raise CompiledError("COMPILED_NULL_CONTEXT")
                typed = ValueType(resolved[0], EffectiveNullability.NULLABLE)
                origin = "literal"
                if physical_required:
                    realized = physical.Realization(
                        typed.resolved_type.name,
                        {"kind": "typed_null"},
                        True,
                        {"kind": "typed_null"},
                    )
                else:
                    realized = None
            elif kind == "aggregate_value":
                origin = "aggregate"
                from pietto.semantic.aggregates import (
                    filtered_aggregate_result_value_type,
                    semantic_aggregate_result_value_type,
                )
                from pietto._project import project_sql_emission_aggregation as grouping

                function = get("function")
                if function not in grouping.SPELLING or not grouping.signature_arity(
                    function, len(operands)
                ):
                    raise CompiledError("COMPILED_AGGREGATE_SIGNATURE")
                if any(
                    _reads_a_parameter(records, function, o) for o in operands
                ) or any(
                    _reads_a_let_value(records, o)
                    for o in (
                        *_field_operands(function, operands),
                        *(records[o].get("value") for o in get("order_by")),
                    )
                ):
                    raise CompiledError("COMPILED_AGGREGATE_ARGUMENT")
                # A MySQL distinct-tuple count reads only in a paired form (only
                # S11's hold one).
                paired = (
                    function == "count_distinct_tuple"
                    and pairing.compiled_form(records) is not None
                )
                if function == "count_distinct_tuple" and any(
                    physical_required
                    and grouping.resolved_argument_problem(
                        function,
                        facts[operand].address.kind == "read",
                        facts[operand].realization,
                        family,
                        paired=paired,
                    )
                    is not None
                    or semantic_aggregate_result_value_type(
                        "count_distinct", facts[operand].value_type
                    )
                    is None
                    for operand in operands[1:]
                ):
                    # Each field of a distinct-tuple count is one direct read.
                    raise CompiledError("COMPILED_AGGREGATE_ARGUMENT")
                argument = None if not operands else facts[operands[0]]
                delimiter = None if len(operands) < 2 else facts[operands[1]]
                if (
                    physical_required
                    and function == "string_agg"
                    and (
                        argument is None
                        or delimiter is None
                        or grouping.string_agg_argument_problem(argument.realization)
                        is not None
                        or grouping.string_agg_argument_problem(delimiter.realization)
                        is not None
                    )
                ):
                    raise CompiledError("COMPILED_AGGREGATE_ARGUMENT")
                if function == "quantile" and (
                    delimiter is None or delimiter.address.kind != "literal"
                ):
                    # Its fraction is a literal, never a read.
                    raise CompiledError("COMPILED_AGGREGATE_ARGUMENT")
                if function in grouping.FILTERED_FUNCTIONS:
                    inputs = tuple(facts[operand] for operand in operands)
                    if (
                        physical_required
                        and grouping.resolved_filtered_problem(
                            function,
                            tuple(
                                (item.address.kind, item.realization) for item in inputs
                            ),
                            family,
                            paired=pairing.compiled_form(records) is not None,
                            mysql_s03=ref in mysql_s03,
                            mysql_sum=ref in mysql_sums,
                        )
                        is not None
                    ):
                        raise CompiledError("COMPILED_AGGREGATE_ARGUMENT")
                    typed = filtered_aggregate_result_value_type(
                        function, tuple(item.value_type for item in inputs)
                    )
                else:
                    # Each field of a distinct-tuple count is an argument.
                    members = (
                        operands if function == "count_distinct_tuple" else operands[:1]
                    )
                    if not all(
                        _source_argument(records, function, facts[o]) for o in members
                    ):
                        raise CompiledError("COMPILED_AGGREGATE_ARGUMENT")
                    if (
                        physical_required
                        and function != "string_agg"
                        and argument is not None
                        and (
                            argument.address.kind not in {"read", "operation"}
                            or grouping.resolved_argument_problem(
                                function,
                                argument.address.kind == "read",
                                argument.realization,
                                family,
                                ref in mysql_sums,
                                cell=ref == spread_cell,
                                ranked=record.address in ranked,
                                mysql_s03=ref in mysql_s03,
                                paired=paired,
                            )
                            is not None
                        )
                    ):
                        raise CompiledError("COMPILED_AGGREGATE_ARGUMENT")
                    typed = _ordered_value_type(
                        records,
                        record,
                        semantic_aggregate_result_value_type(
                            "count_distinct"
                            if function == "count_distinct_tuple"
                            else function,
                            None if argument is None else argument.value_type,
                        ),
                    )
                if typed is None or typed != declared(get("logical")):
                    raise CompiledError("COMPILED_AGGREGATE_TYPE")
                if physical_required:
                    realized, problem = grouping.result_realization(
                        family,
                        function,
                        argument,
                        (
                            typed.resolved_type.name,
                            physical.NULLABILITY[typed.nullability],
                        ),
                    )
                    if realized is None or problem is not None:
                        raise CompiledError("COMPILED_AGGREGATE_DOMAIN")
                else:
                    realized = None
            elif kind == "join_value" or (
                kind == "port"
                and get("owner").kind == "join"
                and get("source").kind == "port"
            ):
                from pietto._project.project_sql_plan_joins import (
                    compiled_join_rejections,
                )
                from pietto._project.project_sql_emission_joins import (
                    resolved_port_realization,
                )

                join = records[get("owner")]
                if kind == "join_value":
                    read = records[get("input")]
                    incoming = facts[read.address]
                    use = records[read.get("use")]
                    input_port = read.get("port")
                else:
                    uses = tuple(records[address] for address in join.get("inputs"))
                    pairs = tuple(
                        (use, port)
                        for use in (
                            uses[:1] if join.get("kind") in ("semi", "anti") else uses
                        )
                        for port in use.get("ports")
                    )
                    ordinal = get("ordinal")
                    if (
                        type(ordinal) is not int
                        or not 0 <= ordinal < len(pairs)
                        or pairs[ordinal][1] != get("source")
                    ):
                        raise CompiledError("COMPILED_HIDDEN_JOIN_PORT")
                    use, input_port = pairs[ordinal]
                    incoming = facts[input_port]
                    if incoming.nested is None:
                        raise CompiledError("COMPILED_HIDDEN_JOIN_PORT")
                    value = incoming.value
                rejected = (use.address, input_port) in compiled_join_rejections(
                    records, join
                )
                from pietto._project.project_current_joins import (
                    resolved_join_field_nullability,
                )
                from pietto.ast_nodes import AuthoredJoinKind
                from pietto._project.model import ProjectRowFieldNullability

                preserve = (
                    use.get("ordinal") == 0 and use.get("producer").kind == "join"
                )
                introduction = incoming.introduction if preserve else use.address
                nulling = incoming.nulling if preserve else ()
                if join.get("kind") == "full" or (
                    join.get("kind"),
                    use.get("ordinal"),
                ) in (("left", 1), ("right", 0)):
                    nulling = (*nulling, join.address)
                nullable = EffectiveNullability(
                    resolved_join_field_nullability(
                        AuthoredJoinKind(join.get("kind")),
                        ProjectRowFieldNullability(
                            incoming.value_type.nullability.value
                        ),
                        bool(nulling),
                        rejected,
                    ).value
                )
                origin, type_parameters = incoming.origin, incoming.parameters
                typed = ValueType(incoming.value_type.resolved_type, nullable)
                if incoming.nested is not None:
                    if get("logical") != ("collection", nullable.value):
                        raise CompiledError("COMPILED_JOIN_NULLABILITY")
                    nested, realized = incoming.nested, None
                elif typed != declared(get("logical")):
                    raise CompiledError("COMPILED_JOIN_NULLABILITY")
                elif physical_required:
                    realized, problem = resolved_port_realization(
                        typed.resolved_type.name,
                        physical.NULLABILITY[nullable],
                        incoming.realization,
                        outer=True,
                        proved=rejected,
                    )
                    if realized is None or problem is not None:
                        raise CompiledError("COMPILED_JOIN_DOMAIN")
                else:
                    realized = None
            elif kind == "set_value":
                from pietto._project.project_set_operations import (
                    resolved_set_nullability,
                )
                from pietto._project.project_row_equivalence import (
                    resolved_builtin_equivalence_reason,
                )
                from pietto._project import project_sql_emission_sets as setting
                from pietto._project.model import ProjectRowFieldNullability
                from pietto.ast_nodes import SetOperationKind, SetOperationQuantifier

                operation = records[get("owner")]
                inputs = tuple(facts[a] for a in operands)
                first = inputs[0]
                if any(
                    i.value_type.resolved_type != first.value_type.resolved_type
                    or i.parameters != first.parameters
                    for i in inputs
                ):
                    raise CompiledError("COMPILED_SET_TYPE")
                type_parameters = first.parameters
                set_kind, quantifier = (
                    SetOperationKind(operation.get("kind")),
                    SetOperationQuantifier(operation.get("quantifier")),
                )
                nullable = resolved_set_nullability(
                    set_kind,
                    tuple(
                        ProjectRowFieldNullability(i.value_type.nullability.value)
                        for i in inputs
                    ),
                )
                typed = ValueType(
                    first.value_type.resolved_type, EffectiveNullability(nullable.value)
                )
                if typed != declared(get("logical")):
                    raise CompiledError("COMPILED_SET_NULLABILITY")
                reasons = tuple(
                    resolved_builtin_equivalence_reason(i.value_type.resolved_type.name)
                    for i in inputs
                )
                if physical_required:
                    realized, problem = setting.resolved_column_realization(
                        set_kind,
                        quantifier,
                        physical.NULLABILITY[typed.nullability],
                        inputs,
                        reasons,
                    )
                    if realized is None or problem is not None:
                        raise CompiledError("COMPILED_SET_DOMAIN")
                else:
                    realized = None
            elif kind == "window_value":
                from pietto._project import project_sql_emission_windows as windowing
                from pietto._project import (
                    project_sql_emission_parameters as parameter_physical,
                )
                from pietto._project.project_sql_plan_windows import (
                    resolved_result_type,
                )

                origin = "window"
                function = get("function")
                static = windowing.resolved_arguments(
                    function, get("arguments"), records, family
                )
                value_reads = tuple(
                    a for role, a in get("arguments") if role == "value"
                )
                if any(_reads_a_let_value(records, a) for a in value_reads):
                    # A window's value is a field (an alias `let:` reads as one).
                    raise CompiledError("COMPILED_WINDOW_ARGUMENT")
                argument = facts[value_reads[0]] if value_reads else None
                typed = resolved_result_type(
                    function, None if argument is None else argument.value_type, static
                )
                type_parameters = None if argument is None else argument.parameters
                if typed != declared(get("logical")):
                    raise CompiledError("COMPILED_WINDOW_TYPE")
                retained = (
                    typed.resolved_type.name,
                    physical.NULLABILITY[typed.nullability],
                )
                if physical_required:
                    if argument is None or function in windowing.AGGREGATE:
                        # An aggregate over a window keeps R13's argument law.
                        realized_arguments = (
                            ()
                            if argument is None
                            else (windowing.WindowArgument(0, "value", argument),)
                        )
                        problem = windowing.aggregate_argument_problem(
                            family, function, realized_arguments
                        )
                        realized, problem = (
                            (None, problem)
                            if problem is not None
                            else windowing.result_realization(
                                family, function, realized_arguments, retained
                            )
                        )
                    else:
                        defaults = tuple(v for role, v in static if role == "default")
                        default = (
                            None
                            if not defaults
                            else "NULL"
                            if defaults[0] is None
                            else windowing.BINDING_DEFAULT
                            if type(defaults[0]) is windowing.ParameterStatic
                            else windowing._text_literal(defaults[0], family)
                            if type(defaults[0]) is str
                            and typed.resolved_type.name == "Text"
                            else str(defaults[0])
                        )
                        realized, problem = windowing.resolved_value_result(
                            family,
                            argument.realization,
                            # A parameter value is its carrier anchor: MySQL
                            # reads a SIGNED anchor like a literal's.
                            (
                                "literal"
                                if parameter_physical.PHYSICAL[family][
                                    argument.value_type.resolved_type.name
                                ]
                                == "my_signed_int"
                                else "unsupported"
                            )
                            if value_reads[0].kind == "parameter_read"
                            else argument.origin,
                            default,
                            retained,
                        )
                    if realized is None or problem is not None:
                        raise CompiledError("COMPILED_WINDOW_DOMAIN")
                else:
                    realized = None
            elif kind == "operation" and get("operator") == COLLECT_OPERATOR:
                # A nested value: no scalar realization, so every scalar reader
                # of it fails closed (Phase71 S09).
                if get("logical") != ("collection", "non_null"):
                    raise CompiledError("COMPILED_COLLECT_LOGICAL")
                origin, operator = "collect", COLLECT_OPERATOR
                nested = _compiled_nested_type(
                    records, ref, tuple(facts[child] for child in operands)
                )
                typed, realized = compiled_nested_value(), None
            elif kind == "operation" and get("operator")[0] == "list":
                # A list operation (S06) over its row's collected field: `len`
                # and `sum` an Int, `any` a Bool, NULL exactly when the
                # container may be missing; a sum adds Int elements and the
                # tests are Bool.
                token = get("operator")[1]
                read = facts[operands[0]]
                if read.nested is None or token not in ("len", "sum", "any"):
                    raise CompiledError("COMPILED_LIST_READ")
                parts = tuple(facts[child].value_type for child in operands[1:])
                wanted = {"len": (), "any": ("Bool",)}.get(
                    token, ("Int",) if len(parts) == 1 else ("Int", "Bool")
                )
                if tuple(item.resolved_type.name for item in parts) != wanted:
                    raise CompiledError("COMPILED_OPERATOR_TYPE")
                origin, operator = "list", get("operator")
                container = read.value_type.nullability
                typed = ValueType(
                    ResolvedType("Bool" if token == "any" else "Int", TypeKind.BUILTIN),
                    container,
                )
                if typed != declared(get("logical")):
                    raise CompiledError("COMPILED_OPERATOR_TYPE")
                nullable = physical.NULLABILITY[container]
                realized = (
                    physical._bool(family, nullable)
                    if token == "any"
                    else physical._checked_int(
                        {"kind": "pg_int8"},
                        0 if token == "len" else physical.SIGNED64[0],
                        physical.SIGNED64[1],
                        nullable,
                    )
                )
                if family != "postgres" or realized is None:
                    raise CompiledError("COMPILED_LIST_DOMAIN")
            elif kind in ("port", "read"):
                origin = facts[operands[0]].origin
                value = facts[operands[0]].value
                type_parameters = facts[operands[0]].parameters
                introduction, nulling = (
                    facts[operands[0]].introduction,
                    facts[operands[0]].nulling,
                )
                if kind == "port" and get("owner").kind == "aggregate":
                    origin = "aggregate"
                typed = facts[operands[0]].value_type
                realized = facts[operands[0]].realization
                nested = facts[operands[0]].nested
                if kind == "port" and (
                    get("logical") != ("collection", typed.nullability.value)
                    if nested is not None
                    else declared(get("logical")) != typed
                ):
                    raise CompiledError("COMPILED_PORT_TYPE")
                if kind == "read" and get("role") == "capture":
                    typed, realized = _captured(records, ref, typed, realized)
            else:
                operator = get("operator")
                if type(operator) is not tuple or len(operator) != 2:
                    raise CompiledError("COMPILED_OPERATOR")
                role, token = operator
                arguments = tuple(facts[child].value_type for child in operands)
                error = None
                if (
                    role in {"unary", "not"}
                    and token in ("+", "-", "not")
                    and len(arguments) == 1
                ):
                    typed, error = resolved_unary_value_type(token, arguments[0])
                    origin = input_origin = facts[operands[0]].origin
                    if input_origin != "literal":
                        origin = "unsupported"
                elif (
                    role == "binary"
                    and token in ("+", "-", "*", "/", "%", "and", "or")
                    and len(arguments) == 2
                ):
                    typed, error = resolved_binary_value_type(token, *arguments)
                    typed = _null_arithmetic_type(
                        token, typed, tuple(child.kind for child in operands)
                    )
                elif (
                    role == "comparison"
                    and token in ("==", "!=", "<", "<=", ">", ">=", "like", "not like")
                    and len(arguments) == 2
                ):
                    typed, error = (
                        resolved_like_value_type(*arguments)
                        if token in ("like", "not like")
                        else resolved_comparison_value_type(*arguments)
                    )
                elif (
                    role == "null_test"
                    and token in ("is_null", "is_not_null")
                    and len(arguments) == 1
                ):
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.NON_NULL,
                    )
                elif role == "between" and len(arguments) == 3:
                    checked = tuple(
                        resolved_comparison_value_type(arguments[0], bound)
                        for bound in arguments[1:]
                    )
                    error = next((problem for _, problem in checked if problem), None)
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.UNKNOWN,
                    )
                elif role == "conditional" and len(arguments) == 3:
                    branches = (arguments[0], arguments[2])
                    error = (
                        None
                        if arguments[1].resolved_type.name == "Bool"
                        and branches[0].resolved_type == branches[1].resolved_type
                        else "conditional operands"
                    )
                    typed = ValueType(
                        branches[0].resolved_type,
                        max(
                            branches[0].nullability,
                            branches[1].nullability,
                            key=lambda item: ("non_null", "unknown", "nullable").index(
                                item.value
                            ),
                        ),
                    )
                elif role == "membership" and arguments:
                    error = (
                        None
                        if all(
                            item.resolved_type == arguments[0].resolved_type
                            for item in arguments
                        )
                        else "membership operands"
                    )
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.NON_NULL
                        if len(arguments) == 1
                        else max(
                            (item.nullability for item in arguments),
                            key=lambda item: ("non_null", "unknown", "nullable").index(
                                item.value
                            ),
                        ),
                    )
                elif (
                    role == "exists"
                    and token == "exists"
                    and (
                        not arguments
                        or len(arguments) == 1
                        and arguments[0].resolved_type.name == "Bool"
                    )
                ):
                    # An existence read of one whole producer block is never NULL.
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.NON_NULL,
                    )
                elif role == "scalar" and token == "scalar" and len(arguments) == 1:
                    # A scalar read is its column's type; no row reads NULL.
                    typed = ValueType(
                        arguments[0].resolved_type, EffectiveNullability.NULLABLE
                    )
                elif (
                    role == "relation_membership"
                    and token in {"in", "not_in"}
                    and len(arguments) == 1
                ):
                    # Three-valued membership in a whole producer block's one
                    # column is conservatively nullable.
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.NULLABLE,
                    )
                elif (
                    role == "cast"
                    and token in {"int_to_float", "int_to_text"}
                    and len(arguments) == 1
                ):
                    error = (
                        None
                        if arguments[0].resolved_type.name == "Int"
                        else "cast operand"
                    )
                    typed = ValueType(
                        ResolvedType(
                            "Float" if token == "int_to_float" else "Text",
                            TypeKind.BUILTIN,
                        ),
                        arguments[0].nullability,
                    )
                elif role == "scalar_call":
                    from pietto.semantic.catalog import builtin_signature

                    if token == "now":
                        # The UTC statement snapshot, never None.
                        error = "scalar call signature" if arguments else None
                        typed = ValueType(
                            ResolvedType("Timestamp", TypeKind.BUILTIN),
                            EffectiveNullability.NON_NULL,
                        )
                    elif token == "same_value":
                        # NULL-safe equality of `==` operands is never NULL.
                        error = (
                            resolved_comparison_value_type(*arguments)[1]
                            if len(arguments) == 2
                            else "same_value operands"
                        )
                        typed = ValueType(
                            ResolvedType("Bool", TypeKind.BUILTIN),
                            EffectiveNullability.NON_NULL,
                        )
                    elif token in {"coalesce", "nullif"}:
                        error = (
                            None
                            if (
                                len(arguments) >= 2
                                if token == "coalesce"
                                else len(arguments) == 2
                            )
                            and all(
                                item.resolved_type == arguments[0].resolved_type
                                for item in arguments
                            )
                            else "common call operands"
                        )
                        nullability = (
                            EffectiveNullability.NON_NULL
                            if token == "coalesce"
                            and any(
                                item.nullability is EffectiveNullability.NON_NULL
                                for item in arguments
                            )
                            else EffectiveNullability.UNKNOWN
                            if token == "coalesce"
                            and any(
                                item.nullability is EffectiveNullability.UNKNOWN
                                for item in arguments
                            )
                            else EffectiveNullability.NULLABLE
                            if token == "coalesce"
                            else EffectiveNullability.NULLABLE
                            if arguments[0].nullability is EffectiveNullability.NON_NULL
                            else arguments[0].nullability
                        )
                        typed = ValueType(arguments[0].resolved_type, nullability)
                    else:
                        signature = builtin_signature(token, len(arguments))
                        special = token in {"sign", "year", "month", "day"}
                        c5_kept = (
                            token == "round"
                            and len(arguments) in {1, 2}
                            and arguments[0].resolved_type.name in {"Decimal", "Float"}
                            and (
                                len(arguments) == 1
                                or arguments[1].resolved_type.name == "Int"
                            )
                        ) or (
                            token == "date_trunc"
                            and len(arguments) == 2
                            and arguments[0].resolved_type.name == "Text"
                            and arguments[1].resolved_type.name in {"Date", "Timestamp"}
                        )
                        c5_result = (
                            arguments[1]
                            if token == "date_trunc" and len(arguments) == 2
                            else arguments[0]
                        )
                        # `abs` keeps an Int or Float argument's type.
                        kept = (
                            token == "abs"
                            and len(arguments) == 1
                            and arguments[0].resolved_type.name in {"Int", "Float"}
                        )
                        error = (
                            None
                            if kept or c5_kept
                            else None
                            if token == "sign"
                            and len(arguments) == 1
                            and arguments[0].resolved_type.name in {"Int", "Decimal"}
                            else None
                            if token in {"year", "month", "day"}
                            and len(arguments) == 1
                            and arguments[0].resolved_type.name in {"Date", "Timestamp"}
                            else "scalar call signature"
                            if signature is None
                            or len(arguments) != len(signature.parameter_types)
                            or any(
                                argument.resolved_type.name != expected
                                for argument, expected in zip(
                                    arguments, signature.parameter_types, strict=True
                                )
                            )
                            else None
                        )
                        typed = ValueType(
                            ResolvedType(
                                "Int"
                                if special
                                else c5_result.resolved_type.name
                                if kept or c5_kept
                                else "<unknown>"
                                if signature is None
                                else signature.return_type,
                                TypeKind.BUILTIN
                                if special or c5_kept or signature is not None
                                else TypeKind.UNKNOWN,
                            ),
                            EffectiveNullability.UNKNOWN
                            if signature is None and not special and not c5_kept
                            else max(
                                (item.nullability for item in arguments),
                                key=lambda item: (
                                    "non_null",
                                    "unknown",
                                    "nullable",
                                ).index(item.value),
                            ),
                        )
                else:
                    raise CompiledError("COMPILED_OPERATOR")
                if error is not None or typed != declared(get("logical")):
                    raise CompiledError("COMPILED_OPERATOR_TYPE")
                if role == "unary":
                    literal_value = facts[operands[0]].value
                    if type(literal_value) in (int, float):
                        value = -literal_value if token == "-" else +literal_value
                input_facts = tuple(facts[child] for child in operands)
                if physical_required:
                    inputs = tuple(item.require_realization() for item in input_facts)
                    nullable = physical.NULLABILITY[typed.nullability]
                    tag = typed.resolved_type.name
                    problem = None
                    if role == "scalar_call":
                        from pietto.ir.model import SymbolId, SymbolNamespace

                        realized, problem = physical.resolved_scalar_call_realization(
                            family,
                            SymbolId(SymbolNamespace.CALLABLE, token),
                            tag,
                            nullable,
                            inputs,
                            static_values=tuple(
                                (fact.value_type.resolved_type.name, fact.value)
                                if fact.origin == "literal"
                                and type(fact.value) in (int, str)
                                else None
                                for fact in input_facts
                            ),
                            rows_both_sides=all(
                                _compiled_reads_row(records, child)
                                for child in operands
                            ),
                            float_cell=_compiled_float_cell(records, ref)
                            if family == "mysql" and token == "same_value"
                            else None,
                            cell=mysql_cells.get(ref),
                            mysql_checked=ref in mysql_checked,
                        )
                        if (
                            token == "same_value"
                            and _compiled_in_on(records, ref)
                            and _compiled_nullsafe_cell(records, ref) is None
                        ):
                            # A JOIN `on` `same_value` emits only in a cell.
                            problem = ("PIE-B1003", "match_condition_not_in_row_domain")
                    elif role == "conditional":
                        realized, problem = physical.resolved_conditional_realization(
                            family, tag, nullable, inputs
                        )
                    elif role == "membership":
                        realized, problem = physical.resolved_membership_realization(
                            family,
                            tag,
                            nullable,
                            inputs,
                            row_option_pair=_compiled_reads_row(records, operands[0])
                            and any(
                                _compiled_reads_row(records, child)
                                for child in operands[1:]
                            ),
                        )
                    elif role == "cast":
                        realized, problem = physical.resolved_cast_realization(
                            family, tag, nullable, inputs[0]
                        )
                    elif role == "between":
                        realized, problem = physical.resolved_between_realization(
                            family, tag, nullable, inputs
                        )
                    elif role in {"unary", "not"} and token == "not":
                        realized = physical._bool(family, nullable)
                    elif role == "binary":
                        realized, problem = physical.resolved_binary_realization(
                            family,
                            token,
                            tag,
                            nullable,
                            *inputs,
                            direct_decimal_sources=all(
                                item.origin == "field" for item in input_facts
                            ),
                            decimal_operand_origins=tuple(
                                "decimal"
                                if item.value_type.resolved_type.name == "Decimal"
                                and (
                                    item.origin == "field"
                                    or family == "postgres"
                                    and item.address.kind
                                    in {"read", "port", "operation"}
                                    and item.realization is not None
                                    and physical._decimal_parameters(
                                        family, item.realization
                                    )
                                    is not None
                                )
                                else "decimal_parameter"
                                if item.value_type.resolved_type.name == "Decimal"
                                and item.origin == "parameter"
                                else "int_literal"
                                if item.value_type.resolved_type.name == "Int"
                                and item.origin == "literal"
                                and type(item.value) is int
                                else "int"
                                if item.value_type.resolved_type.name == "Int"
                                and (
                                    item.origin == "field"
                                    or family == "postgres"
                                    and item.address.kind
                                    in {"read", "port", "operation"}
                                    and item.realization is not None
                                    and physical.proven_int_bounds(item.realization)
                                    is not None
                                )
                                else "int_parameter"
                                if item.value_type.resolved_type.name == "Int"
                                and item.origin == "parameter"
                                else None
                                for item in input_facts
                            ),
                            float_values=(
                                tuple(item.value for item in input_facts)
                                if all(
                                    _compiled_float_literal(records, child)
                                    and type(item.value) is float
                                    and math.isfinite(item.value)
                                    for child, item in zip(operands, input_facts)
                                )
                                else None
                            ),
                            mysql_checked=ref in mysql_checked,
                            mysql_remainder=ref in mysql_remainders,
                            mysql_division=ref in mysql_divisions,
                            mysql_float=ref in mysql_floats,
                            # This reader's own S17 pairing check.
                            paired=tag == "Decimal"
                            and pairing.compiled_form(records) is not None,
                        )
                    elif role == "comparison":
                        realized, problem = (
                            physical.resolved_like_realization(
                                family, tag, nullable, *inputs
                            )
                            if token in ("like", "not like")
                            else physical.resolved_comparison_realization(
                                family,
                                tag,
                                nullable,
                                *inputs,
                                operator=token,
                                rows_both_sides=all(
                                    _compiled_reads_row(records, child)
                                    for child in operands
                                ),
                                float_cell=_compiled_float_cell(records, ref)
                                if family == "mysql"
                                and token in ("==", "!=")
                                and inputs[0].tag == "Float"
                                else None,
                            )
                        )
                    elif role in {"null_test", "exists"}:
                        realized = physical._bool(family, False)
                    elif role == "scalar":
                        realized = physical.scalar_read_realization(inputs[0])
                    elif role == "relation_membership":
                        realized = physical._bool(family, nullable)
                    elif type(input_facts[0].value) in (int, float):
                        value = (
                            -input_facts[0].value
                            if token == "-"
                            else +input_facts[0].value
                        )
                        described = literal_representation(tag, value, family)
                        realized = physical.Realization(
                            tag,
                            described["storage"],
                            described["nullable"],
                            described["domain"],
                            (value, value)
                            if tag == "Int" and type(value) is int
                            else None,
                        )
                    elif tag == "Decimal" and (
                        # This reader's own S17 pairing check.
                        family == "postgres"
                        or pairing.compiled_form(records) is not None
                    ):
                        inner = inputs[0]
                        if physical._decimal_parameters(family, inner) is None:
                            raise CompiledError("COMPILED_UNARY_DOMAIN")
                        realized = physical.Realization(
                            "Decimal", inner.storage, nullable, inner.domain
                        )
                    elif tag == "Float":
                        realized = physical.float_sign(
                            family, inputs[0], nullable, ref in mysql_floats
                        )
                    else:
                        inner = inputs[0]
                        interval = physical.proven_int_bounds(inner)
                        if tag != "Int" or interval is None:
                            raise CompiledError("COMPILED_UNARY_DOMAIN")
                        low, high = (
                            (-interval[1], -interval[0]) if token == "-" else interval
                        )
                        realized = physical._unary_int(
                            family,
                            inner,
                            low,
                            high,
                            nullable,
                            ref in mysql_checked,
                        )
                    if realized is None or problem is not None:
                        raise CompiledError("COMPILED_PHYSICAL_DOMAIN")
                else:
                    realized = None
            if not physical_required:
                realized = None
            facts[ref] = CompiledScalarFact(
                root,
                ref,
                typed,
                value,
                operator,
                operands,
                realization=realized,
                origin=origin,
                parameters=type_parameters,
                introduction=introduction,
                nulling=nulling,
                nested=nested,
            )
    if set(facts) != {
        r.address for r in records.values() if r.address.kind in scalar_kinds
    }:
        raise CompiledError("COMPILED_NULL_CONTEXT")
    for record in records.values():
        if (
            record.address.kind != "expression_block_use"
            or records[record.get("operation")].get("operator")[0]
            != "relation_membership"
        ):
            continue
        # A membership read pairs its left value with its producer's one
        # column under the literal-list type and carrier rules of emission.
        columns = tuple(
            r.get("source")
            for r in records.values()
            if r.address.kind == "port" and r.get("owner") == record.get("producer")
        )
        operation = records[record.get("operation")]
        left = facts[operation.get("operands")[0]]
        if (
            len(columns) != 1
            or left.value_type.resolved_type
            != facts[columns[0]].value_type.resolved_type
        ):
            raise CompiledError("COMPILED_OPERATOR_TYPE")
        if operation.address in executable:
            realized, problem = physical.resolved_membership_realization(
                family,
                "Bool",
                True,
                (left.require_realization(), facts[columns[0]].require_realization()),
                row_option_pair=False,
            )
            if (
                realized is None
                or problem is not None
                or family == "mysql"
                and _compiled_float_membership(records, record, left.value_type)
            ):
                raise CompiledError("COMPILED_PHYSICAL_DOMAIN")
    retention = tuple(
        (r.address, project_joined_row_filter._SQL_ROW_RETENTION_EFFECTS)
        for r in records.values()
        if r.address.kind == "row" and r.get("predicate") is not None
    )
    from pietto._project.project_single_match import compiled_requests

    declarations = compiled_declarations(root)
    return CompiledCompletedSemanticResult(
        root,
        values,
        declarations,
        tuple(facts[address] for address in records if address in facts),
        retention,
        compiled_requests(root, declarations),
        parameters,
    )


def verify_compiled_semantics(value):
    """Independently inspect derived facts; never invoke their constructor."""
    import json
    from pietto._project.project_sql_emission_contract import canonical
    from pietto._project import project_sql_emission_paired as pairing
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_compiled_schema import Address, scalar_read_port
    from pietto._project.project_compiled_verification import need
    from pietto._project.project_sql_emission_parameters import (
        literal_representation,
        same_value,
        value_valid,
    )
    from pietto._project.project_sql_emission_rows import Realization, NULLABILITY
    from pietto._project.project_sql_emission_verification import (
        resolved_row_realization,
    )
    from pietto.semantic.expressions import (
        resolved_literal_value_type,
        resolved_unary_value_type,
        resolved_binary_value_type,
        resolved_comparison_value_type,
        resolved_like_value_type,
    )
    from pietto.semantic.model import (
        EffectiveNullability,
        ResolvedType,
        TypeKind,
        ValueType,
        ValueTypeKind,
    )

    from pietto._project.project_compiled_schema import COLLECT_OPERATOR

    need(type(value) is CompiledCompletedSemanticResult, "SEMANTIC_ROOT")
    value.root.verify()
    records = value.root.records
    from pietto._project.project_compiled_schema import selected_records

    executable = selected_records(records, records[value.root.description.query])
    from pietto._project.project_single_match import (
        CompiledSingleMatchRequest,
        ProjectSingleMatchScope,
        ProjectSingleMatchUnit,
    )
    from pietto._project.module_attribution import CompiledDeclarationOccurrence

    declarations = tuple(r for r in records.values() if r.address.kind == "declaration")
    need(
        type(value.declarations) is tuple
        and len(value.declarations) == len(declarations),
        "SEMANTIC_DECLARATIONS",
    )
    owners = {}
    for declaration, record in zip(value.declarations, declarations, strict=True):
        need(
            type(declaration) is CompiledDeclarationOccurrence
            and declaration.root is value.root
            and declaration.address == record.address
            and (
                declaration.module_path,
                declaration.module_position,
                declaration.declaration_position,
                declaration.namespace,
                declaration.kind,
                declaration.name,
                declaration.let_position,
            )
            == record.values,
            "SEMANTIC_DECLARATION",
        )
        owners[record.address] = declaration
    expected_requests = records[value.root.description.query].get("requests")
    need(
        type(value.single_match_requests) is tuple
        and len(value.single_match_requests) == len(expected_requests),
        "SEMANTIC_REQUEST_INVENTORY",
    )
    request_objects = {}
    for request, address in zip(
        value.single_match_requests, expected_requests, strict=True
    ):
        record = records[address]
        need(
            type(request) is CompiledSingleMatchRequest
            and request.root is value.root
            and request.address == address
            and request.owner is owners[record.get("owner")]
            and request.use is records[record.get("use")]
            and request.scope is ProjectSingleMatchScope(record.get("scope"))
            and request.unit is ProjectSingleMatchUnit(record.get("unit"))
            and request.path
            is (None if record.get("path") is None else records[record.get("path")])
            and request.hop == record.get("hop")
            and request.input_pairs == record.get("pairs"),
            "SEMANTIC_REQUEST",
        )
        need(
            address not in request_objects or request_objects[address] is request,
            "SEMANTIC_REQUEST_ALIAS",
        )
        request_objects[address] = request
    family = records[Address("target", 0)].get("family")
    spread_cell = _spread_cell(records, records[value.root.description.query], family)
    mysql_cells = (
        physical.mysql_compiled_scalar_cells(
            records, records[value.root.description.query]
        )
        if family == "mysql"
        else {}
    )
    need(
        family != "mysql"
        or physical.mysql_compiled_typed_cells(
            records, records[value.root.description.query]
        ),
        "SEMANTIC_DOMAIN",
    )
    ranked = _ranked_values(records, records[value.root.description.query], family)
    mysql_checked, mysql_sums, mysql_remainders, mysql_divisions, mysql_floats = (
        physical.mysql_compiled_cells(records, records[value.root.description.query])
        if family == "mysql"
        else (frozenset(), frozenset(), frozenset(), frozenset(), frozenset())
    )
    if family == "mysql":
        mysql_floats |= physical.mysql_compiled_float_statement(
            records, records[value.root.description.query]
        ) | physical.mysql_compiled_float_join_statement(
            records, records[value.root.description.query]
        )
    mysql_s03 = (
        physical.mysql_s03_compiled(records, records[value.root.description.query])
        if family == "mysql"
        else frozenset()
    )
    slots = tuple(r for r in records.values() if r.address.kind == "slot")
    need(
        type(value.values) is tuple and len(slots) == len(value.values),
        "SEMANTIC_BINDING",
    )
    replacements = {}
    for slot, scalar in zip(slots, value.values, strict=True):
        need(value_valid(slot.get("tag"), scalar, family), "SEMANTIC_BINDING")
        replacements[slot.get("literal")] = scalar
    declared_parameters = tuple(
        r for r in records.values() if r.address.kind == "parameter"
    )
    need(
        value.parameters is None
        or (
            type(value.parameters) is tuple
            and len(value.parameters) == len(declared_parameters)
            and all(
                r.get("nullable") if v is None else value_valid(r.get("tag"), v, family)
                for r, v in zip(declared_parameters, value.parameters, strict=True)
            )
        ),
        "SEMANTIC_BINDING",
    )
    bound_parameters = (
        None
        if value.parameters is None
        else dict(
            zip(
                (r.address for r in declared_parameters),
                value.parameters,
                strict=True,
            )
        )
    )
    # A window count parameter, against the emission verifier's own interval.
    from pietto._project.project_sql_emission_verification import (
        _COUNT_LOWER,
        _COUNT_STORAGE,
        _COUNT_UPPER,
    )

    count_roles = {
        address: role
        for r in records.values()
        if r.address.kind == "window_value"
        for role, address in r.get("arguments")
        if role in _COUNT_LOWER and address.kind == "parameter_read"
    }
    null_parents = {}
    for record in records.values():
        if record.address.kind != "operation":
            continue
        for position, operand in enumerate(record.get("operands")):
            if operand.kind == "null_literal":
                null_parents.setdefault(operand, []).append((record, position))
    expected_records = tuple(
        r
        for r in records.values()
        if r.address.kind
        in {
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
        }
    )
    need(
        type(value.facts) is tuple and len(value.facts) == len(expected_records),
        "SEMANTIC_INVENTORY",
    )
    by_address = {}
    for fact, record in zip(value.facts, expected_records, strict=True):
        need(
            type(fact) is CompiledScalarFact
            and fact.root is value.root
            and fact.address == record.address
            and fact.address not in by_address,
            "SEMANTIC_FACT",
        )
        need(
            type(fact.value_type) is ValueType
            and (
                type(fact.realization) is Realization
                if fact.address in executable and fact.nested is None
                else fact.realization is None
            ),
            "SEMANTIC_FACT_TYPE",
        )
        by_address[record.address] = fact
    checked, active = set(), set()
    for address in by_address:
        if address.kind == "null_literal":
            continue
        stack = [(address, False)]
        while stack:
            current, returning = stack.pop()
            if current in checked:
                continue
            record, actual = records[current], by_address[current]
            kind, get = record.address.kind, record.get
            collect = kind == "operation" and get("operator") == COLLECT_OPERATOR
            forwarded = (
                unnest_field_source(records, record) if kind == "field" else None
            )
            children = (
                (() if forwarded is None else (forwarded,))
                if kind == "field"
                else tuple(
                    port
                    for port in (scalar_read_port(records, current),)
                    if port is not None
                )
                if kind == "operation" and get("operator") == ("scalar", "scalar")
                else compiled_collected_ports(records, current)
                if collect
                else get("operands")
                if kind == "operation"
                else get("arguments")
                if kind == "aggregate_value"
                else get("inputs")
                if kind == "set_value"
                else (get("source"),)
                if kind == "port"
                else (get("port"),)
                if kind == "read"
                else ()
            )
            if kind == "join_value" or (
                kind == "port"
                and get("owner").kind == "join"
                and get("source").kind == "port"
            ):
                join = records[get("owner")]
                children = (
                    get("input") if kind == "join_value" else get("source"),
                    *(
                        a
                        for e in join.get("equalities")
                        for a in (records[e].get("left"), records[e].get("right"))
                    ),
                    *(
                        (join.get("predicate"),)
                        if join.get("predicate") is not None
                        else ()
                    ),
                )
            if kind == "window_value":
                spec = records[get("specification")]
                children = (
                    *get("inputs"),
                    *(a for _, a in get("arguments") if a.kind != "null_literal"),
                    *spec.get("partition"),
                    *(a for a, _, _ in spec.get("ordering")),
                )
            need(
                type(children) is tuple and all(c in by_address for c in children),
                "SEMANTIC_DEPENDENCY",
            )
            if not returning:
                need(current not in active, "SEMANTIC_CYCLE")
                active.add(current)
                stack.append((current, True))
                stack.extend(
                    (c, False)
                    for c in reversed(
                        tuple(
                            sorted(
                                children,
                                key=lambda child: child.kind == "null_literal",
                            )
                        )
                    )
                )
                continue
            active.remove(current)
            inputs = tuple(by_address[c] for c in children)
            expected_value, operator = None, None
            physical_required = current in executable
            origin = "unsupported"
            type_parameters = None
            introduction, nulling = None, ()
            nested = None
            if kind == "field":
                origin = "field"
                type_parameters = get("decimal")
                name, nullable = get("logical")
                typed = ValueType(
                    ResolvedType(name, TypeKind.BUILTIN), EffectiveNullability(nullable)
                )
                if inputs:
                    child = inputs[0]
                    if (
                        child.value_type != typed
                        or child.nested is not None
                        or child.parameters != type_parameters
                    ):
                        raise ValueError("COMPILED_SEMANTIC_UNNEST_FIELD")
                    realization = child.realization if physical_required else None
                    if physical_required:
                        expected = json.loads(get("physical"))
                        if realization is None or canonical(expected) != canonical(
                            {
                                "storage": realization.storage,
                                "nullable": realization.nullable,
                                "domain": realization.domain,
                            }
                        ):
                            raise ValueError("COMPILED_SEMANTIC_UNNEST_FIELD")
                elif physical_required:
                    expected = json.loads(get("physical"))
                    realization = physical.source_realization(
                        Realization(
                            name,
                            expected["storage"],
                            expected["nullable"],
                            expected["domain"],
                        )
                    )
                    if realization is None:
                        raise ValueError("COMPILED_SEMANTIC_FIELD_DOMAIN")
                else:
                    realization = None
            elif kind == "literal":
                origin = "literal"
                expected_value = replacements.get(current, get("value").value)
                typed = resolved_literal_value_type(expected_value)
                if physical_required:
                    expected = literal_representation(
                        get("tag"), expected_value, family
                    )
                    realization = Realization(
                        get("tag"),
                        expected["storage"],
                        expected["nullable"],
                        expected["domain"],
                        (expected_value, expected_value)
                        if get("tag") == "Int" and type(expected_value) is int
                        else None,
                    )
                else:
                    realization = None
            elif kind == "parameter_read":
                origin = "parameter"
                declaration = records[get("parameter")]
                need(declaration.address.kind == "parameter", "SEMANTIC_PARAMETER")
                typed = ValueType(
                    ResolvedType(declaration.get("tag"), TypeKind.BUILTIN),
                    EffectiveNullability.NULLABLE
                    if declaration.get("nullable")
                    else EffectiveNullability.NON_NULL,
                )
                if not physical_required:
                    realization = None
                elif current in count_roles:
                    need(
                        declaration.get("tag") == "Int"
                        and declaration.get("nullable") is False,
                        "SEMANTIC_WINDOW_COUNT",
                    )
                    low = _COUNT_LOWER[count_roles[current]]
                    high = _COUNT_UPPER[family]
                    if bound_parameters is not None:
                        bound_value = bound_parameters[declaration.address]
                        need(
                            type(bound_value) is int and low <= bound_value <= high,
                            "SEMANTIC_WINDOW_COUNT",
                        )
                        low = high = bound_value
                    realization = physical.Realization(
                        "Int",
                        {"kind": _COUNT_STORAGE[family]},
                        False,
                        {"kind": "int_range", "min": str(low), "max": str(high)},
                        (low, high),
                        binding=bound_parameters is None,
                        obligation=None
                        if bound_parameters is not None
                        else "structural_count_interval",
                    )
                else:
                    realization = physical.parameter_realization(
                        family,
                        declaration.get("tag"),
                        declaration.get("nullable"),
                        bound=bound_parameters is not None,
                        value=None
                        if bound_parameters is None
                        else bound_parameters[declaration.address],
                        decimal=declaration.get("decimal"),
                    )
            elif kind == "null_literal":
                site = records[get("site")]
                need(site.get("reason") == "contextual_typed_null", "SEMANTIC_NULL")
                candidates = []
                for parent, position in null_parents.get(current, ()):
                    role, token = parent.get("operator")
                    parent_operands = parent.get("operands")
                    if (
                        role == "exists"
                        and token == "exists"
                        and position == 0
                        and len(parent_operands) == 1
                    ):
                        candidates.append("Bool")
                    elif role == "conditional" and position == 1:
                        candidates.append("Bool")
                    elif role == "conditional" and position in (0, 2):
                        sibling = parent_operands[2 if position == 0 else 0]
                        if sibling in by_address:
                            candidates.append(by_address[sibling].value_type)
                    elif (
                        role == "binary"
                        and token in ("+", "-", "*", "/", "%")
                        and len(parent_operands) == 2
                    ):
                        sibling = parent_operands[1 - position]
                        if sibling in by_address:
                            candidates.append(by_address[sibling].value_type)
                    elif role in {"membership", "scalar_call"} and (
                        role == "membership" or token in {"coalesce", "nullif"}
                    ):
                        candidates.extend(
                            by_address[operand].value_type
                            for operand in parent_operands
                            if operand != current and operand in by_address
                        )
                    elif role == "relation_membership" and position == 0:
                        # A bare NULL left value takes the read column's type.
                        candidates.extend(
                            by_address[port.address].value_type
                            for use in records.values()
                            if use.address.kind == "expression_block_use"
                            and use.get("operation") == parent.address
                            for port in records.values()
                            if port.address.kind == "port"
                            and port.get("owner") == use.get("producer")
                        )
                    elif role == "scalar_call":
                        from pietto.semantic.catalog import builtin_signature

                        signature = builtin_signature(token, len(parent_operands))
                        if signature is not None and position < len(
                            signature.parameter_types
                        ):
                            candidates.append(signature.parameter_types[position])
                resolved = []
                for candidate in candidates:
                    if isinstance(candidate, str):
                        if candidate in {"Int|Decimal", "T"}:
                            continue
                        candidate = ValueType(
                            ResolvedType(candidate, TypeKind.BUILTIN),
                            EffectiveNullability.NULLABLE,
                        )
                    if candidate.kind is ValueTypeKind.KNOWN:
                        resolved.append(candidate.resolved_type)
                need(
                    bool(resolved)
                    and all(item == resolved[0] for item in resolved[1:]),
                    "SEMANTIC_NULL",
                )
                typed = ValueType(resolved[0], EffectiveNullability.NULLABLE)
                origin = "literal"
                realization = (
                    Realization(
                        typed.resolved_type.name,
                        {"kind": "typed_null"},
                        True,
                        {"kind": "typed_null"},
                    )
                    if physical_required
                    else None
                )
            elif kind == "aggregate_value":
                origin = "aggregate"
                from pietto.semantic.aggregates import (
                    filtered_aggregate_result_value_type,
                    semantic_aggregate_result_value_type,
                )
                from pietto._project.project_sql_emission_verification import (
                    _aggregate_result_realization,
                )
                from pietto._project import project_sql_emission_aggregation as grouping

                function = get("function")
                need(
                    function in grouping.SPELLING
                    and grouping.signature_arity(function, len(inputs)),
                    "SEMANTIC_AGGREGATE_SIGNATURE",
                )
                need(
                    not any(
                        _reads_a_parameter(records, function, i.address) for i in inputs
                    )
                    and not any(
                        _reads_a_let_value(records, o)
                        for o in (
                            *_field_operands(function, get("arguments")),
                            *(records[o].get("value") for o in get("order_by")),
                        )
                    ),
                    "SEMANTIC_AGGREGATE_ARGUMENT",
                )
                # A MySQL distinct-tuple count reads only in a paired form (only
                # S11's hold one).
                paired = (
                    function == "count_distinct_tuple"
                    and pairing.compiled_form(records) is not None
                )
                if function == "count_distinct_tuple" and physical_required:
                    # Each field of a distinct-tuple count is one direct read.
                    need(
                        all(
                            grouping.resolved_argument_problem(
                                function,
                                member.address.kind == "read",
                                member.realization,
                                family,
                                paired=paired,
                            )
                            is None
                            for member in inputs[1:]
                        ),
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )
                argument = inputs[0] if inputs else None
                delimiter = inputs[1] if len(inputs) > 1 else None
                need(
                    function in grouping.FILTERED_FUNCTIONS
                    or all(
                        _source_argument(records, function, member)
                        for member in (
                            inputs if function == "count_distinct_tuple" else inputs[:1]
                        )
                    ),
                    "SEMANTIC_AGGREGATE_ARGUMENT",
                )
                if physical_required and function == "string_agg":
                    need(
                        argument is not None
                        and delimiter is not None
                        and grouping.string_agg_argument_problem(argument.realization)
                        is None
                        and grouping.string_agg_argument_problem(delimiter.realization)
                        is None,
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )
                elif physical_required and function in grouping.FILTERED_FUNCTIONS:
                    need(
                        grouping.resolved_filtered_problem(
                            function,
                            tuple(
                                (item.address.kind, item.realization) for item in inputs
                            ),
                            family,
                            paired=pairing.compiled_form(records) is not None,
                            mysql_s03=current in mysql_s03,
                            mysql_sum=current in mysql_sums,
                        )
                        is None,
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )
                elif physical_required and argument is not None:
                    need(
                        argument.address.kind in {"read", "operation"}
                        and grouping.resolved_argument_problem(
                            function,
                            argument.address.kind == "read",
                            argument.realization,
                            family,
                            current in mysql_sums,
                            cell=current == spread_cell,
                            ranked=record.address in ranked,
                            mysql_s03=current in mysql_s03,
                            paired=paired,
                        )
                        is None,
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )
                typed = (
                    filtered_aggregate_result_value_type(
                        function, tuple(item.value_type for item in inputs)
                    )
                    if function in grouping.FILTERED_FUNCTIONS
                    else _ordered_value_type(
                        records,
                        record,
                        semantic_aggregate_result_value_type(
                            "count_distinct"
                            if function == "count_distinct_tuple"
                            else function,
                            None if argument is None else argument.value_type,
                        ),
                    )
                )
                if typed is None:
                    raise ValueError("COMPILED_SEMANTIC_AGGREGATE_TYPE")
                if physical_required:
                    realization = _aggregate_result_realization(
                        family,
                        function,
                        argument,
                        (typed.resolved_type.name, NULLABILITY[typed.nullability]),
                    )
                else:
                    realization = None
            elif kind == "join_value" or (
                kind == "port"
                and get("owner").kind == "join"
                and get("source").kind == "port"
            ):
                from pietto._project.project_sql_plan_joins import (
                    compiled_join_rejections,
                )
                from pietto._project.project_sql_emission_joins import (
                    resolved_port_realization,
                )

                join = records[get("owner")]
                if kind == "join_value":
                    read = records[get("input")]
                    incoming = by_address[read.address]
                    use = records[read.get("use")]
                    input_port = read.get("port")
                else:
                    uses = tuple(records[address] for address in join.get("inputs"))
                    pairs = tuple(
                        (use, port)
                        for use in (
                            uses[:1] if join.get("kind") in ("semi", "anti") else uses
                        )
                        for port in use.get("ports")
                    )
                    ordinal = get("ordinal")
                    if (
                        type(ordinal) is not int
                        or not 0 <= ordinal < len(pairs)
                        or pairs[ordinal][1] != get("source")
                    ):
                        raise ValueError("COMPILED_SEMANTIC_HIDDEN_JOIN_PORT")
                    use, input_port = pairs[ordinal]
                    incoming = by_address[input_port]
                    if incoming.nested is None:
                        raise ValueError("COMPILED_SEMANTIC_HIDDEN_JOIN_PORT")
                    expected_value = incoming.value
                rejected = (use.address, input_port) in compiled_join_rejections(
                    records, join
                )
                from pietto._project.project_current_joins import (
                    resolved_join_field_nullability,
                )
                from pietto.ast_nodes import AuthoredJoinKind
                from pietto._project.model import ProjectRowFieldNullability

                preserve = (
                    use.get("ordinal") == 0 and use.get("producer").kind == "join"
                )
                introduction = incoming.introduction if preserve else use.address
                nulling = incoming.nulling if preserve else ()
                if join.get("kind") == "full" or (
                    join.get("kind"),
                    use.get("ordinal"),
                ) in (("left", 1), ("right", 0)):
                    nulling = (*nulling, join.address)
                nullable = EffectiveNullability(
                    resolved_join_field_nullability(
                        AuthoredJoinKind(join.get("kind")),
                        ProjectRowFieldNullability(
                            incoming.value_type.nullability.value
                        ),
                        bool(nulling),
                        rejected,
                    ).value
                )
                origin, type_parameters = incoming.origin, incoming.parameters
                typed = ValueType(incoming.value_type.resolved_type, nullable)
                if incoming.nested is not None:
                    need(
                        get("logical") == ("collection", nullable.value),
                        "SEMANTIC_JOIN_NULLABILITY",
                    )
                    nested, realization = incoming.nested, None
                elif physical_required:
                    realization, problem = resolved_port_realization(
                        typed.resolved_type.name,
                        NULLABILITY[nullable],
                        incoming.realization,
                        outer=True,
                        proved=rejected,
                    )
                    if realization is None or problem is not None:
                        raise ValueError("COMPILED_SEMANTIC_JOIN_DOMAIN")
                else:
                    realization = None
            elif kind == "set_value":
                from pietto._project.project_set_operations import (
                    resolved_set_nullability,
                )
                from pietto._project.project_row_equivalence import (
                    resolved_builtin_equivalence_reason,
                )
                from pietto._project.project_sql_emission_verification import (
                    resolved_set_column_realization,
                )
                from pietto._project.model import ProjectRowFieldNullability
                from pietto.ast_nodes import SetOperationKind, SetOperationQuantifier

                operation = records[get("owner")]
                first = inputs[0]
                need(
                    all(
                        i.value_type.resolved_type == first.value_type.resolved_type
                        and i.parameters == first.parameters
                        for i in inputs
                    ),
                    "SEMANTIC_SET_TYPE",
                )
                type_parameters = first.parameters
                set_kind, quantifier = (
                    SetOperationKind(operation.get("kind")),
                    SetOperationQuantifier(operation.get("quantifier")),
                )
                nullable = resolved_set_nullability(
                    set_kind,
                    tuple(
                        ProjectRowFieldNullability(i.value_type.nullability.value)
                        for i in inputs
                    ),
                )
                typed = ValueType(
                    first.value_type.resolved_type, EffectiveNullability(nullable.value)
                )
                if physical_required:
                    realization = resolved_set_column_realization(
                        set_kind,
                        quantifier,
                        NULLABILITY[typed.nullability],
                        inputs,
                        tuple(
                            resolved_builtin_equivalence_reason(
                                i.value_type.resolved_type.name
                            )
                            for i in inputs
                        ),
                    )
                else:
                    realization = None
            elif kind == "window_value":
                from pietto._project import project_sql_emission_windows as windowing
                from pietto._project.project_sql_plan_windows import (
                    resolved_result_type,
                )
                from pietto._project.project_sql_emission_verification import (
                    _window_result_realization,
                    resolved_window_value_result,
                )

                origin = "window"
                function = get("function")
                static = windowing.resolved_arguments(
                    function, get("arguments"), records, family
                )
                reads = tuple(a for role, a in get("arguments") if role == "value")
                need(
                    not any(_reads_a_let_value(records, a) for a in reads),
                    "SEMANTIC_WINDOW_ARGUMENT",
                )
                argument = by_address[reads[0]] if reads else None
                typed = resolved_result_type(
                    function, None if argument is None else argument.value_type, static
                )
                type_parameters = None if argument is None else argument.parameters
                retained = (typed.resolved_type.name, NULLABILITY[typed.nullability])
                if physical_required:
                    if argument is None or function in windowing.AGGREGATE:
                        realized_arguments = (
                            ()
                            if argument is None
                            else (windowing.WindowArgument(0, "value", argument),)
                        )
                        need(
                            windowing.aggregate_argument_problem(
                                family, function, realized_arguments
                            )
                            is None,
                            "SEMANTIC_WINDOW_ARGUMENT",
                        )
                        realization = _window_result_realization(
                            family, function, realized_arguments, retained
                        )
                    else:
                        defaults = tuple(v for role, v in static if role == "default")
                        default = (
                            None
                            if not defaults
                            else "NULL"
                            if defaults[0] is None
                            else windowing.BINDING_DEFAULT
                            if type(defaults[0]) is windowing.ParameterStatic
                            else windowing._text_literal(defaults[0], family)
                            if type(defaults[0]) is str
                            and typed.resolved_type.name == "Text"
                            else str(defaults[0])
                        )
                        # A parameter value is its own anchor (a MySQL SIGNED
                        # anchor reads like a literal), never a column origin.
                        parameter_value = reads[0].kind == "parameter_read"
                        realization = resolved_window_value_result(
                            family,
                            argument.realization,
                            (
                                "literal"
                                if family == "mysql"
                                and argument.value_type.resolved_type.name == "Int"
                                else "unsupported"
                            )
                            if parameter_value
                            else argument.origin,
                            default,
                            retained,
                        )
                else:
                    realization = None
            elif collect:
                need(not get("operands"), "SEMANTIC_COLLECT")
                origin, operator = "collect", COLLECT_OPERATOR
                nested = _compiled_nested_type(records, current, inputs)
                typed, realization = compiled_nested_value(), None
            elif kind == "operation" and get("operator")[0] == "list":
                # A list operation (S06): its type from its token and its
                # container's nullability; its operands' types are fixed.
                operator = get("operator")
                token = operator[1]
                parts = tuple(item.value_type.resolved_type.name for item in inputs[1:])
                need(
                    family == "postgres"
                    and inputs[0].nested is not None
                    and parts
                    == {"len": (), "any": ("Bool",)}.get(
                        token, ("Int",) if len(parts) == 1 else ("Int", "Bool")
                    ),
                    "SEMANTIC_TYPE",
                )
                origin = "list"
                container = inputs[0].value_type.nullability
                typed = ValueType(
                    ResolvedType("Bool" if token == "any" else "Int", TypeKind.BUILTIN),
                    container,
                )
                maximum = (1 << 63) - 1
                low = 0 if token == "len" else -(1 << 63)
                realization = (
                    Realization(
                        "Bool",
                        {"kind": "pg_bool"},
                        NULLABILITY[container],
                        {"kind": "bool01"},
                    )
                    if token == "any"
                    else Realization(
                        "Int",
                        {"kind": "pg_int8"},
                        NULLABILITY[container],
                        {"kind": "int_range", "min": str(low), "max": str(maximum)},
                        (low, maximum),
                    )
                )
                if not physical_required:
                    realization = None
            elif kind in ("read", "port"):
                origin = (
                    "aggregate"
                    if kind == "port" and get("owner").kind == "aggregate"
                    else inputs[0].origin
                )
                expected_value = inputs[0].value
                typed, realization = inputs[0].value_type, inputs[0].realization
                nested = inputs[0].nested
                if kind == "port" and nested is not None:
                    need(
                        get("logical") == ("collection", typed.nullability.value),
                        "SEMANTIC_COLLECT",
                    )
                if kind == "read" and get("role") == "capture":
                    typed, realization = _captured(records, current, typed, realization)
                type_parameters = inputs[0].parameters
                introduction, nulling = inputs[0].introduction, inputs[0].nulling
            else:
                operator = get("operator")
                role, token = operator
                if role in {"unary", "not"}:
                    origin = (
                        "literal" if inputs[0].origin == "literal" else "unsupported"
                    )
                    typed, problem = resolved_unary_value_type(
                        token, inputs[0].value_type
                    )
                elif role == "binary":
                    typed, problem = resolved_binary_value_type(
                        token, *(i.value_type for i in inputs)
                    )
                    typed = _null_arithmetic_type(
                        token, typed, tuple(i.address.kind for i in inputs)
                    )
                elif role == "comparison":
                    typed, problem = (
                        resolved_like_value_type(*(i.value_type for i in inputs))
                        if token in ("like", "not like")
                        else resolved_comparison_value_type(
                            *(i.value_type for i in inputs)
                        )
                    )
                elif (
                    role == "null_test"
                    and token in ("is_null", "is_not_null")
                    and len(inputs) == 1
                ):
                    problem = None
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.NON_NULL,
                    )
                elif role == "between" and len(inputs) == 3:
                    checks = tuple(
                        resolved_comparison_value_type(
                            inputs[0].value_type, item.value_type
                        )
                        for item in inputs[1:]
                    )
                    problem = next((item for _, item in checks if item), None)
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.UNKNOWN,
                    )
                elif role == "conditional" and len(inputs) == 3:
                    branches = (inputs[0].value_type, inputs[2].value_type)
                    problem = (
                        None
                        if inputs[1].value_type.resolved_type.name == "Bool"
                        and branches[0].resolved_type == branches[1].resolved_type
                        else "conditional operands"
                    )
                    typed = ValueType(
                        branches[0].resolved_type,
                        max(
                            (item.nullability for item in branches),
                            key=lambda item: ("non_null", "unknown", "nullable").index(
                                item.value
                            ),
                        ),
                    )
                elif role == "membership" and inputs:
                    problem = (
                        None
                        if all(
                            item.value_type.resolved_type
                            == inputs[0].value_type.resolved_type
                            for item in inputs
                        )
                        else "membership operands"
                    )
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.NON_NULL
                        if len(inputs) == 1
                        else max(
                            (item.value_type.nullability for item in inputs),
                            key=lambda item: ("non_null", "unknown", "nullable").index(
                                item.value
                            ),
                        ),
                    )
                elif (
                    role == "exists"
                    and token == "exists"
                    and (
                        not inputs
                        or len(inputs) == 1
                        and inputs[0].value_type.resolved_type.name == "Bool"
                    )
                ):
                    problem = None
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.NON_NULL,
                    )
                elif (
                    role == "scalar"
                    and token == "scalar"
                    and len(inputs) == 1
                    and not get("operands")
                ):
                    problem = None
                    typed = ValueType(
                        inputs[0].value_type.resolved_type,
                        EffectiveNullability.NULLABLE,
                    )
                elif (
                    role == "relation_membership"
                    and token in {"in", "not_in"}
                    and len(inputs) == 1
                ):
                    problem = None
                    typed = ValueType(
                        ResolvedType("Bool", TypeKind.BUILTIN),
                        EffectiveNullability.NULLABLE,
                    )
                elif (
                    role == "cast"
                    and token in {"int_to_float", "int_to_text"}
                    and len(inputs) == 1
                ):
                    problem = (
                        None
                        if inputs[0].value_type.resolved_type.name == "Int"
                        else "cast operand"
                    )
                    typed = ValueType(
                        ResolvedType(
                            "Float" if token == "int_to_float" else "Text",
                            TypeKind.BUILTIN,
                        ),
                        inputs[0].value_type.nullability,
                    )
                elif role == "scalar_call":
                    from pietto.semantic.catalog import builtin_signature

                    arguments = tuple(item.value_type for item in inputs)
                    if token == "now":
                        problem = "scalar call signature" if arguments else None
                        typed = ValueType(
                            ResolvedType("Timestamp", TypeKind.BUILTIN),
                            EffectiveNullability.NON_NULL,
                        )
                    elif token == "same_value":
                        problem = (
                            resolved_comparison_value_type(*arguments)[1]
                            if len(arguments) == 2
                            else "same_value operands"
                        )
                        typed = ValueType(
                            ResolvedType("Bool", TypeKind.BUILTIN),
                            EffectiveNullability.NON_NULL,
                        )
                    elif token in {"coalesce", "nullif"}:
                        problem = (
                            None
                            if (
                                len(arguments) >= 2
                                if token == "coalesce"
                                else len(arguments) == 2
                            )
                            and all(
                                item.resolved_type == arguments[0].resolved_type
                                for item in arguments
                            )
                            else "common call operands"
                        )
                        nullability = (
                            EffectiveNullability.NON_NULL
                            if token == "coalesce"
                            and any(
                                item.nullability is EffectiveNullability.NON_NULL
                                for item in arguments
                            )
                            else EffectiveNullability.UNKNOWN
                            if token == "coalesce"
                            and any(
                                item.nullability is EffectiveNullability.UNKNOWN
                                for item in arguments
                            )
                            else EffectiveNullability.NULLABLE
                            if token == "coalesce"
                            else EffectiveNullability.NULLABLE
                            if arguments[0].nullability is EffectiveNullability.NON_NULL
                            else arguments[0].nullability
                        )
                        typed = ValueType(arguments[0].resolved_type, nullability)
                    else:
                        signature = builtin_signature(token, len(arguments))
                        special = token in {"sign", "year", "month", "day"}
                        c5_kept = (
                            token == "round"
                            and len(arguments) in {1, 2}
                            and arguments[0].resolved_type.name in {"Decimal", "Float"}
                            and (
                                len(arguments) == 1
                                or arguments[1].resolved_type.name == "Int"
                            )
                        ) or (
                            token == "date_trunc"
                            and len(arguments) == 2
                            and arguments[0].resolved_type.name == "Text"
                            and arguments[1].resolved_type.name in {"Date", "Timestamp"}
                        )
                        c5_result = (
                            arguments[1]
                            if token == "date_trunc" and len(arguments) == 2
                            else arguments[0]
                        )
                        # `abs` keeps an Int or Float argument's type.
                        kept = (
                            token == "abs"
                            and len(arguments) == 1
                            and arguments[0].resolved_type.name in {"Int", "Float"}
                        )
                        problem = (
                            None
                            if kept or c5_kept
                            else None
                            if token == "sign"
                            and len(arguments) == 1
                            and arguments[0].resolved_type.name in {"Int", "Decimal"}
                            else None
                            if token in {"year", "month", "day"}
                            and len(arguments) == 1
                            and arguments[0].resolved_type.name in {"Date", "Timestamp"}
                            else "scalar call signature"
                            if signature is None
                            or len(arguments) != len(signature.parameter_types)
                            or any(
                                argument.resolved_type.name != expected
                                for argument, expected in zip(
                                    arguments, signature.parameter_types, strict=True
                                )
                            )
                            else None
                        )
                        typed = ValueType(
                            ResolvedType(
                                "Int"
                                if special
                                else c5_result.resolved_type.name
                                if kept or c5_kept
                                else "<unknown>"
                                if signature is None
                                else signature.return_type,
                                TypeKind.BUILTIN
                                if special or c5_kept or signature is not None
                                else TypeKind.UNKNOWN,
                            ),
                            EffectiveNullability.UNKNOWN
                            if signature is None and not special and not c5_kept
                            else max(
                                (item.nullability for item in arguments),
                                key=lambda item: (
                                    "non_null",
                                    "unknown",
                                    "nullable",
                                ).index(item.value),
                            ),
                        )
                else:
                    problem = "operator"
                    typed = ValueType(
                        ResolvedType("<unknown>", TypeKind.UNKNOWN),
                        EffectiveNullability.UNKNOWN,
                    )
                need(problem is None, "SEMANTIC_TYPE")
                if role == "unary" and inputs and type(inputs[0].value) in (int, float):
                    expected_value = (
                        -inputs[0].value if token == "-" else +inputs[0].value
                    )
                if physical_required:
                    if role == "scalar_call":
                        from pietto._project import (
                            project_sql_emission_rows as physical,
                        )
                        from pietto.ir.model import SymbolId, SymbolNamespace

                        realization, problem = (
                            physical.resolved_scalar_call_realization(
                                family,
                                SymbolId(SymbolNamespace.CALLABLE, token),
                                typed.resolved_type.name,
                                NULLABILITY[typed.nullability],
                                tuple(item.realization for item in inputs),
                                static_values=tuple(
                                    (item.value_type.resolved_type.name, item.value)
                                    if item.origin == "literal"
                                    and type(item.value) in (int, str)
                                    else None
                                    for item in inputs
                                ),
                                rows_both_sides=all(
                                    _compiled_reads_row(records, child)
                                    for child in children
                                ),
                                float_cell=_compiled_float_cell(records, current)
                                if family == "mysql" and token == "same_value"
                                else None,
                                cell=mysql_cells.get(current),
                                mysql_checked=current in mysql_checked,
                            )
                        )
                        need(
                            realization is not None and problem is None,
                            "SEMANTIC_DOMAIN",
                        )
                        need(
                            token != "same_value"
                            or not _compiled_in_on(records, current)
                            or _compiled_nullsafe_cell(records, current) is not None,
                            "SEMANTIC_DOMAIN",
                        )
                    elif role == "conditional":
                        from pietto._project import (
                            project_sql_emission_rows as physical,
                        )

                        realization, problem = (
                            physical.resolved_conditional_realization(
                                family,
                                typed.resolved_type.name,
                                NULLABILITY[typed.nullability],
                                tuple(item.realization for item in inputs),
                            )
                        )
                        need(
                            realization is not None and problem is None,
                            "SEMANTIC_DOMAIN",
                        )
                    elif role == "membership":
                        from pietto._project import (
                            project_sql_emission_rows as physical,
                        )

                        realization, problem = physical.resolved_membership_realization(
                            family,
                            typed.resolved_type.name,
                            NULLABILITY[typed.nullability],
                            tuple(item.realization for item in inputs),
                            row_option_pair=any(
                                _compiled_reads_row(records, child)
                                for child in children[:1]
                            )
                            and any(
                                _compiled_reads_row(records, child)
                                for child in children[1:]
                            ),
                        )
                        need(
                            realization is not None and problem is None,
                            "SEMANTIC_DOMAIN",
                        )
                    elif role == "cast":
                        from pietto._project import (
                            project_sql_emission_rows as physical,
                        )

                        realization, problem = physical.resolved_cast_realization(
                            family,
                            typed.resolved_type.name,
                            NULLABILITY[typed.nullability],
                            inputs[0].realization,
                        )
                        need(
                            realization is not None and problem is None,
                            "SEMANTIC_DOMAIN",
                        )
                    elif role == "between":
                        from pietto._project import (
                            project_sql_emission_rows as physical,
                        )

                        realization, problem = physical.resolved_between_realization(
                            family,
                            typed.resolved_type.name,
                            NULLABILITY[typed.nullability],
                            tuple(item.realization for item in inputs),
                        )
                        need(
                            realization is not None and problem is None,
                            "SEMANTIC_DOMAIN",
                        )
                    elif role in {"not", "exists", "relation_membership"}:
                        from pietto._project import (
                            project_sql_emission_rows as physical,
                        )

                        realization = physical._bool(
                            family, NULLABILITY[typed.nullability]
                        )
                    elif role == "scalar":
                        read = inputs[0].require_realization()
                        realization = Realization(
                            read.tag,
                            read.storage,
                            True,
                            read.domain,
                            read.proven_int_range,
                        )
                    elif role == "unary" and type(inputs[0].value) in (int, float):
                        expected_value = (
                            -inputs[0].value if token == "-" else +inputs[0].value
                        )
                        expected = literal_representation(
                            typed.resolved_type.name, expected_value, family
                        )
                        realization = Realization(
                            typed.resolved_type.name,
                            expected["storage"],
                            expected["nullable"],
                            expected["domain"],
                            (expected_value, expected_value)
                            if typed.resolved_type.name == "Int"
                            and type(expected_value) is int
                            else None,
                        )
                    else:
                        from pietto._project import (
                            project_sql_emission_rows as physical,
                        )

                        realization = resolved_row_realization(
                            family,
                            role,
                            token,
                            typed.resolved_type.name,
                            NULLABILITY[typed.nullability],
                            tuple(i.realization for i in inputs),
                            direct_decimal_sources=all(
                                item.origin == "field" for item in inputs
                            ),
                            decimal_operand_origins=tuple(
                                "decimal"
                                if item.value_type.resolved_type.name == "Decimal"
                                and (
                                    item.origin == "field"
                                    or family == "postgres"
                                    and item.address.kind
                                    in {"read", "port", "operation"}
                                    and item.realization is not None
                                    and physical._decimal_parameters(
                                        family, item.realization
                                    )
                                    is not None
                                )
                                else "decimal_parameter"
                                if item.value_type.resolved_type.name == "Decimal"
                                and item.origin == "parameter"
                                else "int_literal"
                                if item.value_type.resolved_type.name == "Int"
                                and item.origin == "literal"
                                and type(item.value) is int
                                else "int"
                                if item.value_type.resolved_type.name == "Int"
                                and (
                                    item.origin == "field"
                                    or family == "postgres"
                                    and item.address.kind
                                    in {"read", "port", "operation"}
                                    and item.realization is not None
                                    and physical.proven_int_bounds(item.realization)
                                    is not None
                                )
                                else "int_parameter"
                                if item.value_type.resolved_type.name == "Int"
                                and item.origin == "parameter"
                                else None
                                for item in inputs
                            ),
                            float_values=(
                                tuple(item.value for item in inputs)
                                if all(
                                    _compiled_float_literal(records, child)
                                    and type(item.value) is float
                                    and math.isfinite(item.value)
                                    for child, item in zip(children, inputs)
                                )
                                else None
                            ),
                            rows_both_sides=(
                                all(
                                    _compiled_reads_row(records, child)
                                    for child in children
                                )
                                if role == "comparison"
                                else None
                            ),
                            float_cell=_compiled_float_cell(records, current)
                            if family == "mysql"
                            and role == "comparison"
                            and token in ("==", "!=")
                            and inputs[0].realization is not None
                            and inputs[0].realization.tag == "Float"
                            else None,
                            mysql_checked=current in mysql_checked,
                            mysql_remainder=current in mysql_remainders,
                            mysql_division=current in mysql_divisions,
                            mysql_float=current in mysql_floats,
                            # This reader's own S17 pairing check.
                            paired=typed.resolved_type.name == "Decimal"
                            and pairing.compiled_form(records) is not None,
                        )
                else:
                    realization = None
            if kind == "operation":
                need(
                    get("logical")
                    == (
                        ("collection", typed.nullability.value)
                        if collect
                        else (typed.resolved_type.name, typed.nullability.value)
                    ),
                    "SEMANTIC_LOGICAL",
                )
            need(
                actual.nested == nested
                and (nested is None or type(actual.nested) is type(nested)),
                "SEMANTIC_COLLECT",
            )
            need(
                actual.value_type == typed
                and actual.origin == origin
                and actual.parameters == type_parameters
                and actual.introduction == introduction
                and actual.nulling == nulling
                and same_value(actual.value, expected_value)
                and actual.operator == operator
                and actual.operands == children,
                "SEMANTIC_DERIVATION",
            )
            if physical_required and nested is None:
                observed = actual.require_realization()
                if type(realization) is not Realization:
                    raise ValueError("COMPILED_SEMANTIC_REALIZATION")
                need(
                    type(observed.storage) is dict
                    and type(observed.domain) is dict
                    and type(observed.nullable) is type(realization.nullable)
                    and type(observed.proven_int_range)
                    is type(realization.proven_int_range),
                    "SEMANTIC_REALIZATION",
                )
                # The proven Int range feeds every later arithmetic proof.
                need(
                    observed.tag == realization.tag
                    and observed.binding is realization.binding
                    and observed.obligation == realization.obligation
                    and observed.proven_int_range == realization.proven_int_range
                    and all(type(v) is int for v in observed.proven_int_range or ())
                    and json.dumps(
                        (observed.storage, observed.nullable, observed.domain),
                        sort_keys=True,
                        allow_nan=False,
                    )
                    == json.dumps(
                        (realization.storage, realization.nullable, realization.domain),
                        sort_keys=True,
                        allow_nan=False,
                    ),
                    "SEMANTIC_REALIZATION",
                )
            else:
                need(actual.realization is None, "SEMANTIC_LOGICAL_ONLY")
            checked.add(current)
    need(checked == set(by_address), "SEMANTIC_NULL")
    for record in records.values():
        if (
            record.address.kind != "expression_block_use"
            or records[record.get("operation")].get("operator")[0]
            != "relation_membership"
        ):
            continue
        # Membership pairs the left value with the producer's one column.
        columns = tuple(
            by_address[r.get("source")]
            for r in records.values()
            if r.address.kind == "port" and r.get("owner") == record.get("producer")
        )
        operation = records[record.get("operation")]
        left = by_address[operation.get("operands")[0]]
        need(
            len(columns) == 1
            and left.value_type.resolved_type == columns[0].value_type.resolved_type,
            "SEMANTIC_TYPE",
        )
        if operation.address in executable:
            pair = (left.realization, columns[0].realization)
            need(all(type(r) is Realization for r in pair), "SEMANTIC_DOMAIN")
            realization, problem = physical.resolved_membership_realization(
                family, "Bool", True, pair, row_option_pair=False
            )
            need(
                realization is not None
                and problem is None
                and not (
                    family == "mysql"
                    and _compiled_float_membership(records, record, left.value_type)
                ),
                "SEMANTIC_DOMAIN",
            )
    expected_retention = tuple(
        (r.address, project_joined_row_filter._SQL_ROW_RETENTION_EFFECTS)
        for r in records.values()
        if r.address.kind == "row" and r.get("predicate") is not None
    )
    need(value.retention == expected_retention, "SEMANTIC_RETENTION")
    return value
