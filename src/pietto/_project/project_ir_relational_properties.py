"""Private output-occurrence key, FD, and intrinsic-grain transfer."""

from __future__ import annotations

from collections import deque
from collections.abc import Mapping
from dataclasses import dataclass, field, replace
from enum import StrEnum
from heapq import heappop, heappush
from itertools import product
from math import prod
from types import MappingProxyType
from typing import Any, cast

from pietto._project.aggregate_grouped_clause_facts import (
    ProjectRelationClauseDependencyKind,
    _effective_field_let_expression,
    group_key_links,
    where_fixed_fields,
)
from pietto._project.let_scope_facts import ProjectRelationLetScopeFacts
from pietto._project.model import (
    ProjectResolvedTypeKind,
    ProjectRowField,
    ProjectRowFieldNullability,
    ProjectRowResultRole,
)
from pietto._project.project_grain import (
    ProjectGrainBasisState,
    ProjectGrainDependencyFact,
    ProjectGrainDomainFactor,
    ProjectGrainFactorIdentity,
    ProjectGrainOriginAuthority,
    ProjectGrainOriginSet,
    ProjectSetGrainFactorIdentity,
    ProjectSetGrainOrigin,
    ProjectDistinctGrainOrigin,
    CompiledGrainChange,
)
from pietto._project.project_ir import (
    ProjectIROperatorFlowUseOccurrence,
    ProjectIRPlanNodeOccurrence,
)
from pietto._project.project_ir_evaluation_context import (
    ProjectIREvaluationContextStage,
)
from pietto._project.project_ir_operators import (
    ProjectIRLogicalOperatorKind,
    ProjectIRLogicalOperatorOccurrence,
)
from pietto._project.project_ir_properties import (
    ProjectIRJoinRowOutput,
    ProjectIRJoinedRowField,
    ProjectIRRelationRowOutput,
)
from pietto._project.project_ir_verification import (
    ProjectIRVerificationResult,
    derive_project_ir_topological_order,
)
from pietto._project.project_row_keys import ProjectRowUniquenessStrength
from pietto.ast_nodes import (
    DottedNameExpr,
    LetRelationDef,
    LiteralExpr,
    NameExpr,
    SetOperationKind,
)

__all__: tuple[str, ...] = ()


class ProjectIRRelationalRowOutputExtension:
    """Nominal input to the existing algebra for additive private row outputs."""

    __slots__ = ()

    occurrence: Any
    row_shape: Any


type ProjectIRRelationalRowOutput = (
    ProjectIRRelationRowOutput
    | ProjectIRJoinRowOutput
    | ProjectIRRelationalRowOutputExtension
)
_RELATIONAL_ROW_OUTPUT_TYPES = (ProjectIRRelationRowOutput, ProjectIRJoinRowOutput)


def _is_relational_row_output(output: object) -> bool:
    return type(output) in _RELATIONAL_ROW_OUTPUT_TYPES or isinstance(
        output, ProjectIRRelationalRowOutputExtension
    )


class ProjectIRGrainComparisonStatus(StrEnum):
    EQUAL = "equal"
    LEFT_FINER = "left_finer"
    RIGHT_FINER = "right_finer"
    INCOMPARABLE = "incomparable"
    UNKNOWN = "unknown"
    CONFLICT = "conflict"


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputFieldOccurrence:
    output: ProjectIRRelationalRowOutput
    field_position: int
    evidence: ProjectRowField = field(repr=False)
    effective_nullability: ProjectRowFieldNullability = field(init=False)

    def __post_init__(self) -> None:
        if not _is_relational_row_output(self.output):
            raise TypeError("Output field requires an exact relation-row output.")
        row_fields = self.output.row_shape.fields
        if (
            type(self.field_position) is not int
            or self.field_position < 0
            or self.field_position >= len(row_fields)
            or row_fields[self.field_position].evidence is not self.evidence
        ):
            raise ValueError("Output field must retain exact row-shape order.")
        shape_field = row_fields[self.field_position]
        if type(shape_field) is ProjectIRJoinedRowField:
            effective_nullability = shape_field.effective_nullability
        elif isinstance(self.output, ProjectIRRelationalRowOutputExtension):
            effective_nullability = cast(Any, shape_field).effective_nullability
        else:
            effective_nullability = self.evidence.nullability
        object.__setattr__(
            self,
            "effective_nullability",
            effective_nullability,
        )


@dataclass(frozen=True, slots=True, kw_only=True, eq=False)
class ProjectIROutputValueClass:
    output: ProjectIRRelationalRowOutput
    members: tuple[ProjectIROutputFieldOccurrence, ...]

    def __post_init__(self) -> None:
        if not _is_relational_row_output(self.output) or not self.members:
            raise ValueError("Value class requires one exact output and members.")
        if any(member.output is not self.output for member in self.members):
            raise ValueError("Value-class members must share one output occurrence.")


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputCandidateKey:
    output: ProjectIRRelationalRowOutput
    determinants: tuple[ProjectIROutputValueClass, ...]
    strength: ProjectRowUniquenessStrength
    supports: tuple[object, ...] = field(repr=False, compare=False, hash=False)
    # True where it stands for no key that `main` gave (`grouped_key_classes`,
    # `_frontier`): past `JOIN_ALTERNATIVE_PAIRS` a JOIN does not pair it, and
    # past `GROUPED_KEY_CHOICES` a grouping does not image it.
    alternative: bool = field(default=False, repr=False, compare=False, hash=False)

    def __post_init__(self) -> None:
        # No determinant at all is the key of at most one row.
        if (
            not _is_relational_row_output(self.output)
            or any(item.output is not self.output for item in self.determinants)
            or not self.supports
        ):
            raise ValueError("Output key requires exact determinants and support.")


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputValueFD:
    output: ProjectIRRelationalRowOutput
    determinants: tuple[ProjectIROutputValueClass, ...]
    dependents: tuple[ProjectIROutputValueClass, ...]
    strength: ProjectRowUniquenessStrength
    supports: tuple[object, ...] = field(repr=False, compare=False, hash=False)

    def __post_init__(self) -> None:
        if (
            not _is_relational_row_output(self.output)
            or not self.dependents
            or any(
                item.output is not self.output
                for item in (*self.determinants, *self.dependents)
            )
            or set(self.determinants) & set(self.dependents)
            or not self.supports
        ):
            raise ValueError("Output FD requires exact non-trivial local classes.")


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRCompiledOutputFDRule:
    fact: ProjectIROutputValueFD = field(repr=False, compare=False, hash=False)
    lhs_mask: int
    rhs_mask: int


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputFDIndex:
    output: ProjectIRRelationalRowOutput
    universe: tuple[ProjectIROutputValueClass, ...]
    facts: tuple[ProjectIROutputValueFD, ...]
    positions: Mapping[ProjectIROutputValueClass, int] = field(
        repr=False, compare=False, hash=False
    )
    strict_rules: tuple[ProjectIRCompiledOutputFDRule, ...]
    lax_rules: tuple[ProjectIRCompiledOutputFDRule, ...]
    incidents: tuple[tuple[int, ...], ...]

    def __post_init__(self) -> None:
        if any(item.output is not self.output for item in self.universe):
            raise ValueError("FD index universe must be output-local.")
        expected = {item: position for position, item in enumerate(self.universe)}
        if dict(self.positions) != expected:
            raise ValueError("FD index positions must retain universe order.")
        object.__setattr__(self, "positions", MappingProxyType(expected))


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputValueClassSet:
    index: ProjectIROutputFDIndex
    classes: tuple[ProjectIROutputValueClass, ...]
    mask: int = field(init=False)

    def __post_init__(self) -> None:
        if any(item not in self.index.positions for item in self.classes):
            raise ValueError("Value-class set requires the exact FD universe.")
        mask = sum(1 << self.index.positions[item] for item in self.classes)
        expected = tuple(
            item
            for position, item in enumerate(self.index.universe)
            if mask & (1 << position)
        )
        if expected != self.classes:
            raise ValueError("Value-class set must retain exact universe order.")
        object.__setattr__(self, "mask", mask)


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputFDProofStep:
    fact: ProjectIROutputValueFD = field(repr=False, compare=False, hash=False)
    derived: tuple[ProjectIROutputValueClass, ...]


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputStrictClosure:
    seed: ProjectIROutputValueClassSet
    classes: ProjectIROutputValueClassSet
    witness: tuple[ProjectIROutputFDProofStep, ...]


