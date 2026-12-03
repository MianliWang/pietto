"""Admitted JOIN structures, membership wrappers and joined port realization."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, TYPE_CHECKING

if TYPE_CHECKING:
    from pietto._project.project_sql_emission_unnest import NestedRead

from pietto._project import project_sql_plan_expressions as row
from pietto._project import project_sql_emission_rows as rows
from pietto._project import project_sql_emission_aggregation as grouping
from pietto._project import project_sql_emission_windows as windowing
from pietto._project import project_sql_emission_results as resulting
from pietto._project import project_sql_emission_sets as setting
from pietto._project import project_sql_plan_windows as plan_windows
from pietto._project import project_sql_plan_aggregation as plan_aggregation
from pietto._project.model import ProjectResolvedTypeKind, ProjectRowFieldNullability
from pietto._project.project_sql_plan_joins import (
    ProjectSQLJoinPortKind,
    ProjectSQLJoinRows,
)
from pietto.ast_nodes import AuthoredJoinKind, SourceDef

__all__: tuple[str, ...] = ()

NATIVE_KINDS = {
    AuthoredJoinKind.CROSS: "CROSS JOIN",
    AuthoredJoinKind.INNER: "INNER JOIN",
    AuthoredJoinKind.LEFT: "LEFT JOIN",
    AuthoredJoinKind.RIGHT: "RIGHT JOIN",
    AuthoredJoinKind.FULL: "FULL JOIN",
}
MEMBERSHIP = {
    AuthoredJoinKind.SEMI: "exists",
    AuthoredJoinKind.ANTI: "not_exists",
}
EXPECTED_ROWS = {
    AuthoredJoinKind.INNER: ProjectSQLJoinRows.MATCHED_PAIRS,
    AuthoredJoinKind.LEFT: ProjectSQLJoinRows.LEFT_PRESERVED,
    AuthoredJoinKind.CROSS: ProjectSQLJoinRows.CARTESIAN_PAIRS,
    AuthoredJoinKind.RIGHT: ProjectSQLJoinRows.RIGHT_PRESERVED,
    AuthoredJoinKind.FULL: ProjectSQLJoinRows.BOTH_PRESERVED,
    AuthoredJoinKind.SEMI: ProjectSQLJoinRows.LEFT_EXISTS,
    AuthoredJoinKind.ANTI: ProjectSQLJoinRows.LEFT_NOT_EXISTS,
}
# The published R09 restricted FULL domain: PostgreSQL only, and only over the
# reviewed physical signed-integer types of direct cross-input V01 fields.
FULL_STORAGE = {"pg_int2", "pg_int4", "pg_int8"}
NULLABILITY = {
    ProjectRowFieldNullability.NON_NULL: False,
    ProjectRowFieldNullability.NULLABLE: True,
    ProjectRowFieldNullability.UNKNOWN: "unknown",
}
SENTINEL = "1"


@dataclass(frozen=True, slots=True, eq=False)
class JoinInput:
    """One JOIN input relation, its alias and its exact pre-match columns."""

    original: Any
    ordinal: int
    use: Any
    producer: Any
    symbol: Any
    columns: tuple[rows.StageColumn | NestedRead, ...]
    ports: tuple[Any, ...]
    source: Any = None
    """The plan source definition this input scans, when it reaches one."""


@dataclass(frozen=True, slots=True, eq=False)
class JoinEquality:
    """One retained relationship base equality between two pre-match ports."""

    original: Any
    left: rows.StageColumn
    right: rows.StageColumn
    left_port: Any
    right_port: Any
    left_scope: Any
    right_scope: Any


@dataclass(frozen=True, slots=True, eq=False)
class JoinColumn:
    """One published joined output port, with its pre-match carrier."""

    position: int
    port: Any
    match: Any
    label: str
    symbol: Any
    column: rows.StageColumn
    scope: Any
    read: rows.StageColumn


@dataclass(frozen=True, slots=True, eq=False)
class JoinBody:
    """One generated SELECT publishing exactly one JOIN occurrence's ports."""

    join: Any
    index: int
    inputs: tuple[JoinInput, JoinInput]
    equalities: tuple[JoinEquality, ...]
    predicate: Any
    columns: tuple[JoinColumn, ...]
    symbol: Any
    cte_columns: tuple[Any, ...]
    membership: str | None
    sentinel: Any