class ProjectIROutputDeterminationStatus(StrEnum):
    PROVEN = "proven"
    NOT_PROVEN = "not_proven"


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputDeterminationResult:
    seed: ProjectIROutputValueClassSet
    requested: ProjectIROutputValueClassSet
    closure: ProjectIROutputStrictClosure
    status: ProjectIROutputDeterminationStatus


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRProvidedIntrinsicGrain:
    output: ProjectIRRelationalRowOutput
    state: ProjectGrainBasisState
    factors: tuple[ProjectGrainDomainFactor, ...]
    active: tuple[ProjectGrainFactorIdentity, ...]
    dependencies: tuple[ProjectGrainDependencyFact, ...]
    origin_set: ProjectGrainOriginAuthority = field(
        repr=False,
        compare=False,
        hash=False,
    )
    witness: object = field(repr=False, compare=False, hash=False)

    def __post_init__(self) -> None:
        if (
            not _is_relational_row_output(self.output)
            or not isinstance(self.origin_set, ProjectGrainOriginAuthority)
            or self.state
            not in {
                ProjectGrainBasisState.FACTORIZED,
                ProjectGrainBasisState.GLOBAL,
                ProjectGrainBasisState.UNKNOWN,
            }
        ):
            raise ValueError("Provided grain requires one exact output state.")
        identities = {factor.identity for factor in self.factors}
        if any(item not in identities for item in self.active):
            raise ValueError("Active grain factors require the exact local universe.")
        if self.state is ProjectGrainBasisState.GLOBAL and self.active:
            raise ValueError("GLOBAL provided grain has no active factors.")


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIROutputRelationalProperties:
    output: ProjectIRRelationalRowOutput
    fields: tuple[ProjectIROutputFieldOccurrence, ...]
    value_classes: tuple[ProjectIROutputValueClass, ...]
    keys: tuple[ProjectIROutputCandidateKey, ...]
    fds: tuple[ProjectIROutputValueFD, ...]
    fd_index: ProjectIROutputFDIndex
    grain: ProjectIRProvidedIntrinsicGrain

    def __post_init__(self) -> None:
        if (
            self.grain.output is not self.output
            or self.fd_index.output is not self.output
            or any(
                item.output is not self.output
                for item in (*self.fields, *self.value_classes, *self.keys, *self.fds)
            )
        ):
            raise ValueError("Relational properties require one output occurrence.")


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRRelationalPropertyStage:
    origins: ProjectGrainOriginSet = field(repr=False, compare=False, hash=False)
    verification: ProjectIRVerificationResult = field(
        repr=False, compare=False, hash=False
    )
    outputs: tuple[ProjectIROutputRelationalProperties, ...]

    def __post_init__(self) -> None:
        order = derive_project_ir_topological_order(self.verification)
        if self.origins.evaluation is not self.stage:
            raise ValueError("Relational stage requires exact shared snapshot roots.")
        expected = tuple(
            output
            for node in order
            for output in self.stage.project_plan.structural_stage.outputs
            if output.producer is node
            for typed in self.stage.project_plan.concrete_fragments
            for output_property in typed.property_stage.outputs
            if output_property.occurrence is output
            and type(output_property) is ProjectIRRelationRowOutput
            for output in (output_property,)
        )
        if len(self.outputs) != len(expected) or any(
            item.output is not output
            for item, output in zip(self.outputs, expected, strict=True)
        ):
            raise ValueError(
                "Relational stage must cover topological row outputs once."
            )

    @property
    def stage(self) -> ProjectIREvaluationContextStage:
        return self.verification.stage


def _row_output(
    verification: ProjectIRVerificationResult,
    node: ProjectIRPlanNodeOccurrence,
) -> ProjectIRRelationRowOutput:
    matches = tuple(
        output
        for fragment in verification.stage.project_plan.concrete_fragments
        for output in fragment.property_stage.outputs
        if type(output) is ProjectIRRelationRowOutput
        and output.occurrence.producer is node
    )
    if len(matches) != 1:
        raise ValueError("Concrete operator requires one exact row output.")
    return matches[0]


def _operator(
    verification: ProjectIRVerificationResult, node: ProjectIRPlanNodeOccurrence
):
    matches = tuple(
        operator
        for fragment in verification.stage.project_plan.concrete_fragments
        for operator in fragment.logical_stage.operators
        if operator.node is node
    )
    if len(matches) != 1:
        raise ValueError("Concrete output requires one exact logical operator.")
    return matches[0]


def _incoming(
    verification: ProjectIRVerificationResult,
    node: ProjectIRPlanNodeOccurrence,
    built: dict[object, ProjectIROutputRelationalProperties],
) -> ProjectIROutputRelationalProperties | None:
    flows = tuple(
        use
        for use in verification.stage.project_plan.structural_stage.uses
        if type(use) is ProjectIROperatorFlowUseOccurrence and use.slot.consumer is node
    )
    if flows:
        if len(flows) != 1:
            raise ValueError("Unary operator requires one exact incoming flow.")
        return built.get(flows[0].output.ref)
    edges = tuple(
        edge
        for edge in verification.stage.project_plan.cross_relation_edges
        if edge.input_slot.consumer is node
    )
    if edges:
        if len(edges) != 1:
            raise ValueError("Derived input requires one exact cross edge.")
        return built.get(edges[0].use.output.ref)
    return None


def _field_occurrences(output: ProjectIRRelationalRowOutput):
    return tuple(
        ProjectIROutputFieldOccurrence(
            output=output,
            field_position=position,
            evidence=item.evidence,
        )
        for position, item in enumerate(output.row_shape.fields)
    )


def _singleton_classes(output, fields):
    # A nested relation has no equality, so it is in no value class and no key
    # or FD names it (D-S04-3, AC-10).
    return tuple(
        ProjectIROutputValueClass(output=output, members=(item,))
        for item in fields
        if item.evidence.resolved_type.kind
        is not ProjectResolvedTypeKind.NESTED_RELATION
    )


def _preserving_classes(
    incoming: ProjectIROutputRelationalProperties,
    output: ProjectIRRelationalRowOutput,
    fields: tuple[ProjectIROutputFieldOccurrence, ...],
):
    classes: list[ProjectIROutputValueClass] = []
    images: dict[ProjectIROutputValueClass, ProjectIROutputValueClass | None] = {}
    used: set[int] = set()
    for old in incoming.value_classes:
        members = tuple(
            fields[member.field_position]
            for member in old.members
            if member.field_position < len(fields)
        )
        if members:
            image = ProjectIROutputValueClass(output=output, members=members)
            classes.append(image)
            images[old] = image
            used.update(item.field_position for item in members)
        else:
            images[old] = None
    classes.extend(
        _singleton_classes(
            output, tuple(item for item in fields if item.field_position not in used)
        )
    )
    classes.sort(key=lambda item: min(member.field_position for member in item.members))
    return tuple(classes), images


def historical_select_source(fact, semantic_facts):
    """The incoming field evidence a historical select item reads unchanged,
    or None: its own field when the input already carries it (a grouped
    output), the field a name or dotted name reads, or the field a `let`
    name renames, as the current-input image reads it."""

    expression = fact.item.expression
    if type(expression) not in {NameExpr, DottedNameExpr} or len(fact.references) != 1:
        return (fact.field,)
    reference = fact.references[0]
    if reference.input_field is not None:
        return (fact.field, reference.input_field)
    scope = semantic_facts.let_scope_facts
    if type(expression) is not NameExpr or scope is None or scope.input_schema is None:
        return (fact.field,)
    effective = _effective_field_let_expression(
        expression, let_expressions=scope.binding_expressions, seen=frozenset()
    )
    if effective is None or effective is expression:
        return (fact.field,)
    name = effective.name if isinstance(effective, NameExpr) else effective.parts[-1]
    target = scope.input_schema.fields.get(name)
    return (fact.field,) if target is None else (fact.field, target)


def _projection_images(
    incoming: ProjectIROutputRelationalProperties,
    operator: ProjectIRLogicalOperatorOccurrence,
    output: ProjectIRRelationalRowOutput,
    fields: tuple[ProjectIROutputFieldOccurrence, ...],
):
    source_classes: list[ProjectIROutputValueClass | None] = [None] * len(fields)
    for fact in operator.evidence.select_facts:
        if fact.selected_output_ordinal >= len(fields):
            continue
        sources = historical_select_source(fact, operator.evidence)
        matches = tuple(
            old
            for old in incoming.value_classes
            if any(
                any(source is member.evidence for source in sources)
                for member in old.members
            )
        )
        if len(matches) == 1:
            source_classes[fact.selected_output_ordinal] = matches[0]
    return _projection_classes_from_sources(
        incoming,
        output,
        fields,
        tuple(source_classes),
    )


def _projection_classes_from_sources(
    incoming: ProjectIROutputRelationalProperties,
    output: ProjectIRRelationalRowOutput,
    fields: tuple[ProjectIROutputFieldOccurrence, ...],
    source_classes: tuple[ProjectIROutputValueClass | None, ...],
):
    """Image exact direct sources; unassigned outputs remain singleton classes."""

    if len(source_classes) != len(fields) or any(
        source is not None
        and not any(source is retained for retained in incoming.value_classes)
        for source in source_classes
    ):
        raise ValueError("Projection sources require exact incoming value classes.")
    members_by_old = {item: [] for item in incoming.value_classes}
    assigned: set[int] = set()
    for member, source in zip(fields, source_classes, strict=True):
        if source is None:
            continue
        members_by_old[source].append(member)
        assigned.add(member.field_position)
    classes: list[ProjectIROutputValueClass] = []
    images: dict[ProjectIROutputValueClass, ProjectIROutputValueClass | None] = {}
    for old in incoming.value_classes:
        members = tuple(members_by_old[old])
        if members:
            image = ProjectIROutputValueClass(output=output, members=members)
            classes.append(image)
            images[old] = image
        else:
            images[old] = None
    classes.extend(
        _singleton_classes(
            output,
            tuple(item for item in fields if item.field_position not in assigned),
        )
    )
    classes.sort(key=lambda item: min(member.field_position for member in item.members))
    return tuple(classes), images


def grouped_key_classes(
    output: ProjectIRRelationalRowOutput,
    fields: tuple[ProjectIROutputFieldOccurrence, ...],
    members: tuple[tuple[ProjectIROutputFieldOccurrence, ...], ...] | None,
    key_inputs: tuple[ProjectIROutputValueClass | None, ...],
    incoming: ProjectIROutputRelationalProperties,
    supports: tuple[object, ...],
    links: tuple[tuple[int, ...], tuple[bool, ...]] | None = None,
    compared: tuple[ProjectIROutputValueClass | None, ...] | None = None,
) -> tuple[
    tuple[ProjectIROutputValueClass, ...], tuple[ProjectIROutputCandidateKey, ...]
]:
    """The value classes and candidate keys of one grouped output.

    `members[i]` holds the outputs that select the i-th GROUP BY key, read
    from the GROUP BY items, never from the select list's order; None when
    an output selects no exact key. `key_inputs[i]` is the input value class
    that key is a one-to-one image of, or None (no such input key law), and
    `compared[i]` the one it compares itself, not through a closed form.
    `links` (`group_key_links`) gives, for each key, the first key that
    WHERE or HAVING makes it equal to and whether they fix its value.
    The outputs of equal keys are one value class. Keys that are equal or
    images of one input class determine each other, and a fixed key needs
    no output: the groups are keyed by one selected class of each other
    such set, every choice a key up to 16, and by none when all are fixed,
    then first by all its GROUP BY keys too, as `()` hides no key. An input
    key whose every class a selected GROUP BY key images is a key too, of
    its own strength: each of its values (non-NULL ones for a LAX key) lies
    in one input row, so in one group. Both rest on the same grouping
    authority, as the groups' dependency on their source rows (by a strict
    input key) does. Each key is an alternative but those that stand for the
    keys `main` gave: every GROUP BY class where each key has an output, and
    an input key's image by the first key that compares each of its classes,
    which its choices list first, past 16 too. Past `GROUPED_KEY_CHOICES`
    choices only the first of the groups' and of each input key that is no
    alternative are keys, so that a grouping never multiplies its keys.
    """

    if members is None or len({id(item) for group in members for item in group}) != sum(
        len(group) for group in members
    ):
        return _singleton_classes(output, fields), ()
    count = len(members)
    equal, constant = (
        (tuple(range(count)), (False,) * count) if links is None else links
    )
    merged: dict[int, list[ProjectIROutputFieldOccurrence]] = {}
    for index, group in enumerate(members):
        merged.setdefault(equal[index], []).extend(group)
    component = {
        index: ProjectIROutputValueClass(
            output=output,
            members=tuple(sorted(group, key=lambda item: item.field_position)),
        )
        if group
        and group[0].evidence.resolved_type.kind
        is not ProjectResolvedTypeKind.NESTED_RELATION
        else None
        for index, group in merged.items()
    }
    key_classes = tuple(component[equal[index]] for index in range(count))
    grouped = {id(item) for group in members for item in group}
    classes = tuple(
        sorted(
            (
                *(item for item in component.values() if item is not None),
                *_singleton_classes(
                    output, tuple(item for item in fields if id(item) not in grouped)
                ),
            ),
            key=lambda item: item.members[0].field_position,
        )
    )

    def ordered(chosen):
        return tuple(item for item in classes if any(item is c for c in chosen))

    # Keys that are equal or images of one input class determine each other.
    parent = list(range(count))

    def find(index: int) -> int:
        while parent[index] != index:
            index = parent[index]
        return index

    for index in range(count):
        for other in range(index):
            if equal[index] == equal[other] or (
                key_inputs[index] is not None and key_inputs[index] is key_inputs[other]
            ):
                parent[find(index)] = find(other)
    units: dict[int, list[int]] = {}
    for index in range(count):
        units.setdefault(find(index), []).append(index)
    options = tuple(
        tuple(
            dict.fromkeys(
                key_classes[index]
                for index in indices
                if key_classes[index] is not None
            )
        )
        for indices in units.values()
        if not any(constant[index] for index in indices)
    )
    selected = tuple(key_classes[i] if members[i] else None for i in range(count))
    compared = compared or (None,) * count
    required = (
        [(frozenset(selected), ProjectRowUniquenessStrength.STRICT)]
        if count and all(selected)
        else []
    )
    groups = tuple(_key_choices(options)) if count and all(options) else ()
    if groups == ((),) and all(key_classes):
        # `()` hides no key: `main`'s, by every GROUP BY key, stays first beside it.
        groups = (key_classes, ())
    imaged = []
    for key in incoming.keys:
        # The image `main` gave, by the first selected key comparing each class.
        image = tuple(
            next(
                (
                    item
                    for item, source in zip(selected, compared, strict=True)
                    if item is not None and source is determinant
                ),
                None,
            )
            for determinant in key.determinants
        )
        if all(image) and not key.alternative:
            required.append((frozenset(image), key.strength))
        images = tuple(
            tuple(
                dict.fromkeys(
                    item
                    for item, source in zip(key_classes, key_inputs, strict=True)
                    if item is not None and source is determinant
                )
            )
            for determinant in key.determinants
        )
        choices = tuple(
            dict.fromkeys(
                (
                    *((image,) if all(image) else ()),
                    *(_key_choices(images) if all(images) else ()),
                )
            )
        )
        if choices:
            imaged.append((key, choices))
    # Past the budget only the first choices of the keys that stand for `main`'s.
    if len(groups) + sum(len(choices) for _, choices in imaged) > GROUPED_KEY_CHOICES:
        groups = groups[:1]
        imaged = [(key, choices[:1]) for key, choices in imaged if not key.alternative]
    keys = [
        ProjectIROutputCandidateKey(
            output=output,
            determinants=ordered(choice),
            strength=ProjectRowUniquenessStrength.STRICT,
            supports=supports,
            alternative=True,
        )
        for choice in groups
    ]
    for key, choices in imaged:
        for choice in choices:
            chosen = ordered(choice)
            # Only a key that the groups' own key does not already give.
            if any(
                set(chosen) == set(item.determinants)
                and item.strength in {ProjectRowUniquenessStrength.STRICT, key.strength}
                for item in keys
            ):
                continue
            keys.append(
                ProjectIROutputCandidateKey(
                    output=output,
                    determinants=chosen,
                    strength=key.strength,
                    supports=supports,
                    alternative=True,
                )
            )
    return classes, _frontier(tuple(keys), tuple(required))