def joined_definitions(plan) -> dict[Any, tuple[Any, ...]]:
    """Ordered JOIN occurrences per definition, exactly as the plan retained them."""
    grouped: dict[Any, list[Any]] = {}
    for join in plan.joins:
        grouped.setdefault(join.definition, []).append(join)
    result = {}
    for definition, items in grouped.items():
        ordered = sorted(items, key=lambda join: join.position)
        if tuple(join.position for join in ordered) != tuple(range(len(ordered))):
            return {}
        result[definition] = tuple(ordered)
    return result


SITED = {
    row.ProjectSQLBetween,
    row.ProjectSQLConditional,
    row.ProjectSQLMembership,
    row.ProjectSQLCast,
    row.ProjectSQLScalarCall,
}


def sited_admitted(expression, family, paired=False) -> bool:
    """A JOIN plan renders these forms at a joined SELECT item. PostgreSQL also
    renders them, by the single-input rules, in a definition with no JOIN of
    its own (one the JOIN reads, or one that reads its rows), and a call inside
    an aggregate argument; joined LET, WHERE and ON sites and every QUALIFY
    keep their limits.
    MySQL keeps all of them, except as PostgreSQL in a statement its reader
    pairs with an S14 form (``paired``, `project_sql_emission_paired`). A
    JOIN `on` `same_value` of a qualified cell opens through
    admitted_join_shape's ``nullsafe`` instead (rows.nullsafe_join_cell)."""
    site = expression.site
    if type(site) is row.ProjectSQLJoinedSite:
        return (
            type(expression) in SITED
            and site.role is row.ProjectSQLExpressionRole.SELECT
        )
    if family != "postgres" and not paired:
        return False
    return type(expression) is plan_aggregation.ProjectSQLAggregateArgumentCall or (
        type(expression) in SITED
        and (
            type(site) is row.ProjectSQLExpressionSite
            or type(site) is plan_aggregation.ProjectSQLAggregateSite
            and site.role
            in {
                row.ProjectSQLExpressionRole.SELECT,
                row.ProjectSQLExpressionRole.SATISFYING,
            }
        )
    )


def _holds(records, values, roles, spared=()) -> bool:
    """Whether these record values, through operation operands, hold an
    operation of one of ``roles`` whose operator is not ``spared``."""
    pending, seen = list(values), set()
    while pending:
        value = pending.pop()
        if type(value) is tuple:
            pending.extend(value)
        elif getattr(value, "kind", None) == "operation" and value not in seen:
            seen.add(value)
            operator = records[value].get("operator")
            if operator[0] in roles and operator not in spared:
                return True
            pending.extend(records[value].get("operands"))
    return False


# The compiled operator roles of SITED.
SITED_ROLES = frozenset({"between", "conditional", "membership", "cast", "scalar_call"})


def compiled_joined_sited(records, executable) -> bool:
    """`sited_admitted` at the sites it refuses in either family, for compiled
    records of a statement with a JOIN: a SITED form in a let or where row of
    a definition with a JOIN of its own, in a qualify row of any definition,
    or in a JOIN `on` tree. A JOIN `on` `same_value` is the replay's cell
    law's concern instead."""
    joined = {records[a].get("owner") for a in executable if a.kind == "join"}
    if not joined:
        return False
    for address in executable:
        record = records[address]
        if address.kind == "join":
            if _holds(
                records, record.values, SITED_ROLES, {("scalar_call", "same_value")}
            ):
                return True
        elif (
            address.kind == "row"
            and (
                record.get("stage") == "qualify"
                or record.get("owner") in joined
                and record.get("stage") in {"let", "where"}
            )
            and _holds(records, record.values, SITED_ROLES)
        ):
            return True
    return False