# A JOIN pairs keys that are alternatives only while its pairs of keys number
# at most this, so that they never multiply over a chain of JOINs.
JOIN_ALTERNATIVE_PAIRS = 64
# A grouping keys its groups by every choice only while the choices of all its
# keys number at most this, so that they never multiply over nested groupings.
GROUPED_KEY_CHOICES = 64


def _key_choices(options):
    """Every choice of one item of each option tuple, or, where there would be
    more than 16, only the choice of each tuple's first item: a key per choice
    would grow exponentially with the GROUP BY keys."""

    if prod(map(len, options)) > 16:
        return (tuple(item[0] for item in options),)
    return product(*options)


def _hides(other: ProjectIROutputCandidateKey, fields: frozenset, strength) -> bool:
    # `_frontier`'s test, which its own loop spells inline for speed.
    return (
        (bool(other.determinants) or not fields)
        and frozenset(other.determinants) <= fields
        and (
            other.strength is ProjectRowUniquenessStrength.STRICT
            or other.strength is strength
        )
    )


def _frontier(
    keys: tuple[ProjectIROutputCandidateKey, ...],
    required: tuple[tuple[frozenset, ProjectRowUniquenessStrength], ...] | None = None,
):
    """The keys that no other key hides. For each key that `main` gave,
    `required` or else each of `keys` that is no alternative, from the
    smallest, one retained key that hides it is no alternative either."""

    merged: list[ProjectIROutputCandidateKey] = []
    for key in keys:
        existing = next(
            (
                item
                for item in merged
                if item.output is key.output
                and set(item.determinants) == set(key.determinants)
                and item.strength is key.strength
            ),
            None,
        )
        if existing is None:
            merged.append(key)
        else:
            supports = (*existing.supports, *key.supports)
            merged[merged.index(existing)] = ProjectIROutputCandidateKey(
                output=key.output,
                determinants=existing.determinants,
                strength=key.strength,
                supports=supports,
                alternative=existing.alternative and key.alternative,
            )
    retained: list[ProjectIROutputCandidateKey] = []
    for position, key in enumerate(merged):
        fields = frozenset(key.determinants)
        # The key of at most one row hides no other key: a NULL-extending JOIN
        # drops it and keeps the others.
        if any(
            other.output is key.output
            and (bool(other.determinants) or not fields)
            and frozenset(other.determinants) <= fields
            and (
                other.strength is ProjectRowUniquenessStrength.STRICT
                or other.strength is key.strength
            )
            for other_position, other in enumerate(merged)
            if other_position != position
        ):
            continue
        retained.append(key)
    if required is None:
        kept = {id(key) for key in retained}
        required = tuple(
            (frozenset(key.determinants), key.strength)
            for key in merged
            if not key.alternative and id(key) not in kept
        )
    for fields, strength in sorted(required, key=lambda item: len(item[0])):
        hiding = [p for p, key in enumerate(retained) if _hides(key, fields, strength)]
        if hiding and all(retained[p].alternative for p in hiding):
            retained[hiding[0]] = replace(retained[hiding[0]], alternative=False)
    return tuple(retained)


def _key_fds(output, classes, keys, inherited=()):
    facts = list(inherited)
    for key in keys:
        dependents = tuple(item for item in classes if item not in key.determinants)
        if dependents:
            facts.append(
                ProjectIROutputValueFD(
                    output=output,
                    determinants=key.determinants,
                    dependents=dependents,
                    strength=key.strength,
                    supports=(key,),
                )
            )
    # Index by the exact merge identity; a merge keeps its first position. Value
    # classes hash and compare by identity, and strength is a singleton
    # ProjectRowUniquenessStrength member, so key equality is the `is` test.
    merged: dict[tuple[object, ...], ProjectIROutputValueFD] = {}
    for fact in facts:
        identity = (fact.determinants, fact.dependents, fact.strength)
        existing = merged.get(identity)
        merged[identity] = (
            fact
            if existing is None
            else ProjectIROutputValueFD(
                output=output,
                determinants=fact.determinants,
                dependents=fact.dependents,
                strength=fact.strength,
                supports=(*existing.supports, *fact.supports),
            )
        )
    return tuple(merged.values())


def _image_keys_and_fds(
    incoming: ProjectIROutputRelationalProperties,
    output: ProjectIRRelationalRowOutput,
    classes: tuple[ProjectIROutputValueClass, ...],
    images: Mapping[
        ProjectIROutputValueClass,
        ProjectIROutputValueClass | None,
    ],
    *,
    support: object | None = None,
    coalesced: bool = False,
) -> tuple[
    tuple[ProjectIROutputCandidateKey, ...],
    tuple[ProjectIROutputValueFD, ...],
]:
    """Transfer keys and FDs once through an exact output-local class image."""

    if set(images) != set(incoming.value_classes) or any(
        image is not None and not any(image is item for item in classes)
        for image in images.values()
    ):
        raise ValueError("Relational property image requires exact class authority.")

    def retained_support(item: object) -> tuple[object, ...]:
        return (item,) if support is None else (item, support)

    def mapped(values):
        values = tuple(
            image for value in values if (image := images[value]) is not None
        )
        if coalesced:
            return tuple(
                value for value in classes if any(value is image for image in values)
            )
        return values

    transferred = tuple(
        ProjectIROutputCandidateKey(
            output=output,
            determinants=mapped(key.determinants),
            strength=(
                ProjectRowUniquenessStrength.STRICT
                if all(
                    all(
                        member.effective_nullability
                        is ProjectRowFieldNullability.NON_NULL
                        for member in cast(
                            ProjectIROutputValueClass,
                            images[item],
                        ).members
                    )
                    for item in key.determinants
                )
                else key.strength
            ),
            supports=retained_support(key),
            alternative=key.alternative,
        )
        for key in incoming.keys
        if all(images[item] is not None for item in key.determinants)
    )
    keys = _frontier(transferred)
    mapped_fds = tuple(
        ProjectIROutputValueFD(
            output=output,
            determinants=mapped(fact.determinants),
            dependents=tuple(
                item
                for item in mapped(fact.dependents)
                if not coalesced or item not in mapped(fact.determinants)
            ),
            strength=fact.strength,
            supports=retained_support(fact),
        )
        for fact in incoming.fds
        if all(images[item] is not None for item in fact.determinants)
        and any(
            item not in mapped(fact.determinants) for item in mapped(fact.dependents)
        )
    )
    return keys, _key_fds(output, classes, keys, mapped_fds)


def _compile_output_fd_index(output, universe, facts):
    positions = {item: position for position, item in enumerate(universe)}

    def rule(fact):
        return ProjectIRCompiledOutputFDRule(
            fact=fact,
            lhs_mask=sum(1 << positions[item] for item in fact.determinants),
            rhs_mask=sum(1 << positions[item] for item in fact.dependents),
        )

    strict_rules = tuple(
        rule(fact)
        for fact in facts
        if fact.strength is ProjectRowUniquenessStrength.STRICT
    )
    lax_rules = tuple(
        rule(fact)
        for fact in facts
        if fact.strength is ProjectRowUniquenessStrength.LAX
    )
    # List each STRICT rule under the universe position of every set bit of its
    # `lhs_mask`, lowest bit first, instead of testing every rule at every
    # position. `mask &= mask - 1` clears the lowest set bit, and the mask is a
    # non-negative sum of powers of two, so the loop ends. `lhs_mask` adds
    # `1 << position` once per determinant, so only a repeated determinant can
    # carry a bit to len(universe) or past it; such a bit is skipped, as the
    # per-position scan never tested it.
    incidents: list[list[int]] = [[] for _ in universe]
    for rule_position, compiled in enumerate(strict_rules):
        mask = compiled.lhs_mask
        while mask:
            position = (mask & -mask).bit_length() - 1
            if position < len(universe):
                incidents[position].append(rule_position)
            mask &= mask - 1
    return ProjectIROutputFDIndex(
        output=output,
        universe=universe,
        facts=facts,
        positions=positions,
        strict_rules=strict_rules,
        lax_rules=lax_rules,
        incidents=tuple(map(tuple, incidents)),
    )