def compiled_sited_problem(records, executable):
    """`sited_admitted` for MySQL compiled records at the S14 positions: in a
    statement with a JOIN, a SITED form in a row of a definition with no
    JOIN of its own, or a scalar call in an aggregate argument. The caller
    opens them only in a paired S14 form; the replay's other laws stand."""
    joined = {records[a].get("owner") for a in executable if a.kind == "join"}
    if not joined:
        return None
    for record in records.values():
        kind = record.address.kind
        if record.address not in executable:
            continue
        if kind == "aggregate_value" and _holds(
            records, record.get("arguments"), {"scalar_call"}
        ):
            return "COMPILED_AGGREGATE_ARGUMENT"
        if (
            kind == "row"
            and record.get("owner") not in joined
            and _holds(records, record.values, SITED_ROLES)
        ):
            return "COMPILED_OPERATOR"
    return None


def admitted_join_shape(plan, family, nullsafe=frozenset(), *, paired=False) -> bool:
    """Ordered JOIN chains over admitted inputs with the existing row tail;
    ``paired`` as for `sited_admitted`.

    ``nullsafe`` holds the refs of the JOIN `on` `same_value` calls a cell
    admits (rows.nullsafe_join_calls); every other call keeps its limits."""
    if not plan.joins or not resulting.boundaries_admitted(plan):
        return False
    if not setting.bodies_admitted(plan):
        return False
    if any(
        type(expression)
        not in {
            row.ProjectSQLLiteral,
            row.ProjectSQLBoundLiteral,
            row.ProjectSQLParameterRead,
            row.ProjectSQLReference,
            row.ProjectSQLJoinedReference,
            row.ProjectSQLMatchReference,
            row.ProjectSQLUnary,
            row.ProjectSQLBinary,
            row.ProjectSQLComparison,
            row.ProjectSQLIsNull,
            row.ProjectSQLRelationExists,
            row.ProjectSQLAny,
            row.ProjectSQLAnyReference,
            row.ProjectSQLRelationScalar,
            row.ProjectSQLRelationMembership,
            row.ProjectSQLCapturedField,
            row.ProjectSQLListOperation,
            row.ProjectSQLElementReference,
            grouping.ProjectSQLResultReference,
            plan_windows.ProjectSQLWindowReference,
        }
        and not sited_admitted(expression, family, paired)
        and expression.ref not in nullsafe
        for expression in plan.expressions
    ):
        return False
    if not grouping.blocks_admitted(plan) or not windowing.blocks_admitted(plan):
        return False
    grouped = joined_definitions(plan)
    if not grouped:
        return False
    tails = {tail.definition: tail for tail in plan.join_tails}
    if set(tails) != set(grouped):
        return False
    named = tuple(
        item
        for item in plan.bindings.definitions
        if type(item.entry.owner.definition) is not SourceDef
    )
    if not named or not (plan.sources or plan.values_bodies):
        return False
    inputs = {item.ref: item for item in plan.join_inputs}
    ports = {port.ref: port for port in plan.join_ports}
    for definition, joins in grouped.items():
        tail = tails[definition]
        final = joins[-1]
        if tail.join is not final.ref or len(tail.ports) != len(tail.fields):
            return False
        if any(reference not in set(final.outputs) for reference in tail.ports):
            return False
        for join in joins:
            if (
                join.kind not in EXPECTED_ROWS
                or join.rows is not (EXPECTED_ROWS[join.kind])
            ):
                return False
            if (join.kind is AuthoredJoinKind.CROSS) != (
                join.on is None and not join.equalities
            ):
                return False
            if len(join.inputs) != 2 or any(
                reference not in inputs for reference in join.inputs
            ):
                return False
            if any(reference not in ports for reference in join.outputs):
                return False
            left, right = (inputs[reference] for reference in join.inputs)
            if (left.ordinal, right.ordinal) != (0, 1):
                return False
            for item in (left, right):
                if (item.producer is None) == (item.predecessor is None):
                    return False
                if (item.binding_use is None) != (item.producer is None):
                    return False
                if len(item.ports) != len(item.source.source_properties.fields):
                    return False
            width = len(left.ports) + len(right.ports)
            expected = len(left.ports) if join.kind in MEMBERSHIP else width
            if len(join.outputs) != expected:
                return False
            match = tuple(
                port
                for port in plan.join_ports
                if port.block is join.ref and port.kind is ProjectSQLJoinPortKind.MATCH
            )
            if len(match) != width or tuple(port.ref for port in match) != (
                *left.ports,
                *right.ports,
            ):
                return False
            for position, reference in enumerate(join.outputs):
                port = ports[reference]
                if (
                    port.block is not join.ref
                    or port.kind is not ProjectSQLJoinPortKind.OUTPUT
                    or port.position != position
                    or port.source is not match[position].ref
                ):
                    return False
    return True


def null_rejected_ports(join, equalities, predicate) -> frozenset:
    """Pre-match ports the join's own effective ON proves cannot be NULL.

    Only a matched-pairs INNER join publishes every row through its condition, so
    only there does a NULL operand remove the row. A conjunct proves its own direct
    comparison operands, the operand of its `is not None` test, and itself when it
    is a direct field read (the semantic layer's three null-rejection reasons); an
    OR branch, an `is None` test and a computed operand prove nothing. Retained
    relationship equalities are comparisons over two pre-match ports and prove
    both.
    """
    nodes = {}
    pending = [] if predicate is None else [predicate]
    while pending:
        value = pending.pop()
        if id(value) in nodes:
            continue
        if type(value) is rows.SQLStageReference:
            nodes[id(value)] = ("read", None, (), value.port)
        elif type(value) is rows.SQLOperation:
            expression = value.original.expression
            nodes[id(value)] = (
                value.kind,
                ("is_not_null" if expression.negated else "is_null")
                if value.kind == "null_test"
                else getattr(expression, "operator", None),
                tuple(id(v) for v in value.operands),
                None,
            )
            pending.extend(value.operands)
        else:
            nodes[id(value)] = ("opaque", None, (), None)
    return resolved_null_rejected_ports(
        join.kind,
        tuple((e.left_port, e.right_port) for e in equalities),
        None if predicate is None else id(predicate),
        nodes,
    )


def resolved_null_rejected_ports(kind, equalities, predicate, nodes) -> frozenset:
    """Original ON proof over resolved nodes; keys retain exact use identity."""
    if kind is not AuthoredJoinKind.INNER:
        return frozenset()
    proved = {port for pair in equalities for port in pair}
    pending = [] if predicate is None else [predicate]
    seen = set()
    while pending:
        address = pending.pop()
        if address in seen:
            continue
        seen.add(address)
        operation, token, operands, port = nodes[address]
        if operation == "logical" and token == "and":
            pending.extend(operands)
        elif operation == "read":
            proved.add(port)
        elif operation == "comparison" or (operation, token) == (
            "null_test",
            "is_not_null",
        ):
            proved.update(nodes[a][3] for a in operands if nodes[a][0] == "read")
    return frozenset(proved)


def port_realization(port, read: rows.StageColumn, *, outer: bool, proved=False):
    """The exact realization of one joined port over its pre-match carrier.

    An outer port keeps the carrier's physical storage and value domain and only
    gains the possibility of NULL; the original declaration is never rewritten.
    A nullable carrier narrows to NON NULL only where `proved` reports that this
    join's own condition rejects a NULL in that exact pre-match port.
    """
    logical = port.field.evidence.resolved_type
    nullable = NULLABILITY.get(port.field.effective_nullability)
    if logical.kind is not ProjectResolvedTypeKind.BUILTIN or nullable is None:
        return None, ("PIE-B1004", "join_port_logical_type_evidence_missing")
    return resolved_port_realization(
        logical.name, nullable, read.realization, outer=outer, proved=proved
    )


def resolved_port_realization(tag, nullable, carrier, *, outer, proved=False):
    """The original pre-match/output physical NULL law over resolved inputs."""
    if carrier.tag != tag:
        return None, ("PIE-B1002", "join_port_logical_type_drift")
    if not outer and nullable != carrier.nullable:
        return None, ("PIE-B1002", "pre_match_port_nullability_drift")
    if outer and nullable is not True and nullable != carrier.nullable:
        if not (nullable is False and carrier.nullable is True and proved):
            return None, ("PIE-B1002", "join_output_nullability_drift")
    return (
        rows.Realization(
            carrier.tag,
            carrier.storage,
            nullable,
            carrier.domain,
            carrier.proven_int_range,
        ),
        None,
    )