def strict_output_fd_closure(index, seed):
    if seed.index is not index:
        raise ValueError("STRICT closure requires one exact output-local universe.")
    closure_mask = seed.mask
    unsatisfied = [rule.lhs_mask.bit_count() for rule in index.strict_rules]
    pending: deque[int] = deque(index.positions[item] for item in seed.classes)
    # A rule with no determinant (the key of at most one row) always fires.
    ready = [position for position, count in enumerate(unsatisfied) if not count]
    fired = [False] * len(index.strict_rules)
    witness: list[ProjectIROutputFDProofStep] = []
    while pending or ready:
        while pending:
            position = pending.popleft()
            for rule_position in index.incidents[position]:
                if fired[rule_position]:
                    continue
                unsatisfied[rule_position] -= 1
                if unsatisfied[rule_position] == 0:
                    heappush(ready, rule_position)
        if not ready:
            break
        rule_position = heappop(ready)
        fired[rule_position] = True
        rule = index.strict_rules[rule_position]
        new_mask = rule.rhs_mask & ~closure_mask
        if not new_mask:
            continue
        closure_mask |= new_mask
        derived = tuple(
            item
            for position, item in enumerate(index.universe)
            if new_mask & (1 << position)
        )
        witness.append(ProjectIROutputFDProofStep(fact=rule.fact, derived=derived))
        pending.extend(index.positions[item] for item in derived)
    classes = ProjectIROutputValueClassSet(
        index=index,
        classes=tuple(
            item
            for position, item in enumerate(index.universe)
            if closure_mask & (1 << position)
        ),
    )
    return ProjectIROutputStrictClosure(
        seed=seed,
        classes=classes,
        witness=tuple(witness),
    )


def strictly_determines_output(index, seed, requested):
    if seed.index is not index or requested.index is not index:
        raise ValueError("Determination requires one exact output-local universe.")
    closure = strict_output_fd_closure(index, seed)
    status = (
        ProjectIROutputDeterminationStatus.PROVEN
        if requested.mask & closure.classes.mask == requested.mask
        else ProjectIROutputDeterminationStatus.NOT_PROVEN
    )
    return ProjectIROutputDeterminationResult(
        seed=seed,
        requested=requested,
        closure=closure,
        status=status,
    )


def _source_seed(origins, output, classes):
    owner = output.row_shape.relation.identity
    matches = tuple(
        origin for origin in origins.source_origins if origin.identity.owner == owner
    )
    if len(matches) != 1:
        raise ValueError("Source output requires one exact grain origin.")
    origin = matches[0]
    source_keys = tuple(
        key
        for key in origins.value_fds.row_keys.candidate_keys
        if key.identity.owner == owner
    )
    keys = tuple(
        ProjectIROutputCandidateKey(
            output=output,
            determinants=tuple(
                classes[item.field_position] for item in key.identity.determinants
            ),
            strength=key.identity.strength,
            supports=(key,),
        )
        for key in source_keys
    )
    factors = origin.basis.universe.factors
    return keys, ProjectIRProvidedIntrinsicGrain(
        output=output,
        state=origin.basis.state,
        factors=factors,
        active=tuple(item.identity for item in factors),
        dependencies=origin.basis.dependencies,
        origin_set=origins,
        witness=origin,
    )


def _group_key_members(context, fields, incoming):
    """Each GROUP BY key's selected outputs, the input class it is a
    one-to-one image of, its links and the input class it compares, read
    from the grouped finalization's projections as the query-block IR reads
    them; no members when an output selects no exact key."""

    readiness = context.readiness
    keys = tuple(
        fact.target_occurrence
        for fact in readiness.dependency_facts
        if fact.kind is ProjectRelationClauseDependencyKind.GROUP_KEY_INPUT
    )
    sources, equal, constant = group_key_links(
        readiness, context.semantic_facts.let_scope_facts
    )

    def input_class(evidence):
        return next(
            (
                item
                for item in incoming.value_classes
                if any(member.evidence is evidence for member in item.members)
            ),
            None,
        )

    key_inputs = tuple(input_class(source) for source in sources)
    compared = tuple(input_class(key.key_field) for key in keys)
    members: list[list[ProjectIROutputFieldOccurrence]] = [[] for _ in keys]
    for member in fields:
        if member.evidence.result_role is not ProjectRowResultRole.GROUP_KEY:
            continue
        items = tuple(
            fact.item
            for fact in context.semantic_facts.select_facts
            if fact.field is member.evidence
        )
        projected = tuple(
            key
            for item, key in readiness.finalization.group_projections
            if len(items) == 1 and item is items[0]
        )
        index = tuple(
            position
            for position, key in enumerate(keys)
            if len(projected) == 1
            and key.item is projected[0].item
            and key.key_field is projected[0].key_field
        )
        if len(index) != 1:
            return None, key_inputs, (equal, constant), compared
        members[index[0]].append(member)
    return (
        tuple(tuple(group) for group in members),
        key_inputs,
        (equal, constant),
        compared,
    )


def build_project_ir_relational_property_stage(
    origins: ProjectGrainOriginSet,
    verification: ProjectIRVerificationResult,
) -> ProjectIRRelationalPropertyStage:
    order = derive_project_ir_topological_order(verification)
    if origins.evaluation is not verification.stage:
        raise ValueError("Relational construction requires exact shared roots.")
    built: dict[object, ProjectIROutputRelationalProperties] = {}
    values: list[ProjectIROutputRelationalProperties] = []
    for node in order:
        output = _row_output(verification, node)
        operator = _operator(verification, node)
        fields = _field_occurrences(output)
        incoming = _incoming(verification, node, built)
        if incoming is None:
            classes = _singleton_classes(output, fields)
            keys, provided_grain = _source_seed(origins, output, classes)
            fds = _key_fds(output, classes, keys)
        elif operator.kind is ProjectIRLogicalOperatorKind.GROUP_AGGREGATE:
            classes = _singleton_classes(output, fields)
            context = next(
                item
                for item in verification.stage.aggregate_contexts
                if item.operator is operator
            )
            origin = next(
                item
                for item in origins.aggregate_origins
                if item.identity.operator == operator.node.ref
            )
            dependencies = list(incoming.grain.dependencies)
            factors = (*incoming.grain.factors, *origin.basis.universe.factors)
            if context.group_keys:
                active = tuple(item.identity for item in origin.basis.universe.factors)
                # An input with no active grain factors, such as one global
                # aggregate row, gives no dependency either way, as in
                # `resolved_grouped_relational_properties`.
                if incoming.grain.active:
                    dependencies.append(
                        ProjectGrainDependencyFact(
                            determinants=incoming.grain.active,
                            dependents=active,
                        )
                    )
                group_fields = tuple(
                    target
                    for fact in context.semantic_facts.clause_dependencies
                    if fact.role.value == "group_key"
                    for target in fact.target_fields
                )
                if incoming.grain.active and any(
                    key.strength is ProjectRowUniquenessStrength.STRICT
                    and all(
                        any(
                            target is member.evidence
                            for target in group_fields
                            for member in determinant.members
                        )
                        for determinant in key.determinants
                    )
                    for key in incoming.keys
                ):
                    dependencies.append(
                        ProjectGrainDependencyFact(
                            determinants=active,
                            dependents=incoming.grain.active,
                        )
                    )
                members, key_inputs, links, compared = _group_key_members(
                    context, fields, incoming
                )
                classes, keys = grouped_key_classes(
                    output,
                    fields,
                    members,
                    key_inputs,
                    incoming,
                    (context, origin),
                    links,
                    compared,
                )
                state = ProjectGrainBasisState.FACTORIZED
            else:
                active = ()
                keys = ()
                state = ProjectGrainBasisState.GLOBAL
            provided_grain = ProjectIRProvidedIntrinsicGrain(
                output=output,
                state=state,
                factors=factors,
                active=active,
                dependencies=tuple(dependencies),
                origin_set=origins,
                witness=(incoming.grain, context, origin),
            )
            fds = _key_fds(output, classes, keys)
        else:
            classes, images = (
                _projection_images(incoming, operator, output, fields)
                if operator.kind is ProjectIRLogicalOperatorKind.FINAL_PROJECTION
                else _preserving_classes(incoming, output, fields)
            )
            keys, fds = _image_keys_and_fds(
                incoming,
                output,
                classes,
                images,
            )
            provided_grain = ProjectIRProvidedIntrinsicGrain(
                output=output,
                state=incoming.grain.state,
                factors=incoming.grain.factors,
                active=incoming.grain.active,
                dependencies=incoming.grain.dependencies,
                origin_set=origins,
                witness=(incoming.grain, operator),
            )
        item = ProjectIROutputRelationalProperties(
            output=output,
            fields=fields,
            value_classes=classes,
            keys=keys,
            fds=fds,
            fd_index=_compile_output_fd_index(output, classes, fds),
            grain=provided_grain,
        )
        if (
            incoming is not None
            and operator.kind is ProjectIRLogicalOperatorKind.LIMIT
            and limit_at_most_one(operator.evidence.owner)
        ):
            item = with_at_most_one_row(item, operator)
        if operator.kind is ProjectIRLogicalOperatorKind.ROW_FILTER:
            evidence = operator.evidence
            item = with_where_fixed(
                item, evidence.owner, evidence.let_scope_facts, operator
            )
        values.append(item)
        built[output.occurrence.ref] = item
    return ProjectIRRelationalPropertyStage(
        origins=origins,
        verification=verification,
        outputs=tuple(values),
    )


class ProjectIRGrainDirectionStatus(StrEnum):
    PROVEN = "proven"
    NOT_PROVEN = "not_proven"


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRCompiledGrainComparisonRule:
    fact: ProjectGrainDependencyFact = field(repr=False, compare=False, hash=False)
    lhs_mask: int
    rhs_mask: int


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRGrainComparisonDomain:
    factors: tuple[ProjectGrainFactorIdentity, ...]
    facts: tuple[ProjectGrainDependencyFact, ...]
    positions: Mapping[ProjectGrainFactorIdentity, int] = field(
        repr=False, compare=False, hash=False
    )
    rules: tuple[ProjectIRCompiledGrainComparisonRule, ...]
    incidents: tuple[tuple[int, ...], ...]

    def __post_init__(self) -> None:
        expected_positions = {
            factor: position for position, factor in enumerate(self.factors)
        }
        if (
            len(expected_positions) != len(self.factors)
            or dict(self.positions) != expected_positions
        ):
            raise ValueError("Comparison domain requires distinct ordered factors.")
        object.__setattr__(self, "positions", MappingProxyType(expected_positions))
        if any(
            rule.fact is not fact
            for rule, fact in zip(self.rules, self.facts, strict=True)
        ) or len(self.rules) != len(self.facts):
            raise ValueError("Comparison rules must retain normative fact order.")
        expected_rules = tuple(
            ProjectIRCompiledGrainComparisonRule(
                fact=fact,
                lhs_mask=sum(
                    1 << expected_positions[item] for item in fact.determinants
                ),
                rhs_mask=sum(1 << expected_positions[item] for item in fact.dependents),
            )
            for fact in self.facts
        )
        if any(
            actual.lhs_mask != expected.lhs_mask or actual.rhs_mask != expected.rhs_mask
            for actual, expected in zip(self.rules, expected_rules, strict=True)
        ):
            raise ValueError("Comparison compiled masks must match normative facts.")
        expected_incidents = tuple(
            tuple(
                rule_position
                for rule_position, rule in enumerate(expected_rules)
                if rule.lhs_mask & (1 << position)
            )
            for position in range(len(self.factors))
        )
        if self.incidents != expected_incidents:
            raise ValueError("Comparison incidents must retain normative rule order.")


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRGrainComparisonFactorSet:
    domain: ProjectIRGrainComparisonDomain
    factors: tuple[ProjectGrainFactorIdentity, ...]
    mask: int = field(init=False)

    def __post_init__(self) -> None:
        if any(factor not in self.domain.positions for factor in self.factors):
            raise ValueError("Comparison factor set requires its exact domain.")
        mask = sum(1 << self.domain.positions[factor] for factor in self.factors)
        expected = tuple(
            factor
            for position, factor in enumerate(self.domain.factors)
            if mask & (1 << position)
        )
        if expected != self.factors:
            raise ValueError("Comparison factor set must follow domain order.")
        object.__setattr__(self, "mask", mask)


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRGrainProofStep:
    fact: ProjectGrainDependencyFact = field(repr=False, compare=False, hash=False)
    derived: tuple[ProjectGrainFactorIdentity, ...]


def _indexed_grain_closure(domain, seed_mask):
    closure_mask = seed_mask
    unsatisfied = [rule.lhs_mask.bit_count() for rule in domain.rules]
    pending: deque[int] = deque(
        position
        for position in range(len(domain.factors))
        if seed_mask & (1 << position)
    )
    ready: list[int] = []
    fired = [False] * len(domain.rules)
    witness: list[ProjectIRGrainProofStep] = []
    while pending or ready:
        while pending:
            position = pending.popleft()
            for rule_position in domain.incidents[position]:
                if fired[rule_position]:
                    continue
                unsatisfied[rule_position] -= 1
                if unsatisfied[rule_position] == 0:
                    heappush(ready, rule_position)
        if not ready:
            break
        rule_position = heappop(ready)
        fired[rule_position] = True
        rule = domain.rules[rule_position]
        new_mask = rule.rhs_mask & ~closure_mask
        if not new_mask:
            continue
        closure_mask |= new_mask
        derived = tuple(
            factor
            for position, factor in enumerate(domain.factors)
            if new_mask & (1 << position)
        )
        witness.append(ProjectIRGrainProofStep(fact=rule.fact, derived=derived))
        pending.extend(domain.positions[factor] for factor in derived)
    return closure_mask, tuple(witness)


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRGrainDirectionalDetermination:
    source: ProjectIRProvidedIntrinsicGrain = field(
        repr=False, compare=False, hash=False
    )
    target: ProjectIRProvidedIntrinsicGrain = field(
        repr=False, compare=False, hash=False
    )
    seed: ProjectIRGrainComparisonFactorSet
    requested: ProjectIRGrainComparisonFactorSet
    closure: ProjectIRGrainComparisonFactorSet
    witness: tuple[ProjectIRGrainProofStep, ...]
    status: ProjectIRGrainDirectionStatus

    def __post_init__(self) -> None:
        if not (self.seed.domain is self.requested.domain is self.closure.domain):
            raise ValueError("Directional result requires one exact comparison domain.")
        expected_seed = tuple(
            factor
            for factor in self.seed.domain.factors
            if factor in self.source.active
        )
        expected_requested = tuple(
            factor
            for factor in self.seed.domain.factors
            if factor in self.target.active
        )
        if (
            self.seed.factors != expected_seed
            or self.requested.factors != expected_requested
        ):
            raise ValueError("Directional seed/request must retain exact properties.")
        expected_mask, expected_witness = (
            (self.seed.mask, ())
            if self.requested.mask == 0
            else _indexed_grain_closure(self.seed.domain, self.seed.mask)
        )
        if (
            self.closure.mask != expected_mask
            or len(self.witness) != len(expected_witness)
            or any(
                actual.fact is not expected.fact or actual.derived != expected.derived
                for actual, expected in zip(self.witness, expected_witness, strict=True)
            )
        ):
            raise ValueError("Directional witness must replay the indexed fixed point.")
        proven = self.requested.mask & self.closure.mask == self.requested.mask
        expected_status = (
            ProjectIRGrainDirectionStatus.PROVEN
            if proven
            else ProjectIRGrainDirectionStatus.NOT_PROVEN
        )
        if self.status is not expected_status:
            raise ValueError("Directional status must match the retained closure.")


def _comparison_domain(left, right):
    factors: list[ProjectGrainFactorIdentity] = []
    for factor in (*left.factors, *right.factors):
        if factor.identity not in factors:
            factors.append(factor.identity)
    facts: list[ProjectGrainDependencyFact] = []
    for fact in (*left.dependencies, *right.dependencies):
        if not any(fact is retained for retained in facts):
            facts.append(fact)
        for factor in (*fact.determinants, *fact.dependents):
            if factor not in factors:
                factors.append(factor)
    positions = {factor: position for position, factor in enumerate(factors)}
    rules = tuple(
        ProjectIRCompiledGrainComparisonRule(
            fact=fact,
            lhs_mask=sum(1 << positions[item] for item in fact.determinants),
            rhs_mask=sum(1 << positions[item] for item in fact.dependents),
        )
        for fact in facts
    )
    incidents = tuple(
        tuple(
            rule_position
            for rule_position, rule in enumerate(rules)
            if rule.lhs_mask & (1 << position)
        )
        for position in range(len(factors))
    )
    return ProjectIRGrainComparisonDomain(
        factors=tuple(factors),
        facts=tuple(facts),
        positions=positions,
        rules=rules,
        incidents=incidents,
    )