def full_admissible(join, equalities, predicate, family: str):
    """Check the published restricted FULL domain; other inputs are non-support."""
    if family != "postgres":
        return ("PIE-B1003", "mysql_full_join_approved_non_support")
    leaves = []
    for item in equalities:
        leaves.append((item.left.realization, item.right.realization))
    problem = _condition_equalities(predicate, leaves)
    if problem is not None:
        return problem
    if not leaves:
        return ("PIE-B1003", "full_join_requires_cross_input_equality")
    for left, right in leaves:
        # E6: PostgreSQL's float8 `=` is merge- and hash-joinable and matches
        # -0.0 with 0.0, the Float equality law.
        if all(
            rows.float_carrier(side, family, distribution=True)
            for side in (left, right)
        ):
            continue
        if (
            left.tag != "Int"
            or right.tag != "Int"
            or left.storage.get("kind") not in FULL_STORAGE
            or left.storage != right.storage
        ):
            return ("PIE-B1003", "full_join_equality_outside_reviewed_int_domain")
    return None


def _condition_equalities(predicate, leaves):
    """Collect the ordered AND tree of direct cross-input builtin equalities."""
    if predicate is None:
        return None
    if type(predicate) is not rows.SQLOperation:
        return ("PIE-B1003", "full_join_condition_not_an_equality_tree")
    if predicate.kind == "logical":
        if predicate.original.expression.operator != "and":
            return ("PIE-B1003", "full_join_condition_uses_or")
        for operand in predicate.operands:
            problem = _condition_equalities(operand, leaves)
            if problem is not None:
                return problem
        return None
    if predicate.kind != "comparison" or (
        predicate.original.expression.operator != "=="
    ):
        return ("PIE-B1003", "full_join_condition_not_an_equality")
    left, right = predicate.operands
    if type(left) is not rows.SQLStageReference or (
        type(right) is not rows.SQLStageReference
    ):
        return ("PIE-B1003", "full_join_equality_operand_not_a_direct_field")
    if left.scope is right.scope:
        return ("PIE-B1003", "full_join_equality_within_one_input")
    leaves.append((left.realization, right.realization))
    return None


def join_rule(kind: AuthoredJoinKind) -> str:
    if kind in MEMBERSHIP:
        return "R11"
    if kind is AuthoredJoinKind.FULL:
        return "R09"
    if kind in {AuthoredJoinKind.LEFT, AuthoredJoinKind.RIGHT}:
        return "R08"
    return "R07"


def demand_rule(plan, entry) -> str | None:
    """Rule attribution for the retained JOIN demand families."""
    family = entry.family.value
    if family in {"join_rows", "match_input", "match_field", "output_field"}:
        return "R07"
    if family == "relationship_equality":
        return "R07"
    if family == "post_match_scope":
        return "R08"
    if family in {"single_match", "proof_context"}:
        return "R07"
    return None


@dataclass(frozen=True, slots=True, eq=False)
class CompiledJoinSubject:
    ref: Any
    kind: AuthoredJoinKind
    on: Any


@dataclass(frozen=True, slots=True, eq=False)
class CompiledJoinPart:
    ref: Any