def _direction(domain, source, target):
    seed = ProjectIRGrainComparisonFactorSet(
        domain=domain,
        factors=tuple(factor for factor in domain.factors if factor in source.active),
    )
    requested = ProjectIRGrainComparisonFactorSet(
        domain=domain,
        factors=tuple(factor for factor in domain.factors if factor in target.active),
    )
    closure_mask, witness = (
        (seed.mask, ())
        if requested.mask == 0
        else _indexed_grain_closure(domain, seed.mask)
    )
    closure = ProjectIRGrainComparisonFactorSet(
        domain=domain,
        factors=tuple(
            factor
            for position, factor in enumerate(domain.factors)
            if closure_mask & (1 << position)
        ),
    )
    status = (
        ProjectIRGrainDirectionStatus.PROVEN
        if requested.mask & closure.mask == requested.mask
        else ProjectIRGrainDirectionStatus.NOT_PROVEN
    )
    return ProjectIRGrainDirectionalDetermination(
        source=source,
        target=target,
        seed=seed,
        requested=requested,
        closure=closure,
        witness=witness,
        status=status,
    )


@dataclass(frozen=True, slots=True, kw_only=True)
class ProjectIRGrainComparison:
    left: ProjectIRProvidedIntrinsicGrain
    right: ProjectIRProvidedIntrinsicGrain
    domain: ProjectIRGrainComparisonDomain
    left_to_right: ProjectIRGrainDirectionalDetermination
    right_to_left: ProjectIRGrainDirectionalDetermination
    status: ProjectIRGrainComparisonStatus

    def __post_init__(self) -> None:
        if not (
            self.left_to_right.source is self.left
            and self.left_to_right.target is self.right
            and self.right_to_left.source is self.right
            and self.right_to_left.target is self.left
            and self.left_to_right.seed.domain is self.domain
            and self.right_to_left.seed.domain is self.domain
        ):
            raise ValueError("Comparison requires two exact directional results.")
        expected = {
            (
                ProjectIRGrainDirectionStatus.PROVEN,
                ProjectIRGrainDirectionStatus.PROVEN,
            ): ProjectIRGrainComparisonStatus.EQUAL,
            (
                ProjectIRGrainDirectionStatus.PROVEN,
                ProjectIRGrainDirectionStatus.NOT_PROVEN,
            ): ProjectIRGrainComparisonStatus.LEFT_FINER,
            (
                ProjectIRGrainDirectionStatus.NOT_PROVEN,
                ProjectIRGrainDirectionStatus.PROVEN,
            ): ProjectIRGrainComparisonStatus.RIGHT_FINER,
            (
                ProjectIRGrainDirectionStatus.NOT_PROVEN,
                ProjectIRGrainDirectionStatus.NOT_PROVEN,
            ): ProjectIRGrainComparisonStatus.INCOMPARABLE,
        }[(self.left_to_right.status, self.right_to_left.status)]
        if self.status is not expected:
            raise ValueError("Comparison status must derive from both directions.")


def compare_project_ir_grain(left, right):
    domain = _comparison_domain(left, right)
    left_to_right = _direction(domain, left, right)
    right_to_left = _direction(domain, right, left)
    status = {
        (
            ProjectIRGrainDirectionStatus.PROVEN,
            ProjectIRGrainDirectionStatus.PROVEN,
        ): ProjectIRGrainComparisonStatus.EQUAL,
        (
            ProjectIRGrainDirectionStatus.PROVEN,
            ProjectIRGrainDirectionStatus.NOT_PROVEN,
        ): ProjectIRGrainComparisonStatus.LEFT_FINER,
        (
            ProjectIRGrainDirectionStatus.NOT_PROVEN,
            ProjectIRGrainDirectionStatus.PROVEN,
        ): ProjectIRGrainComparisonStatus.RIGHT_FINER,
        (
            ProjectIRGrainDirectionStatus.NOT_PROVEN,
            ProjectIRGrainDirectionStatus.NOT_PROVEN,
        ): ProjectIRGrainComparisonStatus.INCOMPARABLE,
    }[(left_to_right.status, right_to_left.status)]
    return ProjectIRGrainComparison(
        left=left,
        right=right,
        domain=domain,
        left_to_right=left_to_right,
        right_to_left=right_to_left,
        status=status,
    )


def transfer_set_properties(
    output: ProjectIRRelationalRowOutput,
    inputs: tuple[ProjectIROutputRelationalProperties, ...],
    origin: ProjectSetGrainOrigin,
) -> ProjectIROutputRelationalProperties:
    """Exact positional subset images in the existing property kernel."""
    fields = _field_occurrences(output)
    operation = origin.witness
    from pietto.ast_nodes import SetRelationDef

    definition = operation.owner.definition
    if (
        not isinstance(definition, SetRelationDef)
        or len(inputs) != len(operation.uses)
        or any(len(p.fields) != len(fields) for p in inputs)
    ):
        raise ValueError("Set property transfer requires every exact positional input.")
    kind = definition.body.kind
    return transfer_resolved_set_properties(
        output,
        inputs,
        origin=origin,
        kind=kind,
        operation=operation,
        uses=operation.uses,
        fields=fields,
        subset_factor=ProjectSetGrainFactorIdentity(origin=origin)
        if origin.factor is None
        else None,
        repeatable=kind is not SetOperationKind.EXCEPT
        or not reads_capturing_limit(
            operation.uses[0].authority.owner, operation.uses[0].authority.completion
        ),
    )