def build_compiled_unit(plan, record, images, predicate):
    """Construct the original binary JOIN carriers from resolved input images."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import Address, CompiledError
    from pietto._project.project_sql_emission_ast import SQLSymbol
    from pietto._project import project_sql_emission_nested as collecting
    from pietto._project import project_sql_emission_unnest as unnesting

    records, refs = plan.ir.completed.root.records, plan.references
    facts = {f.address: f for f in plan.ir.completed.facts}
    name, labels, _aliases, _final, index = record.get("layout")
    inputs = []
    for ordinal, (address, (producer, source, symbol, columns, use)) in enumerate(
        zip(record.get("inputs"), images, strict=True)
    ):
        inputs.append(
            JoinInput(
                CompiledJoinPart(refs[address]),
                ordinal,
                use,
                producer,
                symbol,
                columns,
                tuple(p.input_port.ref for p in use.bindings),
                source,
            )
        )
    if len(inputs) != 2:
        raise CompiledError("COMPILED_JOIN_ARITY")
    by_use = dict(zip(record.get("inputs"), inputs, strict=True))

    def read(address):
        item = records[address]
        port = records[item.get("port")]
        source = by_use[item.get("use")]
        return (
            source,
            source.columns[port.get("ordinal")],
            source.use.bindings[port.get("ordinal")].input_port,
        )

    equalities = []
    for address in record.get("equalities"):
        item = records[address]
        left, left_column, left_port = read(item.get("left"))
        right, right_column, right_port = read(item.get("right"))
        if left_column.realization.tag != right_column.realization.tag:
            raise CompiledError("COMPILED_JOIN_EQUALITY_TYPE")
        equalities.append(
            JoinEquality(
                CompiledJoinPart(refs[address]),
                left_column,
                right_column,
                left_port.ref,
                right_port.ref,
                left.symbol,
                right.symbol,
            )
        )
    kind = AuthoredJoinKind(record.get("kind"))
    subject = CompiledJoinSubject(
        refs[record.address],
        kind,
        None if record.get("predicate") is None else refs[record.get("predicate")],
    )
    if (kind is AuthoredJoinKind.CROSS) != (not equalities and predicate is None):
        raise CompiledError("COMPILED_JOIN_CONDITION")
    if predicate is not None:
        physical = rows.realization_of(
            predicate, records[Address("target", 0)].get("family")
        )
        if physical.tag != "Bool" or physical.domain.get("kind") != "bool01":
            raise CompiledError("COMPILED_JOIN_PREDICATE")
    if (
        kind is AuthoredJoinKind.FULL
        and full_admissible(
            subject, equalities, predicate, records[Address("target", 0)].get("family")
        )
        is not None
    ):
        raise CompiledError("COMPILED_JOIN_FULL_DOMAIN")
    rejected = null_rejected_ports(subject, equalities, predicate)
    columns = []
    for position, address in enumerate(record.get("outputs")):
        port = plan.ports[address]
        value = records[records[address].get("source")]
        if value.address.kind == "port":
            pairs = tuple(
                (source, i, binding)
                for source in (
                    inputs[:1]
                    if kind in {AuthoredJoinKind.SEMI, AuthoredJoinKind.ANTI}
                    else inputs
                )
                for i, binding in enumerate(source.use.bindings)
            )
            if (
                not 0 <= position < len(pairs)
                or pairs[position][2].canonical.ref is not refs[value.address]
            ):
                raise CompiledError("COMPILED_JOIN_COLUMN")
            source, at, _binding = pairs[position]
            actual = source.columns[at]
            if type(actual) is not unnesting.NestedRead:
                raise CompiledError("COMPILED_UNNEST_READ")
            columns.append(unnesting.WithheldPort(position, port, actual))
            continue
        source, actual, match = read(value.get("input"))
        if type(actual) is unnesting.NestedRead:
            columns.append(
                collecting.carry_group(
                    actual, export=port, position=position, final=False, terminal=port
                )
            )
            continue
        fact = facts[address]
        expected, problem = resolved_port_realization(
            fact.value_type.resolved_type.name,
            rows.NULLABILITY[fact.value_type.nullability],
            actual.realization,
            outer=True,
            proved=match.ref in rejected,
        )
        if (
            expected is None
            or problem is not None
            or (expected.tag, expected.storage, expected.nullable, expected.domain)
            != (
                fact.realization.tag,
                fact.realization.storage,
                fact.realization.nullable,
                fact.realization.domain,
            )
        ):
            raise CompiledError("COMPILED_JOIN_REALIZATION")
        terminal = replace(
            actual,
            position=position,
            name=port.identity.name,
            terminal=port.ref,
            realization=fact.realization,
            scope=None,
        )
        columns.append(
            JoinColumn(
                position,
                port,
                match,
                port.identity.name,
                SQLSymbol(position, port.ref, port.identity.name),
                terminal,
                source.symbol,
                actual,
            )
        )
    return JoinBody(
        subject,
        index,
        (inputs[0], inputs[1]),
        tuple(equalities),
        predicate,
        tuple(columns),
        SQLSymbol(index, subject.ref, name),
        tuple(
            SQLSymbol(i, c.port.ref, label)
            for i, (c, label) in enumerate(
                zip(
                    (c for c in columns if type(c) is not unnesting.WithheldPort),
                    labels,
                    strict=True,
                )
            )
        ),
        MEMBERSHIP.get(kind),
        subject.ref if kind in MEMBERSHIP else None,
    )