def transfer_resolved_set_properties(
    output,
    inputs: tuple[ProjectIROutputRelationalProperties, ...],
    *,
    origin,
    kind,
    operation,
    uses,
    fields=None,
    subset_factor=None,
    repeatable: bool,
) -> ProjectIROutputRelationalProperties:
    """The same positional key/FD/grain kernel after resolved SET admission.

    An INTERSECT or EXCEPT ALL keeps its left input's grain when a strict
    key identifies each left row. Without one, which of two equal left rows
    survives is no fact, so its rows are their own domain (`subset_factor`),
    as a UNION ALL's are. `repeatable` says whether two reads of the left
    input give the same rows."""
    fields = _field_occurrences(output) if fields is None else fields
    if len(inputs) != len(uses) or any(len(p.fields) != len(fields) for p in inputs):
        raise ValueError("Set property transfer requires every exact positional input.")
    subsets = (
        ()
        if kind is SetOperationKind.UNION
        else inputs
        if kind is SetOperationKind.INTERSECT
        else inputs[:1]
    )
    # Merge only value-class images guaranteed by the retained subset inputs.
    groups = [{i} for i in range(len(fields))]
    for incoming in subsets:
        for value in incoming.value_classes:
            positions = {member.field_position for member in value.members}
            overlaps = [group for group in groups if group & positions]
            merged = set().union(*overlaps)
            groups = [group for group in groups if not group & positions]
            groups.append(merged)
    groups.sort(key=min)
    classes = tuple(
        ProjectIROutputValueClass(
            output=output,
            members=tuple(fields[i] for i in range(len(fields)) if i in group),
        )
        for group in groups
    )
    keys: list[ProjectIROutputCandidateKey] = []
    fds: list[ProjectIROutputValueFD] = []
    for ordinal, incoming in enumerate(subsets):
        images = {
            old: next(
                group
                for group in classes
                if any(
                    member.field_position == old.members[0].field_position
                    for member in group.members
                )
            )
            for old in incoming.value_classes
        }
        mapped_keys, mapped_fds = _image_keys_and_fds(
            incoming,
            output,
            classes,
            images,
            # One anchor, which a portable plan encodes; the use names its
            # operation.
            support=uses[ordinal],
            coalesced=True,
        )
        keys.extend(mapped_keys)
        fds.extend(mapped_fds)
    retained_keys = _frontier(tuple(keys))
    retained_fds = _key_fds(output, classes, retained_keys, tuple(fds))
    factor = origin.factor
    left = inputs[0].grain
    if factor is not None:
        grain = ProjectIRProvidedIntrinsicGrain(
            output=output,
            state=ProjectGrainBasisState.FACTORIZED,
            factors=(ProjectGrainDomainFactor(identity=factor),),
            active=(factor,),
            dependencies=(),
            origin_set=origin,
            witness=operation,
        )
    elif left.state is ProjectGrainBasisState.GLOBAL or (
        kind is SetOperationKind.INTERSECT
        and any(p.grain.state is ProjectGrainBasisState.GLOBAL for p in inputs)
    ):
        grain = ProjectIRProvidedIntrinsicGrain(
            output=output,
            state=ProjectGrainBasisState.GLOBAL,
            factors=(),
            active=(),
            dependencies=(),
            origin_set=origin,
            witness=operation,
        )
    elif left.state is ProjectGrainBasisState.FACTORIZED and any(
        key.strength is ProjectRowUniquenessStrength.STRICT for key in inputs[0].keys
    ):
        # A strict key identifies each left row class uniquely; no duplicate winner.
        grain = ProjectIRProvidedIntrinsicGrain(
            output=output,
            state=left.state,
            factors=left.factors,
            active=left.active,
            dependencies=left.dependencies,
            origin_set=origin,
            witness=(operation, inputs[0]),
        )
    elif left.state is ProjectGrainBasisState.FACTORIZED and subset_factor is not None:
        grain = ProjectIRProvidedIntrinsicGrain(
            output=output,
            state=ProjectGrainBasisState.FACTORIZED,
            factors=(ProjectGrainDomainFactor(identity=subset_factor),),
            active=(subset_factor,),
            dependencies=(),
            origin_set=origin,
            witness=operation,
        )
    else:
        grain = ProjectIRProvidedIntrinsicGrain(
            output=output,
            state=ProjectGrainBasisState.UNKNOWN,
            factors=left.factors,
            active=(),
            dependencies=left.dependencies,
            origin_set=origin,
            witness=operation,
        )
    result = ProjectIROutputRelationalProperties(
        output=output,
        fields=fields,
        value_classes=classes,
        keys=retained_keys,
        fds=retained_fds,
        fd_index=_compile_output_fd_index(output, classes, retained_fds),
        grain=grain,
    )
    # An EXCEPT that removes the rows of its own left input keeps none where
    # both reads of that one CTE give the same rows.
    if (
        kind is SetOperationKind.EXCEPT
        and repeatable
        and any(item is inputs[0] for item in inputs[1:])
    ):
        return with_at_most_one_row(result, operation)
    return result


def with_distinct_row_key(
    properties: ProjectIROutputRelationalProperties, support: object
) -> ProjectIROutputRelationalProperties:
    """A SELECT DISTINCT output keeps no two equal rows, so its complete row
    is a key; a nested field has no equality, so it leaves no such key."""

    if not properties.value_classes or any(
        item.evidence.resolved_type.kind is ProjectResolvedTypeKind.NESTED_RELATION
        for item in properties.fields
    ):
        return properties
    key = ProjectIROutputCandidateKey(
        output=properties.output,
        determinants=properties.value_classes,
        strength=ProjectRowUniquenessStrength.STRICT,
        supports=(support,),
    )
    keys = _frontier((*properties.keys, key))
    if [(k, k.alternative) for k in keys] == [
        (k, k.alternative) for k in properties.keys
    ]:
        return properties
    return replace(properties, keys=keys)


def with_fixed_classes(
    properties: ProjectIROutputRelationalProperties,
    fixed: Mapping[ProjectIROutputValueClass, bool],
    support: object,
) -> ProjectIROutputRelationalProperties:
    """The rows a WHERE keeps whose conjuncts fix the value classes `fixed`,
    each to one value (True) or only to NULL (False): a key holds without a
    fixed class, a LAX key only without one fixed to a value, as it says
    nothing of rows with a NULL."""

    strict = ProjectRowUniquenessStrength.STRICT
    reduced = tuple(
        ProjectIROutputCandidateKey(
            output=properties.output,
            determinants=rest,
            strength=key.strength,
            supports=(*key.supports, support),
            alternative=key.alternative,
        )
        for key in properties.keys
        if len(
            rest := tuple(
                item
                for item in key.determinants
                if not (item in fixed and (fixed[item] or key.strength is strict))
            )
        )
        < len(key.determinants)
    )
    if not reduced:
        return properties
    output, classes = properties.output, properties.value_classes
    fds = _key_fds(output, classes, reduced, properties.fds)
    return replace(
        properties,
        keys=_frontier((*properties.keys, *reduced)),
        fds=fds,
        fd_index=_compile_output_fd_index(output, classes, fds),
    )


def with_where_fixed(
    properties: ProjectIROutputRelationalProperties,
    owner: object,
    let_scope: ProjectRelationLetScopeFacts | None,
    support: object,
) -> ProjectIROutputRelationalProperties:
    """`with_fixed_classes` of the classes holding the input fields that the
    WHERE of `owner`'s body fixes (`where_fixed_fields`)."""

    marks: dict[ProjectIROutputValueClass, bool] = {}
    for field_, value_fixed in where_fixed_fields(owner, let_scope):
        for value in properties.value_classes:
            if any(member.evidence is field_ for member in value.members):
                marks[value] = marks.get(value, False) or value_fixed
    return with_fixed_classes(properties, marks, support)


def with_at_most_one_row(
    properties: ProjectIROutputRelationalProperties, support: object
) -> ProjectIROutputRelationalProperties:
    """An output of at most one row: the empty column set is its key, and it
    determines every value class."""

    output, classes = properties.output, properties.value_classes
    key = ProjectIROutputCandidateKey(
        output=output,
        determinants=(),
        strength=ProjectRowUniquenessStrength.STRICT,
        supports=(support,),
    )
    fds = _key_fds(output, classes, (key,), properties.fds)
    return replace(
        properties,
        keys=_frontier((*properties.keys, key)),
        fds=fds,
        fd_index=_compile_output_fd_index(output, classes, fds),
    )


def limit_at_most_one(owner: object) -> bool:
    """Whether a relation's `limit` literal keeps at most one row of it. A
    capturing let runs once per outer row, so its `limit` bounds the rows
    of one outer row only."""

    let = getattr(owner, "authored_block", None)
    if type(let) is LetRelationDef and let.captures:
        return False
    clause = getattr(getattr(owner, "definition", None), "limit_clause", None)
    literal = None if clause is None else clause.expression
    return (
        type(literal) is LiteralExpr
        and type(literal.value) is int
        and literal.value <= 1
    )


def reads_capturing_limit(owner: object, completion: Any) -> bool:
    """Whether a relation reads a capturing let with a `limit`, itself or
    through the relations and blocks it reads. MySQL may merge a CTE into
    each of its reads, each of which then runs that `limit` again, and the
    `limit` may pick other tied rows each time."""

    edges = (*completion.dependencies, *completion.expression_uses)
    pending, seen = [owner], set()
    while pending:
        current = pending.pop()
        if id(current) in seen:
            continue
        seen.add(id(current))
        let = getattr(current, "authored_block", None)
        if (
            type(let) is LetRelationDef
            and let.captures
            and getattr(getattr(current, "definition", None), "limit_clause", None)
            is not None
        ):
            return True
        pending.extend(edge.target for edge in edges if edge.consumer is current)
    return False


def distinct_output_grain(
    output: ProjectIRRelationalRowOutput,
    origin: ProjectDistinctGrainOrigin | CompiledGrainChange,
    *,
    witness: object,
) -> ProjectIRProvidedIntrinsicGrain:
    """The existing DISTINCT quotient posture for semantic and combined outputs."""
    factor = origin.factor
    return ProjectIRProvidedIntrinsicGrain(
        output=output,
        state=ProjectGrainBasisState.GLOBAL
        if factor is None
        else ProjectGrainBasisState.FACTORIZED,
        factors=() if factor is None else (ProjectGrainDomainFactor(identity=factor),),
        active=() if factor is None else (factor,),
        dependencies=(),
        origin_set=origin,
        witness=witness,
    )
