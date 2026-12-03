"""Independent correspondence checks; no construction, rendering or type inference."""

from __future__ import annotations

from pietto._project.project_sql_emission_contract import emission_origin_subjects

from dataclasses import dataclass, replace
import json
import math
import re
from typing import Any

from pietto._project import project_sql_plan as plans
from pietto._project.aggregate_grouped_schema import ProjectComputedGroupKeyFact
from pietto._project.project_joined_aggregation import (
    ProjectJoinedComputedGroupKeyOccurrence,
)
from pietto._project.model import ProjectAggregateCompositionResultFact
from pietto._project.project_query_block_ir import ProjectIRReusedEffectiveOutput
from pietto._project import project_sql_plan_expressions as row
from pietto._project import project_sql_plan_aggregation as plan_aggregation
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from pietto._project.project_sql_plan_requirements import (
    verify_project_sql_requirement_report,
)
from pietto._project.project_sql_plan_source_maps import verify_project_sql_source_map
from pietto._project.project_sql_plan_target_assessment import (
    verify_project_sql_target_assessment,
)
from pietto._project.project_sql_emission_contract import BoundSource, PreparedEmission
from pietto._project.project_sql_emission_scopes import verify_emission_layout
from pietto._project.project_sql_emission_ast import (
    RowBody,
    RowScan,
    RowNamedUse,
    RowStageUse,
    RowJoinUse,
    RowCarryColumn,
    RowValueColumn,
    SQLRowQuery,
    SQLJoinQuery,
    node_premises,
    row_parameter_leaves,
    admitted_row_shape,
    definition_blocks,
    SQLSelect,
    SQLScan,
    SQLColumn,
    SQLLiteralColumn,
    SQLSymbol,
    SQLCTE,
    SQLNamedUse,
    OriginalRequirement,
    GeneratedRequirement,
    projection_chain_shape,
    identifier_valid,
    applicable_premises,
    resource_limits,
    emission_blockers,
)
from pietto._project import project_sql_emission_parameters as parameters
from pietto._project import project_sql_emission_rows as rows
from pietto._project import project_sql_emission_joins as joining
from pietto._project import project_sql_emission_aggregation as grouping
from pietto._project import project_sql_emission_paired as pairing
from pietto._project import project_sql_emission_windows as windowing
from pietto._project import project_sql_emission_results as resulting
from pietto._project import project_sql_emission_nested as nested
from pietto._project import project_sql_emission_unnest as unnesting
from pietto._project import project_sql_emission_sets as setting
from pietto._project import project_sql_emission_values as valuing
from pietto._project import project_sql_plan_windows as plan_windows
from pietto._project import project_sql_plan_nested as plan_nested
from pietto._project import project_sql_emission_ast as ast
from pietto._project.project_sql_plan_joins import ProjectSQLJoinPortKind
from pietto import ast_nodes
from pietto.ast_nodes import (
    TableFunctionRelationDef,
    AuthoredJoinKind,
    BinaryExpr,
    BetweenExpr,
    CallExpr,
    CastExpr,
    ComparisonExpr,
    ConditionalExpr,
    DottedNameExpr,
    IsNullExpr,
    LiteralExpr,
    MembershipExpr,
    NameExpr,
    UnaryExpr,
)
from pietto._project.project_sql_emission_rendering import (
    FLOAT_REMAINDER_BETWEEN,
    FLOAT_REMAINDER_PREFIX,
    FLOAT_REMAINDER_SUFFIX,
    OPERATORS,
    RenderedSQL,
    RenderingEvent,
    operator_token,
)

__all__: tuple[str, ...] = ()

_KNOWN_EXPRESSIONS = frozenset(
    {
        ast_nodes.LiteralExpr,
        ast_nodes.ParameterRefExpr,
        ast_nodes.NameExpr,
        ast_nodes.DottedNameExpr,
        ast_nodes.CallExpr,
        ast_nodes.UnaryExpr,
        ast_nodes.ConditionalExpr,
        ast_nodes.MembershipExpr,
        ast_nodes.CastExpr,
        ast_nodes.BinaryExpr,
        ast_nodes.ComparisonExpr,
        ast_nodes.BetweenExpr,
        ast_nodes.IsNullExpr,
        ast_nodes.WindowExpr,
        ast_nodes.RelationExistsExpr,
        ast_nodes.RelationScalarExpr,
        ast_nodes.RelationMembershipExpr,
    }
)


def _same(actual, expected):
    return (
        type(actual) is tuple
        and len(actual) == len(expected)
        and all(a is b for a, b in zip(actual, expected, strict=True))
    )


def prepared_current(request):
    if type(request) is not PreparedEmission:
        return False
    names = (
        "verification",
        "accepted_bytes",
        "normalized_bytes",
        "family",
        "release",
        "sources",
        "premises",
        "target_request",
        "report",
        "source_map",
        "assessment",
        "layout",
        "input_blockers",
    )
    if not _same(tuple(getattr(request, n) for n in names), request._accepted):
        return False
    checked = request.verification
    if (
        type(checked.plan) is not plans.ProjectSQLPlan
        or not verify_project_sql_plan(
            checked.plan,
            checked.completed,
            checked.analysis_bundle,
            checked.selected_owner,
            literal_policy=checked.literal_policy,
            envelope=checked.envelope,
        ).verified
    ):
        return False
    if (
        not verify_project_sql_requirement_report(
            request.report.report, checked
        ).verified
        or request.report.source_verification is not checked
    ):
        return False
    if (
        not verify_project_sql_source_map(
            request.source_map.source_map, checked
        ).verified
        or request.source_map.source_verification is not checked
    ):
        return False
    if (
        not verify_project_sql_target_assessment(
            request.assessment.assessment, checked, request.target_request
        ).verified
        or request.assessment.source_verification is not checked
    ):
        return False
    if not verify_emission_layout(request.layout, checked):
        return False
    # Binding was done once. Check retained occurrence/ordinal correspondence,
    # without running a selector resolver or the construction-time Decimal rule.
    document = json.loads(request.normalized_bytes)
    if len(document["sources"]) != len(request.sources):
        return False
    for source, description in zip(request.sources, document["sources"], strict=True):
        if (
            source.selector
            != json.dumps(
                description["selector"],
                ensure_ascii=False,
                sort_keys=True,
                separators=(",", ":"),
            ).encode()
            or (source.namespace, source.name)
            != (description["relation"]["namespace"], description["relation"]["name"])
            or len(source.fields) != len(description["fields"])
        ):
            return False
        entries = checked.analysis_bundle.root.find_owner(source.owner)
        if (
            len(entries) != 1
            or type(entries[0]) is not ProjectIRReusedEffectiveOutput
            or not any(
                source.owner is owner for owner in checked.analysis_bundle.root.owners
            )
        ):
            return False
        fields = entries[0].active_properties.relational.fields
        for field, field_description in zip(
            source.fields, description["fields"], strict=True
        ):
            if (field.ordinal, field.name, field.column) != (
                field_description["ordinal"],
                field_description["name"],
                field_description["column"],
            ) or json.loads(field.representation) != field_description[
                "representation"
            ]:
                return False
            if (
                type(field.ordinal) is not int
                or not 0 <= field.ordinal < len(fields)
                or field.field is not fields[field.ordinal]
                or field.name != field.field.evidence.name
            ):
                return False
            if field.resolution is not None:
                types = checked.completed.semantic_result.module_type_source_resolutions
                if types is None or not any(
                    field.resolution is value
                    for env in types.environments
                    for value in env.type_resolutions
                ):
                    return False
            if field.decimal is not None:
                # This is correspondence to the retained checked argument values,
                # not creation/validation of a Pietto Decimal semantic fact.
                expression = field.decimal_expression
                if (
                    expression is None
                    or len(expression.arguments) != 2
                    or tuple(
                        getattr(a.value, "value", None) for a in expression.arguments
                    )
                    != (field.decimal.precision, field.decimal.scale)
                ):
                    return False
    return True


def _structural_blockers(request, guarded):
    if guarded is None:
        return emission_blockers(request)
    from pietto._project.project_guard_preparation import structural_blockers

    return structural_blockers(guarded, request)


def verify_sql_ast(request, ast, *, _guarded=None):
    try:
        if (
            not prepared_current(request)
            or type(ast) is not SQLSelect
            or ast.request is not request
        ):
            return False
        plan = request.plan
        if not projection_chain_shape(plan) or _structural_blockers(request, _guarded):
            return False
        sources = {s.ref: s for s in plan.sources}
        definitions = tuple(
            d for d in request.layout.definitions if d.original.ref not in sources
        )
        if (
            type(ast.ctes) is not tuple
            or len(ast.ctes) != len(definitions) - 1
            or ast.definition is not definitions[-1]
            or definitions[-1].original.entry.owner is not plan.scope.selected_owner
        ):
            return False
        available = {}
        provenance = {}
        expressions_seen = []
        symbols = []
        nodes = []
        bodies = (*[cte.body for cte in ast.ctes], ast)
        for index, (definition, body) in enumerate(
            zip(definitions, bodies, strict=True)
        ):
            final = body is ast
            if (
                type(body) is not SQLSelect
                or body.request is not request
                or body.definition is not definition
                or (not final and body.ctes != ())
            ):
                return False
            matches = tuple(u for u in request.layout.uses if u.consumer is definition)
            if len(matches) != 1:
                return False
            binding = matches[0]
            use = binding.original
            scan = body.scan
            if use.producer in sources:
                if (
                    type(scan) is not SQLScan
                    or scan.source is not sources[use.producer]
                    or not any(scan.realization is s for s in request.sources)
                    or scan.realization.owner is not scan.source.source.owner
                ):
                    return False
            elif type(scan) is not SQLNamedUse or scan.cte is not available.get(
                use.producer
            ):
                return False
            if (
                scan.use is not use
                or scan.binding is not binding
                or type(scan.symbol) is not SQLSymbol
                or type(scan.symbol.position) is not int
                or scan.symbol.position != 0
                or scan.symbol.binding is not use.ref
                or scan.symbol.name != f"s{use.ref.position}"
            ):
                return False
            symbols.append(scan.symbol)
            nodes.extend((body, scan))
            blocks = tuple(
                b for b in plan.blocks if b.definition is definition.original.ref
            )
            if len(blocks) != 1:
                return False
            projections = tuple(p for p in plan.projections if p.block is blocks[0].ref)
            exports = definition.original.exports
            if (
                type(body.columns) is not tuple
                or len(body.columns) != len(exports)
                or len(projections) != len(exports)
            ):
                return False
            for position, (column, projection, export) in enumerate(
                zip(body.columns, projections, exports, strict=True)
            ):
                if (
                    type(column) not in {SQLColumn, SQLLiteralColumn}
                    or type(column.ordinal) is not int
                    or column.ordinal != position
                    or column.scan is not scan
                    or column.projection is not projection
                    or column.export is not export
                    or column.label
                    != (export.identity.name if final else f"c{position}")
                ):
                    return False
                expression = plan.expressions[projection.expression.position]
                if (
                    expression.ref is not projection.expression
                    or projection.export is not export.ref
                    or projection.input_use is not use.ref
                ):
                    return False
                if type(column) is SQLLiteralColumn and column.value is not None:
                    origin = column.origin
                    if (
                        type(origin) is not parameters.LiteralOrigin
                        or origin.value is not column.value
                        or origin.export is not export
                        or origin.terminal is not definition.terminals[position]
                        or projection.source_port is not None
                        or projection.input_port is not None
                        or column.producer is not None
                        or column.symbol.binding is not export.ref
                        or column.symbol.name != column.label
                        or not _verify_value(
                            request, column.value, expression, expressions_seen, nodes
                        )
                    ):
                        return False
                    if not _literal_ports(origin, (export,)):
                        return False
                    if (
                        type(column.symbol) is not SQLSymbol
                        or type(column.symbol.position) is not int
                        or column.symbol.position != position + 1
                        or not identifier_valid(
                            column.label, request.family, label=final
                        )
                    ):
                        return False
                    symbols.append(column.symbol)
                    nodes.extend((column, origin))
                    provenance[export.ref] = origin
                    continue
                pairs = tuple(
                    (i, b)
                    for i, b in enumerate(binding.bindings)
                    if b.input_port.ref is projection.input_port
                )
                if len(pairs) != 1:
                    return False
                input_position, link = pairs[0]
                if (
                    column.producer is not link
                    or (
                        type(column) is SQLColumn
                        and column.input_port is not link.input_port
                    )
                    or projection.source_port is not link.canonical.ref
                    or projection.export is not export.ref
                    or projection.input_use is not use.ref
                ):
                    return False
                if type(expression) is not row.ProjectSQLReference:
                    return False
                expressions_seen.append(expression)
                if type(column) is SQLLiteralColumn:
                    if (
                        type(scan) is not SQLNamedUse
                        or column.value is not None
                        or column.origin is not provenance.get(link.canonical.ref)
                        or not _literal_ports(
                            column.origin, (link.canonical, link.input_port, export)
                        )
                    ):
                        return False
                    name = scan.cte.columns[input_position].name
                    symbol = column.symbol
                    if (
                        type(symbol) is not SQLSymbol
                        or type(symbol.position) is not int
                        or symbol.position != position + 1
                        or symbol.binding is not link.input_port.ref
                        or symbol.name != name
                        or not identifier_valid(name, request.family)
                        or not identifier_valid(
                            column.label, request.family, label=final
                        )
                    ):
                        return False
                    symbols.append(symbol)
                    nodes.append(column)
                    provenance[export.ref] = column.origin
                    continue
                assert isinstance(column, SQLColumn)
                if type(scan) is SQLScan:
                    physical = link.canonical
                    fields = tuple(
                        f for f in scan.realization.fields if f.field is physical.field
                    )
                    if len(fields) != 1 or not any(
                        physical is p for p in plan.source_ports
                    ):
                        return False
                    field, origin = fields[0], scan
                    name = field.column
                else:
                    if type(scan) is not SQLNamedUse:
                        return False
                    physical, field, origin = provenance[link.canonical.ref]
                    name = scan.cte.columns[input_position].name
                    if (
                        scan.cte.columns[input_position].binding
                        is not link.terminal.ref
                    ):
                        return False
                if (
                    column.source_port is not physical
                    or column.source_field is not field
                    or column.origin is not origin
                ):
                    return False
                for port in (link.canonical, link.input_port, export):
                    logical, original_type = (
                        port.field.evidence.resolved_type,
                        field.field.evidence.resolved_type,
                    )
                    if (
                        logical.kind is not original_type.kind
                        or logical.name != original_type.name
                        or port.field.effective_nullability
                        is not field.field.effective_nullability
                    ):
                        return False
                expressions = tuple(
                    e for e in plan.expressions if e.ref is projection.expression
                )
                if (
                    len(expressions) != 1
                    or type(expressions[0]) is not row.ProjectSQLReference
                ):
                    return False
                symbol = column.symbol
                if (
                    type(symbol) is not SQLSymbol
                    or type(symbol.position) is not int
                    or symbol.position != position + 1
                    or symbol.binding is not link.input_port.ref
                    or symbol.name != name
                    or not identifier_valid(name, request.family)
                    or not identifier_valid(column.label, request.family, label=final)
                ):
                    return False
                symbols.append(symbol)
                nodes.append(column)
                provenance[export.ref] = (physical, field, origin)
            if not final:
                cte = ast.ctes[index]
                if (
                    type(cte) is not SQLCTE
                    or cte.definition is not definition
                    or type(cte.symbol) is not SQLSymbol
                    or type(cte.symbol.position) is not int
                    or cte.symbol.position != index
                    or cte.symbol.binding is not definition.original.ref
                    or cte.symbol.name != f"p{index}"
                    or type(cte.columns) is not tuple
                    or len(cte.columns) != len(exports)
                ):
                    return False
                for i, (symbol, terminal) in enumerate(
                    zip(cte.columns, definition.terminals, strict=True)
                ):
                    if (
                        type(symbol) is not SQLSymbol
                        or type(symbol.position) is not int
                        or symbol.position != i
                        or symbol.binding is not terminal.ref
                        or symbol.name != f"c{i}"
                    ):
                        return False
                symbols.extend((cte.symbol, *cte.columns))
                nodes.append(cte)
                available[definition.original.ref] = cte
        if (
            len({id(s) for s in symbols}) != len(symbols)
            or len(nodes) + len(symbols) > resource_limits(request)["nodes"]
        ):
            return False
        if (
            len(expressions_seen) != len(plan.expressions)
            or {id(e) for e in expressions_seen} != {id(e) for e in plan.expressions}
            or request.verification.envelope is not plan.fixed_envelope
            or request.verification.literal_policy is not plan.literal_policy
        ):
            return False
        return True
    except (AttributeError, TypeError, ValueError, IndexError, KeyError):
        return False


def _literal_ports(origin, ports):
    tag = parameters.tag_of(origin.value.original)
    return all(
        port.field.evidence.resolved_type.kind.value == "builtin"
        and port.field.evidence.resolved_type.name == tag
        and port.field.effective_nullability.value == "non_null"
        for port in ports
    )


def _active_specialized_literal(plan, layout, literal) -> bool:
    """Read actual post-aggregate/window filter uses, not retained fact maps."""
    definitions = {definition.original.ref for definition in layout.definitions}
    blocks = {block.ref for block in plan.blocks if block.definition in definitions}
    expressions = {expression.ref: expression for expression in plan.expressions}
    children = _operand_children(plan)
    pending = [
        item.predicate
        for item in plan.filters
        if item.site.block in blocks
        and item.site.role.value in {"satisfying", "qualify"}
    ]
    seen = set()
    literals = set()
    while pending:
        reference = pending.pop()
        if reference in seen:
            continue
        seen.add(reference)
        expression = expressions.get(reference)
        if expression is None:
            continue
        literals.add(id(expression.expression))
        pending.extend(children.get(reference, ()))
    return id(literal) in literals


def _verify_value(request, value, original, expressions_seen, nodes):
    """Walk the supplied SQL nodes against original refs; never build expectations."""
    plan = request.plan
    seen = set()
    while type(original) is row.ProjectSQLUnary:
        if (
            type(value) is not parameters.SQLUnary
            or id(value) in seen
            or value.original is not original
            or original.expression.operator not in {"+", "-"}
        ):
            return False
        seen.add(id(value))
        expressions_seen.append(original)
        nodes.append(value)
        original = plan.expressions[original.operand.position]
        if value.original.operand is not original.ref:
            return False
        value = value.operand
    tag = parameters.tag_of(original)
    if parameters.typed_null(original):
        expressions_seen.append(original)
        nodes.append(value)
        return (
            type(value) is parameters.SQLNull
            and value.original is original
            and any(value.site is site for site in plan.literal_sites)
            and value.site.position.expression is original.ref
            and value.site.position.literal is original.expression
            and value.site.disposition.value == "preserved_with_reason"
            and value.site.reason.value == "contextual_typed_null"
        )
    if (
        type(value) is not parameters.SQLAnchor
        or value.original is not original
        or tag is None
        or value.physical_type != parameters.PHYSICAL[request.family].get(tag)
    ):
        return False
    nodes.append(value)
    leaf = value.operand
    if (
        type(leaf)
        not in {parameters.SQLLiteral, parameters.SQLNull, parameters.SQLParameter}
        or leaf.original is not original
        or not any(leaf.site is site for site in plan.literal_sites)
        or leaf.site.position.expression is not original.ref
        or leaf.site.position.literal is not original.expression
        or leaf.site.position.role.value
        not in {
            "select",
            "let",
            "where",
            "on",
            "aggregate_argument",
            "satisfying",
            "qualify",
        }
    ):
        return False
    expressions_seen.append(original)
    nodes.append(leaf)
    if type(leaf) is parameters.SQLNull:
        return (
            type(original) is row.ProjectSQLLiteral
            and parameters.typed_null(original)
            and leaf.site.disposition.value == "preserved_with_reason"
            and leaf.site.reason.value == "contextual_typed_null"
        )
    if type(leaf) is parameters.SQLLiteral:
        # A literal stays a literal under PRESERVE, and under BIND_SAFE only in a
        # specialized position or a retained call argument the extraction rule
        # never admits as a slot.  Re-derive that eligibility from the original
        # role and ancestry, never from the builder's disposition alone.
        return (
            type(original) is row.ProjectSQLLiteral
            and parameters.same_value(leaf.value, original.expression.value)
            and leaf.site.disposition.value == "preserved_with_reason"
            and (
                (
                    leaf.site.reason.value == "preserve_policy"
                    and request.verification.literal_policy.value == "preserve_literals"
                )
                or (
                    leaf.site.reason.value == "specialized_or_structural_context"
                    and request.verification.literal_policy.value
                    == "bind_safe_literals"
                    and (
                        leaf.site.position.role.value
                        not in {"select", "let", "where", "on", "unknown"}
                        or _active_specialized_literal(
                            plan, request.layout, leaf.site.position.literal
                        )
                    )
                )
                or (
                    leaf.site.reason.value == "call_argument_subtree"
                    and request.verification.literal_policy.value
                    == "bind_safe_literals"
                    and leaf.site.position.role.value
                    in {"select", "let", "where", "on", "satisfying", "qualify"}
                    and any(
                        type(parent) is CallExpr
                        for parent, _ in leaf.site.position.ancestry
                    )
                )
            )
        )
    assert isinstance(leaf, parameters.SQLParameter)
    return (
        type(original) is row.ProjectSQLBoundLiteral
        and type(leaf.use) is parameters.NativeUse
        and leaf.use.original is original
        and leaf.use.slot is original.use.slot
        and leaf.use.slot.site is leaf.site
        and leaf.use.physical_type == value.physical_type
        and any(leaf.fixed is fixed for fixed in plan.fixed_envelope.values)
        and leaf.fixed.slot is original.use.slot
        and leaf.fixed.tag is original.use.slot.tag
        and parameters.same_value(leaf.fixed.value, original.expression.value)
        and request.verification.literal_policy.value == "bind_safe_literals"
    )


def verify_sql_bytes(ast, rendered):
    try:
        if (
            type(rendered) is not RenderedSQL
            or rendered.ast is not ast
            or type(rendered.sql) is not bytes
            or type(rendered.events) is not tuple
        ):
            return False
        data = rendered.sql
        data.decode("utf-8")
        if len(data) > resource_limits(ast.request)["sql_bytes"]:
            return False
        events = iter(rendered.events)
        semantic_ranges = []
        offset = 0
        subjects = emission_origin_subjects(ast.request)
        quote = '"' if ast.request.family == "postgres" else "`"

        def take(kind, role, subject, expected, *, identifier=False):
            nonlocal offset
            event = next(events)
            if (
                type(event) is not RenderingEvent
                or event.kind != kind
                or event.role != role
                or event.subject is not subject
                or type(event.start) is not int
                or type(event.end) is not int
                or event.start != offset
                or not event.start < event.end <= len(data)
            ):
                raise ValueError("token range or ownership")
            if not _same(event.origins, getattr(subjects.get(subject), "origins", ())):
                raise ValueError("source map correspondence")
            token = data[event.start : event.end].decode("utf-8")
            if identifier:
                if not token.startswith(quote) or not token.endswith(quote):
                    raise ValueError("quoting")
                inner = token[1:-1]
                i, decoded = 0, []
                while i < len(inner):
                    char = inner[i]
                    if char == quote:
                        if i + 1 >= len(inner) or inner[i + 1] != quote:
                            raise ValueError("undoubled identifier quote")
                        i += 1
                    decoded.append(char)
                    i += 1
                if "".join(decoded) != expected:
                    raise ValueError("identifier binding")
            elif expected is not None and token != expected:
                raise ValueError("SQL token")
            offset = event.end
            return token, event.start, event.end

        plan = ast.request.plan

        def scalar(value):
            nodes = parameters.value_nodes(value)
            opened = []
            for node in nodes[:-1]:
                opened.append((node, offset))
                if type(node) is parameters.SQLUnary:
                    take(
                        "syntax",
                        "unary_open",
                        node.original.ref,
                        "(" + node.original.expression.operator,
                    )
                else:
                    take("syntax", "anchor_open", node.original.ref, "CAST(")
            leaf = nodes[-1]
            tag = parameters.tag_of(leaf.original)
            family = ast.request.family
            if type(leaf) is parameters.SQLParameter:
                take(
                    "parameter",
                    tag,
                    leaf.site.ref,
                    "$" + str(leaf.use.server_index) if family == "postgres" else "?",
                )
            else:
                assert isinstance(leaf, (parameters.SQLLiteral, parameters.SQLNull))
                token, _, _ = take("literal", tag, leaf.site.ref, None)
                if type(leaf) is parameters.SQLNull:
                    if token != "NULL":
                        raise ValueError("typed null token")
                    return
                assert isinstance(leaf, parameters.SQLLiteral)
                if tag == "Bool":
                    if token not in {"TRUE", "FALSE"}:
                        raise ValueError("Boolean literal token")
                    decoded = token == "TRUE"
                elif tag == "Int":
                    if re.fullmatch(r"-?(0|[1-9][0-9]*)", token) is None:
                        raise ValueError("integer literal token")
                    decoded = int(token)
                    if str(decoded) != token:
                        raise ValueError("noncanonical integer literal")
                elif tag == "Float":
                    if family == "postgres":
                        if not token.startswith("'") or not token.endswith("'"):
                            raise ValueError("double input must be a string token")
                        spelling = token[1:-1]
                    else:
                        if "e" not in token:
                            raise ValueError(
                                "double requires approximate numeric spelling"
                            )
                        spelling = token[:-2] if token.endswith("e0") else token
                    decoded = float(spelling)
                    if not math.isfinite(decoded) or repr(decoded) != spelling:
                        raise ValueError("noncanonical binary64 spelling")
                elif family == "postgres":
                    if re.fullmatch(r"E'(?:\\[0-3][0-7]{2})*'", token) is None:
                        raise ValueError("explicit UTF8 string escape")
                    decoded = bytes(
                        int(token[i + 1 : i + 4], 8)
                        for i in range(2, len(token) - 1, 4)
                    ).decode("utf-8")
                else:
                    if re.fullmatch(r"X'(?:[0-9a-f]{2})*'", token) is None:
                        raise ValueError("UTF8 hexadecimal string")
                    decoded = bytes.fromhex(token[2:-1]).decode("utf-8")
                if not parameters.same_value(decoded, leaf.value):
                    raise ValueError("literal payload mismatch")
            for node, start in reversed(opened):
                if type(node) is parameters.SQLUnary:
                    role, close = "unary", ")"
                else:
                    role = "anchor"
                    close = " AS " + parameters.SQL_TYPES[node.physical_type] + ")"
                    if node.physical_type == "pg_text":
                        close += ' COLLATE "C"'
                    elif node.physical_type == "my_utf8mb4_text":
                        close += " COLLATE utf8mb4_0900_bin"
                take("syntax", role + "_close", node.original.ref, close)
                semantic_ranges.append((role, node.original.ref, start, offset))

        def select(body, owner):
            scan = body.scan
            take("syntax", "select", owner, "SELECT ")
            for position, column in enumerate(body.columns):
                if position:
                    take("syntax", "separator", column.projection.ref, ", ")
                if type(column) is SQLLiteralColumn and column.value is not None:
                    scalar(column.value)
                else:
                    if type(column) is SQLLiteralColumn:
                        if column.producer is None:
                            raise ValueError("literal terminal link missing")
                        input_port, port = (
                            column.producer.input_port,
                            column.producer.terminal,
                        )
                    else:
                        assert isinstance(column, SQLColumn)
                        input_port = column.input_port
                        port = (
                            column.source_port
                            if type(scan) is SQLScan
                            else column.producer.terminal
                        )
                    take(
                        "identifier",
                        "column_scope",
                        input_port.ref,
                        scan.symbol.name,
                        identifier=True,
                    )
                    take("syntax", "qualifier", column.projection.ref, ".")
                    take(
                        "identifier",
                        "column",
                        port.ref,
                        column.symbol.name,
                        identifier=True,
                    )
                take("syntax", "alias", column.projection.ref, " AS ")
                take(
                    "identifier",
                    "label",
                    column.export.ref,
                    column.label,
                    identifier=True,
                )
            if type(scan) is SQLScan:
                ref = scan.source.ref
                take("syntax", "from", ref, " FROM ")
                take(
                    "identifier",
                    "namespace",
                    ref,
                    scan.realization.namespace,
                    identifier=True,
                )
                take("syntax", "qualifier", ref, ".")
                take(
                    "identifier",
                    "relation",
                    ref,
                    scan.realization.name,
                    identifier=True,
                )
            else:
                if type(scan) is not SQLNamedUse:
                    raise ValueError("unknown SQL relation")
                ref = scan.cte.definition.original.ref
                take("syntax", "from", ref, " FROM ")
                take(
                    "identifier",
                    "cte_reference",
                    ref,
                    scan.cte.symbol.name,
                    identifier=True,
                )
            take("syntax", "alias", scan.use.ref, " AS ")
            take(
                "identifier",
                "relation_scope",
                scan.use.ref,
                scan.symbol.name,
                identifier=True,
            )

        if ast.ctes:
            take("syntax", "with", plan.scope, "WITH ")
            for i, cte in enumerate(ast.ctes):
                ref = cte.definition.original.ref
                if i:
                    take("syntax", "cte_separator", ref, ", ")
                take("identifier", "cte_name", ref, cte.symbol.name, identifier=True)
                take("syntax", "cte_columns_open", ref, " (")
                for j, symbol in enumerate(cte.columns):
                    if j:
                        take("syntax", "terminal_separator", symbol.binding, ", ")
                    take(
                        "identifier",
                        "terminal_column",
                        symbol.binding,
                        symbol.name,
                        identifier=True,
                    )
                take("syntax", "cte_body_open", ref, ") AS (")
                select(cte.body, ref)
                take("syntax", "cte_body_close", ref, ")")
            take("syntax", "with_body", ast.definition.original.ref, " ")
        select(ast, plan.scope)
        if (
            next(events, None) is not None
            or offset != len(data)
            or type(rendered.expression_ranges) is not tuple
            or len(rendered.expression_ranges) != len(semantic_ranges)
        ):
            return False
        for event, (role, subject, start, end) in zip(
            rendered.expression_ranges, semantic_ranges, strict=True
        ):
            if (
                type(event) is not RenderingEvent
                or event.kind != "expression_range"
                or event.role != role
                or event.subject is not subject
                or type(event.start) is not int
                or type(event.end) is not int
                or (event.start, event.end) != (start, end)
                or not _same(
                    event.origins, getattr(subjects.get(subject), "origins", ())
                )
            ):
                return False
        return True
    except (
        AttributeError,
        TypeError,
        ValueError,
        IndexError,
        KeyError,
        StopIteration,
        UnicodeError,
    ):
        return False


def verify_requirements(request, ast, original, generated):
    plan = request.plan
    entries = request.report.report.entries
    if (
        type(original) is not tuple
        or len(original) != len(plan.demands)
        or len(entries) != len(plan.demands)
    ):
        return False
    for item, entry, demand in zip(original, entries, plan.demands, strict=True):
        rule = (
            "R04"
            if entry.family.value == "fixed_literal_transport"
            or (
                entry.family.value == "expression"
                and type(plan.expressions[entry.subject.position])
                is not row.ProjectSQLReference
            )
            else "R03"
            if ast.ctes and entry.family.value == "scope"
            else "R01"
            if entry.family.value in {"source_realization", "expression", "scope"}
            else "R02"
        )
        if (
            type(item) is not OriginalRequirement
            or item.entry is not entry
            or entry.demand is not demand
            or item.rule != rule
        ):
            return False
    if type(generated) is not tuple:
        return False
    # The denominator comes from every actual definition/header/reference/body,
    # not from the supplied requirement list or a construction success tag.
    expected = []
    naming = tuple(
        p
        for p in request.premises
        if p.key == "identifier_case" and p.scope == "statement"
    )
    for cte in ast.ctes:
        expected.append(("cte_definition", cte.definition.original.ref, "R03", naming))
        for column in cte.columns:
            expected.append(("terminal_column", column.binding, "R03", naming))
    for body in (*[cte.body for cte in ast.ctes], ast):
        scan = body.scan
        if type(scan) is SQLScan:
            expected.append(
                (
                    "qualified_scan",
                    scan,
                    "R01",
                    applicable_premises(request, scan.realization.owner),
                )
            )
            for field in scan.realization.fields:
                expected.append(
                    (
                        "source_representation",
                        field,
                        "R02",
                        applicable_premises(request, scan.realization.owner, field),
                    )
                )
        else:
            expected.append(("named_use", scan.use.ref, "R03", naming))
            for symbol in scan.cte.columns:
                expected.append(("immediate_terminal", symbol.binding, "R03", naming))
        for column in body.columns:
            if type(column) is SQLLiteralColumn:
                expected.append(("value_projection", column.projection.ref, "R04", ()))
                if column.value is not None:
                    for node in parameters.value_nodes(column.value):
                        kind = (
                            "unary"
                            if type(node) is parameters.SQLUnary
                            else "type_anchor"
                            if type(node) is parameters.SQLAnchor
                            else "parameter"
                            if type(node) is parameters.SQLParameter
                            else "literal"
                        )
                        keys = {"operator_environment"}
                        if parameters.tag_of(node.original) == "Text":
                            keys.add("client_encoding")
                        if kind == "parameter":
                            keys.add("parameter_protocol")
                        used = tuple(
                            p
                            for p in request.premises
                            if p.scope == "statement" and p.key in keys
                        )
                        expected.append((kind, node.original.ref, "R04", used))
                continue
            expected.append(
                (
                    "field_projection",
                    column,
                    "R02",
                    applicable_premises(
                        request, column.origin.realization.owner, column.source_field
                    ),
                )
            )
        expected.append(("read_only_select_bytes", body, "R23", ()))
    if ast.ctes:
        expected.append(("nonrecursive_with_bytes", ast, "R23", ()))
    if len(expected) != len(generated):
        return False
    for requirement, (kind, subject, rule, premises) in zip(
        generated, expected, strict=True
    ):
        if (
            type(requirement) is not GeneratedRequirement
            or requirement.subject is not subject
            or (requirement.kind, requirement.rule) != (kind, rule)
            or not _same(requirement.premises, premises)
            or requirement.evidence != ()
        ):
            return False
    return True


@dataclass(frozen=True, slots=True)
class EmissionVerification:
    issues: tuple[str, ...]

    @property
    def verified(self):
        return not self.issues


def verify_project_sql_emission(artifact, request):
    # This legacy result never turns pending guard work into VERIFIED authority.
    return EmissionVerification(_verify_emission_structure(artifact, request))


def _verify_emission_structure(artifact, request, *, guarded=None):
    from pietto._project.project_sql_emission_contract import CompiledPreparedEmission

    if type(request) is CompiledPreparedEmission:
        from pietto._project.project_compiled_verification import (
            verify_compiled_emission,
        )
        from pietto._project.project_compiled_schema import CompiledError

        try:
            return verify_compiled_emission(artifact, request)
        except (
            CompiledError,
            ValueError,
            TypeError,
            AttributeError,
            KeyError,
            IndexError,
        ):
            return ("compiled_artifact_correspondence",)

    from pietto._project.project_sql_emission import EmissionArtifact

    from pietto._project.project_guard_preparation import GuardedArtifact

    accepted = type(artifact) is EmissionArtifact or (
        type(artifact) is GuardedArtifact
        and guarded is artifact.guard_scope
        and guarded is not None
    )
    issues = []
    try:
        rows_query = accepted and (type(artifact.ast) in {SQLRowQuery, SQLJoinQuery})
        if (
            not accepted
            or artifact.request is not request
            or not (
                verify_row_query(request, artifact.ast, _guarded=guarded)
                if rows_query
                else verify_sql_ast(request, artifact.ast, _guarded=guarded)
            )
        ):
            issues.append("plan_ast_correspondence")
        if not (
            verify_row_bytes(artifact.ast, artifact.rendered)
            if rows_query
            else verify_sql_bytes(artifact.ast, artifact.rendered)
        ):
            issues.append("sql_bytes_or_ranges")
        if not (
            verify_row_requirements(
                request,
                artifact.ast,
                artifact.original_requirements,
                artifact.generated_requirements,
            )
            if rows_query
            else verify_requirements(
                request,
                artifact.ast,
                artifact.original_requirements,
                artifact.generated_requirements,
            )
        ):
            issues.append("requirement_denominators")
        if not (
            verify_row_parameters(artifact)
            if rows_query
            else verify_parameters(artifact)
        ):
            issues.append("fixed_value_or_parameter_correspondence")
        # Accepted bytes are retained, not reopened; semantic target changes
        # invalidate this product even when a query's spelling is unchanged.
        document = json.loads(request.normalized_bytes)
        if document["target"] != {"family": request.family, "release": request.release}:
            issues.append("target_input_binding")
    except (AttributeError, TypeError, ValueError, IndexError, KeyError):
        issues.append("artifact_structure")
    return tuple(issues)


def verify_parameters(artifact):
    plan, ast = artifact.request.plan, artifact.ast
    if not _same(artifact.fixed_values, plan.fixed_envelope.values):
        return False
    leaves = [
        node
        for body in (*[cte.body for cte in ast.ctes], ast)
        for column in body.columns
        if type(column) is SQLLiteralColumn and column.value is not None
        for node in parameters.value_nodes(column.value)
        if type(node) is parameters.SQLParameter
    ]
    tokens = [event for event in artifact.rendered.events if event.kind == "parameter"]
    if (
        type(artifact.parameter_uses) is not tuple
        or len(artifact.parameter_uses) != len(leaves)
        or len(tokens) != len(leaves)
        or len(leaves) > resource_limits(artifact.request)["parameters"]
    ):
        return False
    seen = {}
    for ordinal, (use, leaf, token) in enumerate(
        zip(artifact.parameter_uses, leaves, tokens, strict=True)
    ):
        slot = leaf.original.use.slot
        if slot not in seen:
            seen[slot] = (len(seen) + 1, use.physical_type)
        index, physical = seen[slot]
        if (
            type(use) is not parameters.NativeUse
            or use is not leaf.use
            or use.original is not leaf.original
            or use.slot is not slot
            or type(use.ordinal) is not int
            or use.ordinal != ordinal
            or type(use.server_index) is not int
            or use.server_index
            != (ordinal + 1 if artifact.request.family == "mysql" else index)
            or use.physical_type != physical
            or token.subject is not leaf.site.ref
        ):
            return False
    return len(seen) == len(plan.literal_slots) and all(
        slot in seen for slot in plan.literal_slots
    )


def _operand_children(plan):
    """Independent child order from the retained operand links, not node fields."""
    children: dict[object, list[tuple[int, object]]] = {}
    for operand in plan.operands:
        children.setdefault(operand.parent, []).append(
            (operand.position, operand.child)
        )
    result = {}
    for parent, items in children.items():
        ordered = sorted(items)
        if [position for position, _ in ordered] != list(range(len(ordered))):
            raise ValueError("operand positions")
        result[parent] = tuple(child for _, child in ordered)
    return result


def _decimal_operand_origin(value, family):
    """Independently recover the E9 source class from the retained value tree."""

    realization = rows.realization_of(value, family)
    if realization.tag == "Decimal":
        if type(value) is rows.SQLParameterRead:
            return "decimal_parameter"
        if (
            type(value) is rows.SQLStageReference
            and value.column.field is not None
            and value.column.source_port is not None
            or family == "postgres"
            and type(value) in {rows.SQLStageReference, rows.SQLOperation}
            and rows._decimal_parameters(family, realization) is not None
        ):
            return "decimal"
        return None
    if realization.tag != "Int":
        return None
    static = rows._static_literal_value(value)
    if static is not None and static[0] == "Int" and type(static[1]) is int:
        return "int_literal"
    if type(value) is rows.SQLParameterRead:
        return "int_parameter"
    if (
        type(value) is rows.SQLStageReference
        and value.column.field is not None
        and value.column.source_port is not None
        or family == "postgres"
        and type(value) in {rows.SQLStageReference, rows.SQLOperation}
        and rows.proven_int_bounds(realization) is not None
    ):
        return "int"
    return None


def _float_literal_value(value):
    try:
        nodes = parameters.value_nodes(value)
        leaf = nodes[-1]
        if (
            type(leaf) not in {parameters.SQLLiteral, parameters.SQLParameter}
            or parameters.tag_of(leaf.original) != "Float"
        ):
            return None
        result = parameters.result_value(value)
    except (AttributeError, IndexError, TypeError, ValueError):
        return None
    return result if type(result) is float and math.isfinite(result) else None


def _row_realization(request, expression, operands, operand_values):
    """Read original logical evidence, then independently check the resolved law.

    A MySQL Float comparison of two row reads takes its cell from the plan,
    by the function emission calls (rows.mysql_float_cell)."""
    kind = {
        row.ProjectSQLIsNull: "null_test",
        row.ProjectSQLComparison: "comparison",
        row.ProjectSQLBetween: "between",
        row.ProjectSQLUnary: "unary",
        row.ProjectSQLBinary: "binary",
        row.ProjectSQLConditional: "conditional",
        row.ProjectSQLMembership: "membership",
        row.ProjectSQLCast: "cast",
        row.ProjectSQLScalarCall: "scalar_call",
        plan_aggregation.ProjectSQLAggregateArgumentCall: "scalar_call",
    }.get(type(expression))
    if kind is None:
        raise ValueError("logical expression kind")
    tag, nullable = rows.value_tag(expression), rows.value_nullable(expression)
    if tag is None or nullable is None:
        raise ValueError("logical type evidence")
    operator = (
        None
        if kind
        in {"null_test", "between", "scalar_call", "conditional", "membership", "cast"}
        else expression.expression.operator
    )
    rows_both_sides = all(_reads_row(value) for value in operand_values)
    float_cell = (
        rows.mysql_float_cell(request, expression)
        if request.family == "mysql"
        and rows_both_sides
        and (
            operator in {"==", "!="}
            or kind == "scalar_call"
            and expression.callee_symbol.name == "same_value"
        )
        else None
    )
    if kind == "scalar_call":
        result, problem = rows.resolved_scalar_call_realization(
            request.family,
            expression.callee_symbol,
            tag,
            nullable,
            operands,
            static_values=tuple(
                rows._static_literal_value(value) for value in operand_values
            ),
            rows_both_sides=rows_both_sides,
            float_cell=float_cell,
            cell=rows.mysql_scalar_cell(request.plan, expression, operand_values)
            if request.family == "mysql"
            else None,
            # S01: emission's blockers, which verification re-derives first,
            # leave a MySQL target-checked `abs` only in its cell.
            mysql_checked=request.family == "mysql",
        )
        if result is None:
            raise ValueError(problem)
        return result
    if kind == "conditional":
        result, problem = rows.resolved_conditional_realization(
            request.family, tag, nullable, operands
        )
        if result is None:
            raise ValueError(problem)
        return result
    if kind == "membership":
        result, problem = rows.resolved_membership_realization(
            request.family,
            tag,
            nullable,
            operands,
            row_option_pair=_reads_row(operand_values[0])
            and any(_reads_row(value) for value in operand_values[1:]),
        )
        if result is None:
            raise ValueError(problem)
        return result
    if kind == "cast":
        result, problem = rows.resolved_cast_realization(
            request.family, tag, nullable, operands[0]
        )
        if result is None:
            raise ValueError(problem)
        return result
    if kind == "unary" and expression.expression.operator == "not":
        if (
            tag != "Bool"
            or len(operands) != 1
            or operands[0].tag != "Bool"
            or operands[0].domain.get("kind") != "bool01"
        ):
            raise ValueError("unary not domain")
        return rows.Realization(
            "Bool",
            {"kind": rows.BOOL_RESULT[request.family]},
            nullable,
            {"kind": "bool01"},
        )
    if kind == "comparison":
        if operator in {"like", "not like"}:
            result, problem = rows.resolved_like_realization(
                request.family, tag, nullable, operands[0], operands[1]
            )
        else:
            result, problem = rows.resolved_comparison_realization(
                request.family,
                tag,
                nullable,
                operands[0],
                operands[1],
                operator,
                rows_both_sides=rows_both_sides,
                float_cell=float_cell,
            )
        if result is None:
            raise ValueError(problem)
        return result
    float_values = tuple(_float_literal_value(value) for value in operand_values)
    return resolved_row_realization(
        request.family,
        kind,
        operator,
        tag,
        nullable,
        operands,
        direct_decimal_sources=(
            kind == "binary"
            and all(
                _decimal_operand_origin(value, request.family) == "decimal"
                for value in operand_values
            )
        ),
        decimal_operand_origins=(
            tuple(
                _decimal_operand_origin(value, request.family)
                for value in operand_values
            )
            if kind == "binary" and len(operand_values) == 2
            else None
        ),
        float_values=(
            None if any(value is None for value in float_values) else float_values
        ),
        # S01: emission's blockers, which verification re-derives first, leave
        # a MySQL target-checked sign or arithmetic only in its cell.
        mysql_checked=request.family == "mysql" and kind in {"unary", "binary"},
        # S15 and R08: and a MySQL `%` or Int `/` only in its cell.
        mysql_remainder=request.family == "mysql" and kind == "binary",
        mysql_division=request.family == "mysql" and kind == "binary",
        # MC E4: the cell's place by the function emission calls, and its
        # one field and one literal by this reader's own law.
        mysql_float=request.family == "mysql"
        and rows.mysql_float_arithmetic_cell(request.plan, expression, operand_values)
        and _mysql_float_shape(operand_values)
        # E4B P6, by this reader's own law (lead ruling R-E4B-P6).
        and _mysql_float_count(request.plan, expression, operand_values)
        # E4B P7, by this reader's own law: `*` beside a header parameter
        # stays refused (MC.05's guard would repeat its one read).
        and not (
            operator == "*"
            and any(type(value) is rows.SQLParameterRead for value in operand_values)
        )
        # E4B P9, by this reader's own law: the JOIN, its inputs and `on`,
        # and the operation's place.
        and _mysql_float_join(request.plan, expression),
        # This reader's own S17 pairing check.
        paired=tag == "Decimal" and pairing.project_form(request) is not None,
    )


def _mysql_float_count(plan, operation, values) -> bool:
    """Independent E4B P6 law (lead ruling R-E4B-P6): an operation that is a
    `count` argument is the unary `-` of a read of a nullable source field,
    in a statement with no WHERE. MySQL may count a row without computing an
    argument it types non-nullable, as over a NOT NULL column under a
    nullable declaration, where PostgreSQL computes it and fails; a sign
    cannot fail, and a `+`, `-` or `*` can."""

    if all(
        item is not operation.ref
        for aggregate in plan.aggregates
        for item in aggregate.arguments
    ):
        return True
    return (
        type(operation) is row.ProjectSQLUnary
        and operation.expression.operator == "-"
        and len(values) == 1
        and type(values[0]) is rows.SQLStageReference
        and values[0].column.field is not None
        and values[0].realization.nullable is True
        and not plan.filters
    )


def _mysql_float_shape(values, inner=False) -> bool:
    """Independent E4 and E4B operand shape: a source field read, or one
    level deep a Float `+`, `-`, `*` or `-` sign of this shape, and beside it
    a field read, one literal chain of at most one sign over a Float literal
    or, beside a field read only, a Float header parameter read, whose
    operation nests under a sign at most; a sign takes a field read or such
    an operation."""

    def field(value) -> bool:
        return (
            type(value) is rows.SQLStageReference
            and value.column.field is not None
            and value.column.source_port is not None
        )

    def literal(value) -> bool:
        return _float_literal_value(value) is not None and [
            node.original.expression.operator
            for node in parameters.value_nodes(value)[:-2]
        ] in ([], ["-"])

    nested = [
        value
        for value in values
        if not inner
        and type(value) is rows.SQLOperation
        and value.realization.tag == "Float"
        and (value.kind, value.original.expression.operator)
        in {
            ("arithmetic", "+"),
            ("arithmetic", "-"),
            ("arithmetic", "*"),
            ("sign", "-"),
        }
        and _mysql_float_shape(value.operands, True)
    ]
    others = [
        value
        for value in values
        if not field(value) and all(value is not item for item in nested)
    ]
    parameter = [value for value in others if type(value) is rows.SQLParameterRead]
    return (
        len(nested) + sum(map(field, values)) > 0
        and len(nested) <= 1
        and all(
            literal(value)
            or type(value) is rows.SQLParameterRead
            and value.realization.tag == "Float"
            for value in others
        )
        and not (len(values) == 1 and others)
        # P7: a parameter stands beside a field, its operation under a sign.
        and not (parameter and nested)
        and not (
            len(values) == 2
            and any(
                type(item) is rows.SQLParameterRead
                for value in nested
                for item in value.operands
            )
        )
    )


def _mysql_float_join(plan, operation) -> bool:
    """Independent E4B P9 law: a statement with no JOIN, or one INNER or LEFT
    JOIN of two inputs that each read a source binding of the plan directly
    (no upstream query), every binding of the query's own module, in a body
    that declares no `let` (so no alias of a source, nor a self-join through
    one) and reads no block (no `any`), where ``operation`` is the whole
    value of a SELECT item, so that none stands in the `on` or the WHERE.
    Its `on` is one `==` of an Int or a Text field of each input, or, with
    no WHERE, S06's tree: a Float `==` of a field of each input, or under
    INNER `not` over their `!=`, then `and` one `==` of a Text field of each
    at most."""

    from pietto._project.module_catalog import authored_definitions

    if not plan.joins:
        return True
    owner = plan.scope.selected_owner
    module = plan.scope.completed.semantic_result.modules[owner.module_position]
    authored = authored_definitions(module)[owner.declaration_position]
    sources = {binding.ref for binding in plan.sources}
    if (
        len(plan.joins) != 1
        or plan.joins[0].kind not in ("inner", "left")
        or not sources.issuperset(item.producer for item in plan.join_inputs)
        or any(binding.module is not module for binding in plan.sources)
        or getattr(authored, "naming_declarations", None) != ()
        or plan.expression_block_uses
        or all(item.expression is not operation.ref for item in plan.projections)
    ):
        return False
    inner = plan.joins[0].kind == "inner"

    def at(ref):
        position = getattr(ref, "position", None)
        if type(position) is not int or not 0 <= position < len(plan.expressions):
            return None
        found = plan.expressions[position]
        return found if found.ref is ref else None

    def pair(expression, operator, tags) -> bool:
        if (
            type(expression) is not row.ProjectSQLComparison
            or expression.expression.operator != operator
        ):
            return False
        sides = (at(expression.left), at(expression.right))
        inputs = [
            next(
                (
                    port.input
                    for port in plan.join_ports
                    if port.ref is getattr(side, "port", None)
                ),
                None,
            )
            for side in sides
        ]
        return (
            all(type(side) is row.ProjectSQLMatchReference for side in sides)
            and None not in inputs
            and inputs[0] is not inputs[1]
            and rows.value_tag(sides[0]) == rows.value_tag(sides[1])
            and rows.value_tag(sides[0]) in tags
        )

    def float_key(expression) -> bool:
        if (
            type(expression) is row.ProjectSQLUnary
            and expression.expression.operator == "not"
        ):
            return inner and pair(at(expression.operand), "!=", ("Float",))
        return pair(expression, "==", ("Float",))

    on = at(plan.joins[0].on)
    return (
        pair(on, "==", ("Int", "Text"))
        or not plan.filters
        and (
            float_key(on)
            or type(on) is row.ProjectSQLBinary
            and on.expression.operator == "and"
            and float_key(at(on.left))
            and pair(at(on.right), "==", ("Text",))
        )
    )


def _mysql_remainder_operands(tag, operands) -> bool:
    """Independent S15 operand carrier: two BIGINT (Int) or DOUBLE (Float)
    fields of the result's tag."""
    return len(operands) == 2 and all(
        item.tag == tag
        and item.storage
        == {"Int": {"kind": "my_bigint"}, "Float": {"kind": "my_double"}}.get(tag)
        and not item.binding
        for item in operands
    )


def _mysql_division_operands(operands) -> bool:
    """Independent R08 law (D77.27): a literal dividend of 0 or more over an
    Int field of a SMALLINT, INT or BIGINT storage, or such a field over a
    literal divisor of 2 or more; a literal is the single SIGNED value an
    Int literal token realizes, and no field proves anything."""

    def literal(item, low):
        bounds = item.proven_int_range
        return (
            item.storage == {"kind": "my_signed_int"}
            and not item.binding
            and bounds is not None
            and low <= bounds[0] == bounds[1]
        )

    def field(item):
        return (
            item.storage
            in ({"kind": "my_smallint"}, {"kind": "my_int"}, {"kind": "my_bigint"})
            and not item.binding
        )

    return len(operands) == 2 and (
        literal(operands[0], 0)
        and field(operands[1])
        or field(operands[0])
        and literal(operands[1], 2)
    )


def resolved_row_realization(
    family,
    kind,
    operator,
    tag,
    nullable,
    operands,
    *,
    direct_decimal_sources=False,
    decimal_operand_origins: tuple[str | None, ...] | None = None,
    float_values=None,
    rows_both_sides=None,
    float_cell=None,
    mysql_checked=False,
    mysql_remainder=False,
    mysql_division=False,
    mysql_float=False,
    paired=False,
):
    """Existing independent physical-law checker over closed resolved inputs.

    A comparison requires ``rows_both_sides`` and takes ``float_cell`` (see
    the shared comparison law). ``mysql_checked`` marks an S01 cell,
    ``mysql_remainder`` an S15 one, ``mysql_division`` an R08 one and
    ``mysql_float`` an MC E4 one, which its caller derives. MySQL takes the
    Decimal operations of an S17 form only when ``paired``
    (`project_sql_emission_paired`).
    """
    # S15: a MySQL `%` over two fields of one BIGINT or DOUBLE carrier, NULL
    # for a zero divisor.
    remainder = (
        mysql_remainder
        and family == "mysql"
        and kind == "binary"
        and operator == "%"
        and nullable is not False
        and _mysql_remainder_operands(tag, operands)
    )
    # R08: a MySQL Int `/` that its literal operand proves, NULL for a zero
    # divisor.
    division = (
        mysql_division
        and family == "mysql"
        and kind == "binary"
        and operator == "/"
        and tag == "Int"
        and nullable is not False
        and _mysql_division_operands(operands)
    )
    if kind == "null_test":
        if tag != "Bool" or nullable is not False:
            raise ValueError("null test result")
        return rows.Realization(
            "Bool", {"kind": rows.BOOL_RESULT[family]}, nullable, {"kind": "bool01"}
        )
    if kind == "comparison":
        if type(rows_both_sides) is not bool:
            raise ValueError("comparison row reads")
        left, right = operands
        result, problem = rows.resolved_comparison_realization(
            family,
            tag,
            nullable,
            left,
            right,
            operator,
            rows_both_sides=rows_both_sides,
            float_cell=float_cell,
        )
        if result is None:
            raise ValueError(problem)
        return result
    if kind == "between":
        first, lower, upper = operands
        if (
            tag != "Bool"
            or first.tag not in rows.COMPARABLE
            and first.tag != "UUID"
            or lower.tag != first.tag
            or upper.tag != first.tag
        ):
            raise ValueError("between domain")
        if first.tag == "Text" and any(
            tuple(first.domain.get(k) for k in ("encoding", "collation", "padding"))
            != tuple(value.domain.get(k) for k in ("encoding", "collation", "padding"))
            for value in (lower, upper)
        ):
            raise ValueError("text between domain")
        if first.tag == "Decimal" and any(
            first.storage != value.storage
            or tuple(first.domain.get(k) for k in ("precision", "scale"))
            != tuple(value.domain.get(k) for k in ("precision", "scale"))
            for value in (lower, upper)
        ):
            raise ValueError("decimal between parameters")
        if first.tag in {"Timestamp", "Date", "UUID"} and any(
            first.storage != value.storage or first.domain != value.domain
            for value in (lower, upper)
        ):
            raise ValueError("temporal or UUID between carrier")
        if first.tag == "Float" and not all(
            _float_carrier(value, family, distribution=True)
            for value in (first, lower, upper)
        ):
            raise ValueError("float between carrier")
        return rows.Realization(
            "Bool", {"kind": rows.BOOL_RESULT[family]}, nullable, {"kind": "bool01"}
        )
    if kind == "binary" and operator in rows.LOGICAL:
        if tag != "Bool" or any(
            item.tag != "Bool" or item.domain.get("kind") != "bool01"
            for item in operands
        ):
            raise ValueError("logical domain")
        return rows.Realization(
            "Bool", {"kind": rows.BOOL_RESULT[family]}, nullable, {"kind": "bool01"}
        )
    if (
        kind == "binary"
        and tag == "Decimal"
        and all(item.tag in {"Decimal", "Int"} for item in operands)
    ):
        if decimal_operand_origins is None:
            decimal_operand_origins = (
                ("decimal", "decimal") if direct_decimal_sources else (None, None)
            )
        if len(decimal_operand_origins) != 2 or any(
            origin is None for origin in decimal_operand_origins
        ):
            raise ValueError("decimal direct source operands")
        parameters = []
        for item, origin in zip(operands, decimal_operand_origins, strict=True):
            parameters_ = rows.decimal_operand_parameters(family, item, origin)
            if parameters_ is None:
                raise ValueError("decimal source carrier")
            parameters.append(parameters_)
        (left_precision, left_scale), (right_precision, right_scale) = parameters
        if operator in {"+", "-"}:
            if (
                all(item.tag == "Decimal" for item in operands)
                and "decimal_parameter" in decimal_operand_origins
                and left_scale == right_scale
            ):
                raise ValueError("decimal direct source operands")
            mysql = family != "postgres" and not paired
            if mysql and any(item.tag == "Int" for item in operands):
                raise ValueError("decimal int target")
            if mysql and left_scale != right_scale:
                raise ValueError("decimal scale mismatch")
            scale = max(left_scale, right_scale)
            precision = (
                max(left_precision - left_scale, right_precision - right_scale)
                + 1
                + scale
            )
        elif operator == "*" and {item.tag for item in operands} == {"Decimal", "Int"}:
            if family != "postgres" and not paired:
                raise ValueError("decimal int target")
            precision, scale = (
                (left_precision, left_scale)
                if operands[0].tag == "Decimal"
                else (right_precision, right_scale)
            )
            precision += 19
        elif operator == "*" and "decimal_parameter" in decimal_operand_origins:
            raise ValueError("decimal direct source operands")
        elif (
            operator == "*"
            and all(item.tag == "Decimal" for item in operands)
            and "decimal_parameter" not in decimal_operand_origins
        ):
            scale = left_scale + right_scale
            precision = left_precision + right_precision
        else:
            raise ValueError("decimal operator")
        if precision > 65 or scale > 30:
            raise ValueError("decimal result outside physical range")
        return rows.Realization(
            "Decimal",
            {
                "kind": "pg_numeric" if family == "postgres" else "my_decimal",
                "precision": precision,
                "scale": scale,
            },
            nullable,
            {"kind": "decimal", "precision": precision, "scale": scale},
        )
    if kind == "unary" and tag == "Decimal":
        if (
            family != "postgres"
            and not paired
            or operator not in {"+", "-"}
            or len(operands) != 1
            or rows._decimal_parameters(family, operands[0]) is None
        ):
            raise ValueError("decimal sign carrier")
        inner = operands[0]
        return rows.Realization("Decimal", inner.storage, nullable, inner.domain)
    if (
        kind in {"binary", "unary"}
        and tag == "Float"
        and all(item.tag == "Float" for item in operands)
    ):
        if kind == "binary" and operator in {"/", "%"}:
            if not remainder and (
                family != "postgres"
                or not all(_float_carrier(item, "postgres") for item in operands)
            ):
                raise ValueError("float division or remainder")
            return rows.Realization(
                "Float",
                {"kind": "pg_float8" if family == "postgres" else "my_double"},
                nullable,
                {"kind": "finite_float", "format": "binary64"},
            )
        if kind == "unary" or float_values is None:
            # E4: PostgreSQL's float8 sign is exact and its checked +, - and *
            # refuse a non-finite result (SQLSTATE 22003); in an MC E4 cell
            # so do MySQL's DOUBLE `-` and +, - and * (`*` guarded).
            if not (
                family == "postgres"
                and operator in ({"+", "-"} if kind == "unary" else {"+", "-", "*"})
                and all(_float_carrier(item, "postgres") for item in operands)
                or family == "mysql"
                and mysql_float
                and operator in ({"-"} if kind == "unary" else {"+", "-", "*"})
                and all(
                    _float_carrier(item, "mysql") and not item.binding
                    for item in operands
                )
            ):
                raise ValueError("float literal operands")
        else:
            left_value, right_value = float_values
            result = {
                "+": left_value + right_value,
                "-": left_value - right_value,
                "*": left_value * right_value,
            }.get(operator)
            # PostgreSQL's float8 `*` also fails a product of two non-zero
            # values that rounds to zero (22003 underflow); MySQL returns 0.0.
            if (
                result is None
                or not math.isfinite(result)
                or operator == "*"
                and result == 0.0
                and 0.0 not in float_values
            ):
                raise ValueError("float result outside finite range")
        return rows.Realization(
            "Float",
            {"kind": "pg_float8" if family == "postgres" else "my_double"},
            nullable,
            {"kind": "finite_float", "format": "binary64"},
        )
    if tag != "Int" or any(item.tag != "Int" for item in operands):
        raise ValueError("arithmetic domain")
    if kind == "binary" and operator in {"/", "%"}:
        if family != "postgres" and not remainder and not division:
            raise ValueError("integer division or remainder")
        return rows.Realization(
            "Int",
            {"kind": "pg_int8" if family == "postgres" else "my_bigint"},
            nullable,
            {
                "kind": "int_range",
                "min": str(rows.SIGNED64[0]),
                "max": str(rows.SIGNED64[1]),
            },
            rows.SIGNED64,
        )
    nulls = [
        item.nullable is True
        and item.storage == {"kind": "typed_null"}
        and item.domain == {"kind": "typed_null"}
        for item in operands
    ]
    if kind == "binary" and nulls.count(True) == 1:
        # A typed NULL operand nulls every row; rendered as a CAST to the
        # target's Int carrier, which types the result beside any integer
        # operand, it claims the single value 0, which holds for no row.
        other = operands[nulls.index(False)]
        if rows._arithmetic_storage(family, other, other) is None:
            raise ValueError("typed null arithmetic carrier")
        return rows.Realization(
            "Int",
            {"kind": "pg_int8" if family == "postgres" else "my_signed_int"},
            nullable,
            {"kind": "int_range", "min": "0", "max": "0"},
            (0, 0),
        )
    bounds = []
    for item in operands:
        interval = rows.proven_int_bounds(item)
        if interval is None:
            raise ValueError("int range proof")
        bounds.append(interval)
    if kind == "unary":
        if operator not in {"+", "-"}:
            raise ValueError("unary operator")
        low, high = (-bounds[0][1], -bounds[0][0]) if operator == "-" else bounds[0]
        storage = rows._arithmetic_storage(family, operands[0], operands[0])
    else:
        if operator not in rows.ARITHMETIC:
            raise ValueError("arithmetic operator")
        if operator == "+":
            low, high = bounds[0][0] + bounds[1][0], bounds[0][1] + bounds[1][1]
        elif operator == "-":
            low, high = bounds[0][0] - bounds[1][1], bounds[0][1] - bounds[1][0]
        else:
            products = [a * b for a in bounds[0] for b in bounds[1]]
            low, high = min(products), max(products)
        storage = rows._arithmetic_storage(family, operands[0], operands[1])
    if storage is None:
        raise ValueError("integer result has no physical type")
    binding = any(item.binding for item in operands)
    limits = rows.signed_range(storage)
    if limits is None:
        raise ValueError("integer result outside its physical range")
    if (
        (low < limits[0] or high > limits[1])
        and family == "postgres"
        and storage["kind"] in {"pg_int2", "pg_int4"}
    ):
        # PostgreSQL computes a narrow operation that may leave its type in
        # bigint; every narrow exact range fits signed 64 bits.
        storage = {"kind": "pg_int8"}
        limits = (-(1 << 63), (1 << 63) - 1)
    if (
        (low < limits[0] or high > limits[1])
        and not binding
        and (
            family == "postgres"
            and storage == {"kind": "pg_int8"}
            # S01: MySQL's BIGINT operators raise 1690 (SQLSTATE 22003)
            # alike, over the nullable BIGINT fields of a cell.
            or mysql_checked
            and all(
                item.storage == {"kind": "my_bigint"} and item.nullable is True
                for item in operands
            )
        )
        and low <= limits[1]
        and high >= limits[0]
    ):
        # Q2: PostgreSQL's checked bigint operators refuse a value outside
        # signed 64 bits (SQLSTATE 22003), so the result keeps the part of
        # its exact range that meets them. A disjoint range stays refused.
        low, high = max(low, limits[0]), min(high, limits[1])
    if low < limits[0] or high > limits[1]:
        if not binding:
            raise ValueError("integer result outside its physical range")
        # The range is proved per binding; the template keeps its carrier.
        low, high = limits
        return rows.Realization(
            "Int",
            storage,
            nullable,
            {"kind": "int_range", "min": str(low), "max": str(high)},
            (low, high),
            binding=True,
            obligation=rows.INT_RANGE_OBLIGATION,
        )
    return rows.Realization(
        "Int",
        storage,
        nullable,
        {"kind": "int_range", "min": str(low), "max": str(high)},
        (low, high),
        binding=binding,
    )


def _order_key(realization, family):
    """Independent R14/R19 order-key domain: exact Int/Bool/Text/Decimal, one
    Timestamp/Date carrier of its reviewed representation, or a UUID, which
    orders by its 16 bytes as unsigned big-endian values (a partition key too).
    A PostgreSQL Float, a window distribution result too, compares by Float
    equality and orders by real value (E6)."""
    if realization.tag in {"Int", "Bool", "Text", "Decimal"}:
        return True
    if realization.tag == "Float":
        return family == "postgres" and _float_carrier(
            realization, family, distribution=True
        )
    if realization.tag == "UUID":
        return _uuid_carrier(realization, family)
    return realization.tag in {"Timestamp", "Date"} and _temporal_carrier(realization)


def _uuid_carrier(realization, family):
    return (
        realization.tag == "UUID"
        and realization.storage
        == {"kind": "pg_uuid" if family == "postgres" else "my_uuid_bytes"}
        and realization.domain == {"kind": "uuid", "encoding": "standard_bytes"}
    )


def _float_carrier(realization, family=None, *, distribution=False):
    """Independent finite binary64 carrier of one family (either without one);
    ``distribution`` also admits a window distribution result (comparisons)."""
    storages = (
        ({"kind": "pg_float8"}, {"kind": "my_double"})
        if family is None
        else ({"kind": "pg_float8" if family == "postgres" else "my_double"},)
    )
    domains = ({"kind": "finite_float", "format": "binary64"},) + (
        ({"kind": "float64"},) if distribution else ()
    )
    return (
        realization.tag == "Float"
        and realization.storage in storages
        and realization.domain in domains
    )


def _reads_row(value):
    """Independent row-read test: only a literal chain, a header parameter or an
    operation over those reads no row."""
    if type(value) is rows.SQLOperation:
        return not value.operands or any(_reads_row(item) for item in value.operands)
    return type(value) not in {
        rows.SQLParameterRead,
        parameters.SQLAnchor,
        parameters.SQLUnary,
        parameters.SQLNull,
    }


def _temporal_carrier(realization):
    if realization.tag == "Timestamp":
        return realization.domain == {"kind": "timestamp"} and realization.storage in (
            {"kind": "pg_timestamp", "fractional_seconds": 6},
            {"kind": "my_datetime", "fractional_seconds": 6},
        )
    return (
        realization.tag == "Date"
        and realization.domain == {"kind": "date"}
        and realization.storage in ({"kind": "pg_date"}, {"kind": "my_date"})
    )


TARGET_CHECKED = "target_checked_signed64_narrowing"


def _float_checked(family, value):
    """Independent E4 image: a Float `+`, `-` or `*` with an operand no
    literal fold reads, whose finite result the target's checked float8 or
    DOUBLE operator bounds (SQLSTATE 22003); MySQL admits one only in an MC
    E4 cell."""
    return (
        type(value) is rows.SQLOperation
        and value.kind == "arithmetic"
        and value.original.expression.operator != "%"
        and value.realization.tag == "Float"
        and any(_float_literal_value(operand) is None for operand in value.operands)
    )


def _target_checked(family, value):
    """Independent Q2 image: a static PostgreSQL bigint sign, arithmetic or
    `abs` whose exact range, from its operands' proven ranges, leaves signed
    64 bits, so the target's checked operator bounds it; on MySQL a
    my_signed_int result, which only an S01 cell admits beyond its range."""
    if (
        type(value) is not rows.SQLOperation
        or value.realization.tag != "Int"
        or value.realization.binding
        or value.realization.storage
        != {"postgres": {"kind": "pg_int8"}, "mysql": {"kind": "my_signed_int"}}.get(
            family
        )
    ):
        return False
    bounds = []
    for operand in value.operands:
        interval = rows.proven_int_bounds(rows.realization_of(operand, family))
        if interval is None:
            return False
        bounds.append(interval)
    if value.kind == "scalar_call":
        if value.original.callee_symbol.name != "abs" or len(bounds) != 1:
            return False
        ((low, high),) = bounds
        low, high = max(low, -high, 0), max(-low, high)
    elif value.kind == "sign" and len(bounds) == 1:
        ((low, high),) = bounds
        if value.original.expression.operator == "-":
            low, high = -high, -low
    elif value.kind == "arithmetic" and len(bounds) == 2:
        (a, b), (c, d) = bounds
        operator = value.original.expression.operator
        if operator in {"/", "%"}:
            return False
        if operator == "+":
            low, high = a + c, b + d
        elif operator == "-":
            low, high = a - d, b - c
        else:
            products = (a * c, a * d, b * c, b * d)
            low, high = min(products), max(products)
    else:
        return False
    return low < -(1 << 63) or high > (1 << 63) - 1


def _null_cast(value, position):
    """An Int arithmetic operand that is a typed NULL: rendered as a CAST to
    the target's Int carrier, as the checked realization requires."""
    return (
        type(value) is rows.SQLOperation
        and value.kind == "arithmetic"
        and value.realization.tag == "Int"
        and type(value.operands[position]) is parameters.SQLNull
    )


def _int8_widened(family, value):
    """A checked Int sign/arithmetic/abs result in bigint over operands that
    are all PostgreSQL int2/int4: only the static bigint rule yields it."""
    if family != "postgres" or type(value) is not rows.SQLOperation:
        return False
    if value.kind == "scalar_call":
        if value.original.callee_symbol.name != "abs":
            return False
    elif value.kind not in {"sign", "arithmetic"}:
        return False
    return (
        value.realization.tag == "Int"
        and value.realization.storage == {"kind": "pg_int8"}
        and len(value.operands) in {1, 2}
        and all(
            rows.realization_of(item, family).storage.get("kind")
            in {"pg_int2", "pg_int4"}
            for item in value.operands
        )
    )


def _same_column_image(actual, expected):
    """Independent field-by-field image of one scan column; identity is not reused."""
    return (
        type(actual) is rows.StageColumn
        and type(expected) is rows.StageColumn
        and (actual.position, actual.name) == (expected.position, expected.name)
        and actual.terminal is expected.terminal
        and actual.field is expected.field
        and actual.source_port is expected.source_port
        and actual.literal is expected.literal
        and (
            actual.scope is expected.scope
            or type(actual.scope) is SQLSymbol
            and type(expected.scope) is SQLSymbol
            and actual.scope.position == expected.scope.position
            and actual.scope.name == expected.scope.name
            and actual.scope.binding is expected.scope.binding
        )
        and actual.window is expected.window
        and _same_origin(actual.aggregate, expected.aggregate)
    )


def _same_read(actual, expected):
    return _same_column_image(actual, expected) and _same_realization(
        actual.realization, expected.realization
    )


def _same_group_read(actual, expected):
    return (
        _same_column_image(actual, expected)
        and actual.realization is None
        and expected.realization is None
    )


def _same_origin(actual, expected):
    """One transported value's aggregate provenance, compared structurally."""
    if actual is None or expected is None:
        return actual is expected
    return (
        type(actual) is grouping.AggregateOrigin
        and type(expected) is grouping.AggregateOrigin
        and actual.kind == expected.kind
        and actual.aggregation is expected.aggregation
        and actual.result is expected.result
        and _same(actual.inputs, expected.inputs)
        and actual.key is expected.key
        and actual.aggregate is expected.aggregate
        and actual.function == expected.function
    )


def _window_result_realization(family, function, arguments, retained):
    """Independently re-derive one window result's own physical realization."""
    tag, nullable = retained
    if function in windowing.AGGREGATE:
        reads = [item.read for item in arguments]
        if len(reads) > 1 or None in reads:
            raise ValueError("aggregate window argument")
        return _aggregate_result_realization(
            family, function, reads[0] if reads else None, retained, window=True
        )
    if function in windowing.RANKING or function == "ntile":
        if tag != "Int" or nullable is not False:
            raise ValueError("window rank result domain")
        storage, bound = (
            windowing.BUCKET_REALIZATION[family]
            if function == "ntile"
            else (windowing.RANK_STORAGE[family], windowing.RANK_MAX)
        )
        return rows.Realization(
            "Int",
            {"kind": storage},
            False,
            {"kind": "int_range", "min": "0", "max": str(bound)},
            (0, bound),
        )
    if function in windowing.DISTRIBUTION:
        if tag != "Float":
            raise ValueError("window distribution result domain")
        return rows.Realization(
            "Float",
            {"kind": windowing.FLOAT_STORAGE[family]},
            bool(nullable),
            {"kind": "float64"},
        )
    values = [item for item in arguments if item.role == "value"]
    if len(values) != 1:
        raise ValueError("window value result argument")
    defaults = [
        windowing.BINDING_DEFAULT if item.parameter is not None else item.literal
        for item in arguments
        if item.role == "default"
    ]
    default = defaults[0] if defaults else None
    if values[0].parameter is not None:
        # A parameter value is its own anchor: a SIGNED anchor displays 21.
        leaf = values[0].parameter
        origin = "literal" if leaf.physical_type == "my_signed_int" else "unsupported"
        return resolved_window_value_result(
            family, leaf.realization, origin, default, retained
        )
    read = values[0].read
    if read is None:
        raise ValueError("window value result argument")
    # Keep the independent width check's own origin projection.
    if read.aggregate is not None:
        origin = (
            "aggregate"
            if getattr(read.aggregate, "kind", None)
            in {"group_key", "aggregate_result"}
            else "unsupported"
        )
    elif read.literal is not None:
        value = getattr(read.literal, "value", None)
        while type(value) is parameters.SQLUnary:
            value = value.operand
        origin = (
            "literal"
            if type(value) is parameters.SQLAnchor
            and value.physical_type == "my_signed_int"
            else "unsupported"
        )
    else:
        origin = (
            ("field" if read.field is not None else "window")
            if (read.field is None) is not (read.window is None)
            else "unsupported"
        )
    return resolved_window_value_result(
        family, read.realization, origin, default, retained
    )


def resolved_window_value_result(family, carrier, origin, default, retained):
    """Independent original value-result rule on resolved physical evidence."""
    tag, nullable = retained
    if tag != carrier.tag:
        raise ValueError("window value result logical type")
    if family == "mysql" and tag == "Bool":
        raise ValueError("MySQL Bool window value result outside Phase66")
    if tag == "Text":
        width = windowing.text_default_width(default, family)
        if default not in {None, "NULL"} and width is None:
            raise ValueError("window Text default")
        domain = dict(carrier.domain)
        if width is not None:
            domain["max_characters"] = max(domain["max_characters"], width)
        return rows.Realization(tag, carrier.storage, bool(nullable), domain)
    if tag != "Int":
        return rows.Realization(tag, carrier.storage, bool(nullable), carrier.domain)
    storage, domain = resolved_window_integer_result(family, carrier, origin, default)
    proof = rows.proven_int_bounds(carrier)
    if proof is None:
        raise ValueError("window value proof")
    if default == windowing.BINDING_DEFAULT:
        proof = _I64_MIN, _I64_MAX
    elif default is not None and default != "NULL":
        number = int(default)
        proof = min(proof[0], number), max(proof[1], number)
    return rows.Realization("Int", storage, bool(nullable), domain, proof)


# Independent tables for R14-PG-NAVIGATION-RESULT-V1 and R15-MYSQL-WINDOW-RESULT-V1.
_PG_INT_BITS = {"pg_int2": 16, "pg_int4": 32, "pg_int8": 64}
_PG_INT_OF_BITS = {16: "pg_int2", 32: "pg_int4", 64: "pg_int8"}
_MYSQL_FIELD_DISPLAY = {"my_smallint": 6, "my_int": 11, "my_bigint": 20}


def _window_integer_result(family, read, default):
    """Re-derive one Int navigation/frame-value result's width and enclosure.

    PostgreSQL's anycompatible lag/lead default joins the width choice through
    its own literal type; MySQL's is INT below ten display characters of the
    reviewed carrier column or non-negative default literal, BIGINT from ten.
    """
    if read.aggregate is not None:
        origin = (
            "aggregate"
            if getattr(read.aggregate, "kind", None)
            in {"group_key", "aggregate_result"}
            else "unsupported"
        )
    elif read.literal is not None:
        value = getattr(read.literal, "value", None)
        while type(value) is parameters.SQLUnary:
            value = value.operand
        origin = (
            "literal"
            if type(value) is parameters.SQLAnchor
            and value.physical_type == "my_signed_int"
            else "unsupported"
        )
    else:
        origin = (
            ("field" if read.field is not None else "window")
            if (read.field is None) is not (read.window is None)
            else "unsupported"
        )
    return resolved_window_integer_result(family, read.realization, origin, default)


def resolved_window_integer_result(family, realization, origin, default):
    """Independent original integer-width verifier on resolved origin evidence."""
    kind = realization.storage.get("kind")
    domain = realization.domain
    proof = rows.proven_int_bounds(realization)
    if domain.get("kind") != "int_range" or proof is None:
        raise ValueError("window value interval")
    low, high = int(domain["min"]), int(domain["max"])
    proof_low, proof_high = proof
    number = None
    # An Int parameter default may be any signed64 binding: PostgreSQL types
    # its int8 anchor int8 and MySQL displays its SIGNED anchor as 21.
    bound = default == windowing.BINDING_DEFAULT
    if bound:
        low, high = proof_low, proof_high = _I64_MIN, _I64_MAX
    elif default is not None and default != "NULL":
        if re.fullmatch(r"-?(0|[1-9][0-9]*)", default) is None:
            raise ValueError("window default literal form")
        number = int(default)
        if not _I64_MIN <= number <= _I64_MAX:
            raise ValueError("window default outside signed64")
        low, high = min(low, number), max(high, number)
        proof_low, proof_high = min(proof_low, number), max(proof_high, number)
    if family == "postgres":
        bits = _PG_INT_BITS.get(kind)
        if bits is None:
            raise ValueError("PostgreSQL window value width")
        if bound:
            bits = 64
        elif number is not None:
            bits = max(bits, 32 if -(1 << 31) <= number < 1 << 31 else 64)
        storage = _PG_INT_OF_BITS[bits]
    else:
        if origin == "aggregate":
            display = {**_MYSQL_FIELD_DISPLAY, "my_signed_int": 20}.get(kind)
        elif origin == "literal":
            display = 21 if kind == "my_signed_int" else None
        else:
            display = (
                _MYSQL_FIELD_DISPLAY.get(kind)
                if origin in {"field", "window"}
                else None
            )
        if display is None:
            raise ValueError("MySQL window value carrier outside the reviewed classes")
        if bound:
            display = max(display, 21)
        elif number is not None:
            if number < 0:
                raise ValueError("MySQL window default literal form")
            display = max(display, len(str(number)) + 1)
        storage = "my_int" if display < 10 else "my_bigint"
    limits = rows.signed_range({"kind": storage})
    if limits is None or proof_low < limits[0] or proof_high > limits[1]:
        raise ValueError("window value interval outside its storage")
    return {"kind": storage}, {"kind": "int_range", "min": str(low), "max": str(high)}


def _mysql_guarded_argument(realization) -> bool:
    """Independent image of a MySQL guarded SUM's argument: a BIGINT or INT
    of a source field (MC G1), a count or a guarded SUM, never per binding;
    emission's blockers, which verification re-derives first, pin each
    cell's own."""
    return (
        realization.tag == "Int"
        and realization.storage
        in ({"kind": "my_bigint"}, {"kind": "my_int"}, {"kind": "my_signed_int"})
        and not realization.binding
    )


def _aggregate_result_realization(
    family, function, argument, retained, *, window=False
):
    """Independently re-derive one aggregate result's own physical realization;
    ``window``: it is an aggregate over a window, not a grouped one."""
    tag, nullable = retained
    if function in grouping.ORDERED_VALUE_FUNCTIONS:
        # One row's value as it is: the argument's carrier, NULL where that
        # value is or, without GROUP BY, for an empty input; on MySQL only a
        # carrier the S13 qualification kept (`ranked_value`).
        carrier = None if argument is None else argument.realization
        if (
            family not in {"postgres", "mysql"}
            or carrier is None
            or family == "mysql"
            and not grouping.ranked_value(carrier)
            or tag != carrier.tag
            or nullable not in {True, False}
            or (carrier.nullable is not False and nullable is not True)
        ):
            raise ValueError("first or last result domain")
        return rows.Realization(
            carrier.tag,
            carrier.storage,
            nullable,
            carrier.domain,
            carrier.proven_int_range,
            binding=carrier.binding,
        )
    if function == "string_agg":
        if (
            family != "postgres"
            or argument is None
            or tag != "Text"
            or nullable is not True
        ):
            raise ValueError("string_agg result domain")
        return rows.Realization(
            "Text",
            {"kind": "pg_text"},
            True,
            {
                "kind": "text",
                "max_characters": None,
                "encoding": "UTF8",
                "collation": "C",
                "padding": "NO PAD",
            },
        )
    if function in grouping.GROUP_TEST_FUNCTIONS:
        # A target count compared with 0: a computed Bool, never NULL. Its
        # argument law admits MySQL only in a paired S10 form.
        if family not in rows.BOOL_RESULT or tag != "Bool" or nullable is not False:
            raise ValueError("group test result domain")
        return rows.Realization(
            "Bool", {"kind": rows.BOOL_RESULT[family]}, False, {"kind": "bool01"}
        )
    if function in grouping.FILTERED_FUNCTIONS:
        # A conditional count, the target's own (on MySQL as its argument law
        # admits it), or a conditional sum narrowed by its checked CAST (on
        # MySQL, S03's guarded SUM of a BIGINT or INT, MC G1): never NULL, 0
        # when no row matches.
        if (
            family not in grouping.COUNT_STORAGE
            or family == "mysql"
            and function != "filtered_count"
            and not (
                function == "filtered_sum"
                and argument is not None
                and _mysql_guarded_argument(argument.realization)
            )
            or tag != "Int"
            or nullable is not False
        ):
            raise ValueError("conditional aggregate result domain")
        low, high = (
            (0, grouping.COUNT_MAX)
            if function == "filtered_count"
            else (-(1 << 63), (1 << 63) - 1)
        )
        return rows.Realization(
            "Int",
            {
                "kind": "my_signed_int"
                if family == "mysql" and function == "filtered_sum"
                else grouping.COUNT_STORAGE[family]
            },
            False,
            {"kind": "int_range", "min": str(low), "max": str(high)},
            (low, high),
        )
    if function in grouping.COUNTING_FUNCTIONS:
        if tag != "Int" or nullable is not False:
            raise ValueError("count result domain")
        return rows.Realization(
            "Int",
            {"kind": grouping.COUNT_STORAGE[family]},
            False,
            {"kind": "int_range", "min": "0", "max": str(grouping.COUNT_MAX)},
            (0, grouping.COUNT_MAX),
        )
    if function in {"sum", "avg"} and grouping.float_argument(argument):
        # A PostgreSQL float8 SUM or AVG, checked for overflow by the target.
        if family != "postgres" or tag != "Float" or nullable is not True:
            raise ValueError("float sum or avg result domain")
        return rows.Realization(
            "Float",
            {"kind": "pg_float8"},
            True,
            {"kind": "finite_float", "format": "binary64"},
        )
    if function == "sum":
        # Q1: a PostgreSQL bigint narrowed by its checked CAST, NULL when empty.
        if (
            family == "postgres"
            and argument is not None
            and argument.realization.tag == "Decimal"
            and tag == "Decimal"
            and nullable is True
        ):
            result = rows.decimal_sum_realization(family, argument.realization, True)
            if result is not None:
                return result
            raise ValueError("decimal sum result domain")
        if (
            argument is None
            or argument.realization.tag != "Int"
            or tag != "Int"
            or nullable is not True
            or family != "postgres"
            and not (
                # S02, S03: the guarded SUM of a BIGINT or INT (MC G1).
                family == "mysql" and _mysql_guarded_argument(argument.realization)
            )
        ):
            raise ValueError("sum result domain")
        low, high = -(1 << 63), (1 << 63) - 1
        return rows.Realization(
            "Int",
            {"kind": "pg_int8" if family == "postgres" else "my_signed_int"},
            True,
            {"kind": "int_range", "min": str(low), "max": str(high)},
            (low, high),
        )
    if function in grouping.SPREAD_FUNCTIONS:
        # CAST(VAR_SAMP(x) AS pg_catalog.float8) (or VAR_POP), under SQRT for a
        # deviation; NULL below two values (sample) or for none (population).
        # A MySQL one (S05) is a DOUBLE of a DOUBLE argument.
        if (
            argument is None
            or tag != "Float"
            or nullable is not True
            or not (
                family == "postgres"
                and argument.realization.tag in {"Int", "Float"}
                or family == "mysql"
                and rows.float_carrier(argument.realization, family)
            )
        ):
            raise ValueError("stddev result domain")
        return rows.Realization(
            "Float",
            {"kind": "pg_float8" if family == "postgres" else "my_double"},
            True,
            {"kind": "finite_float", "format": "binary64"},
        )
    if function in grouping.QUANTILE_FUNCTIONS:
        # PERCENTILE_CONT between float8 images of signed 64-bit values.
        if (
            family != "postgres"
            or argument is None
            or argument.realization.tag != "Int"
            or tag != "Float"
            or nullable is not True
        ):
            raise ValueError("quantile result domain")
        return rows.Realization(
            "Float",
            {"kind": "pg_float8"},
            True,
            {"kind": "finite_float", "format": "binary64"},
        )
    if function == "avg":
        if (
            argument is None
            or argument.realization.tag != "Int"
            or tag != "Float"
            or nullable is not True
        ):
            raise ValueError("avg result domain")
        return rows.Realization(
            "Float",
            {"kind": "pg_float8" if family == "postgres" else "my_double"},
            True,
            {"kind": "finite_float", "format": "binary64"},
        )
    if function not in grouping.EXTREMA_FUNCTIONS or argument is None:
        raise ValueError("aggregate function outside the promised domain")
    carrier = argument.realization
    if tag != carrier.tag or nullable is not True:
        raise ValueError("extrema result domain")
    # A grouped MySQL MIN or MAX of a SMALLINT or INT, whatever its source, is
    # cast to SIGNED (PL.67, PL.73); one over a window keeps its carrier.
    widened = (
        family == "mysql"
        and not window
        and carrier.tag == "Int"
        and carrier.storage in ({"kind": "my_smallint"}, {"kind": "my_int"})
    )
    return rows.Realization(
        carrier.tag,
        {"kind": "my_signed_int"} if widened else carrier.storage,
        True,
        carrier.domain,
        carrier.proven_int_range,
        binding=carrier.binding,
    )


def _verify_body_scope(body, position, state, *, inline=False):
    """One body's own generated CTE name and ordered terminal column symbols."""
    if inline:
        if body.final or body.symbol is not None or body.cte_columns != ():
            raise ValueError("an inline body publishes no generated scope")
        return
    if body.final:
        if body.symbol is not None or body.cte_columns != ():
            raise ValueError("final body publishes no generated scope")
        return
    if (
        body.symbol is None
        or body.symbol.position != position
        or body.symbol.binding is not body.block.ref
        or body.symbol.name != f"p{position}"  # unit index, not body index
        or len(body.cte_columns) != len(body.terminals)
    ):
        raise ValueError("generated stage scope")
    for index, (symbol, terminal) in enumerate(
        zip(body.cte_columns, body.terminals, strict=True)
    ):
        if (
            symbol.position != index
            or symbol.binding is not terminal.ref
            or symbol.name != f"c{index}"
        ):
            raise ValueError("generated terminal column")
    state["symbols"].extend((body.symbol, *body.cte_columns))


def _verify_aggregate_body(
    request, body, block, stage, keys, values, columns, children, state, reference_type
):
    """Independently rebuild one aggregation stage from its retained products."""
    realized = body.aggregation
    if (
        realized is None
        or type(realized) is not grouping.AggregateStage
        or realized.aggregation is not stage
        or realized.mode != stage.mode.value
        or realized.empty_input != stage.empty_input.value
        or len(body.columns) != len(keys) + len(values)
        or tuple(body.columns[: len(keys)]) != realized.keys
        or tuple(body.columns[len(keys) :]) != realized.values
        or len(block.exports) != len(body.columns)
        or len(keys) != len(stage.authority.keys)
        or len(values) != len(stage.authority.aggregates)
        # An aggregation stage filters nothing: satisfying is its own later stage.
        or body.predicate is not None
        or body.final
    ):
        raise ValueError("aggregate stage inventory")
    ports = {port.ref: port for port in request.plan.stage_ports}
    for index, (key, column) in enumerate(zip(keys, realized.keys, strict=True)):
        export = ports.get(block.exports[index])
        read = columns.get(key.input)
        if type(read) is unnesting.NestedRead:
            # A nested key (D73.05) carries its whole group, which GROUP BY
            # compares carrier by carrier, on PostgreSQL only.
            if (
                request.family != "postgres"
                or key.source is not stage.authority.keys[index]
                or export is None
                or export.source is not key.ref
                or not _same_carried_group(
                    request.plan, column, read, export, export, index, False
                )
            ):
                raise ValueError("nested group determinant")
            state["nodes"] += len(column.carriers)
            state["symbols"].append(column.symbol)
            continue
        retained = grouping.key_logical(key.source)
        label = f"c{index}"
        incoming = ports.get(key.input)
        own = (
            key.source.binding
            if type(key.source) is ProjectComputedGroupKeyFact
            else key.source.let_value.occurrence
            if type(key.source) is ProjectJoinedComputedGroupKeyOccurrence
            else None
        )
        if own is not None and (
            incoming is None
            or incoming.key is not own
            or read is None
            or read.field is not None
        ):
            # A computed determinant reads exactly its own established LET value.
            raise ValueError("computed group determinant")
        if (
            type(column) is not grouping.AggregateKeyColumn
            or column.ordinal != index
            or column.key is not key
            or column.input_port is not key.input
            or key.source is not stage.authority.keys[index]
            or export is None
            or export.source is not key.ref
            or column.export is not export
            or read is None
            or not _same_read(column.read, read)
            or retained is None
            or (read.realization.tag, read.realization.nullable) != retained
            or grouping.group_key_problem(
                read.realization,
                float_key_cell=rows.mysql_float_key_admitted(request, read.realization),
            )
            is not None
            or column.label != label
            or column.symbol.position != index + 1
            or column.symbol.binding is not export.ref
            or column.symbol.name != label
            or not identifier_valid(label, request.family)
            or not identifier_valid(read.name, request.family)
            or not _same_read(
                column.column,
                rows.StageColumn(
                    index,
                    label,
                    export.ref,
                    read.realization,
                    field=read.field,
                    source_port=read.source_port,
                    literal=read.literal,
                    aggregate=grouping.AggregateOrigin(
                        "group_key", stage, export.ref, (read.terminal,), key=key
                    ),
                    # A key over another relation's window result is still it.
                    window=read.window,
                ),
            )
            or column.column.scope is not None
        ):
            raise ValueError("group determinant")
        state["nodes"] += 1
        state["symbols"].append(column.symbol)
    # A MySQL `first` or `last` only in the S13 statement and carrier classes,
    # derived again from the plan and this verifier's own stage columns.
    ranked = (
        request.family == "mysql"
        and grouping.ranked_statement(request.plan)
        and grouping.ranked_inputs(request.plan, columns, keys, values, reference_type)
    )
    for offset, (value, column) in enumerate(zip(values, realized.values, strict=True)):
        index = len(keys) + offset
        export = ports.get(block.exports[index])
        function = grouping.function_name(value.source)
        label = f"c{index}"
        arguments = plan_aggregation.arguments(value.source)
        if function == "count_distinct" and len(arguments) > 1:
            function = "count_distinct_tuple"
        if function is None or function not in grouping.SPELLING:
            raise ValueError("aggregate function outside the promised domain")
        ordered = plan_aggregation.aggregate_call(value.source).aggregate_order_by
        if (
            len(arguments) != len(value.arguments)
            or len(ordered) != len(value.order_by)
            or (function in grouping.ORDERED_FUNCTIONS) is not bool(ordered)
            or not grouping.signature_arity(function, len(arguments))
        ):
            raise ValueError("aggregate argument signature")
        argument = column.argument
        if function == "count_distinct_tuple":
            members = (argument, *column.extra_arguments)
            paired = pairing.project_form(request) is not None
            if (
                request.family != "postgres"
                and not paired
                or len(members) != len(value.arguments)
            ):
                raise ValueError("count_distinct_tuple arguments")
            for member, expected_ref in zip(members, value.arguments, strict=True):
                _verify_row_value(
                    request,
                    member,
                    expected_ref,
                    columns,
                    children,
                    state,
                    reference_type=reference_type,
                )
                # The gate above is this reader's pairing check.
                if (
                    grouping.argument_problem(
                        function, member, request.family, paired=True
                    )
                    is not None
                ):
                    raise ValueError("count_distinct_tuple argument domain")
        elif function == "string_agg":
            if argument is None or column.delimiter is None:
                raise ValueError("string_agg arguments missing")
            _verify_row_value(
                request,
                argument,
                value.arguments[0],
                columns,
                children,
                state,
                reference_type=reference_type,
            )
            _verify_row_value(
                request,
                column.delimiter,
                value.arguments[1],
                columns,
                children,
                state,
                reference_type=reference_type,
            )
            if (
                grouping.string_agg_argument_problem(argument) is not None
                or grouping.string_agg_argument_problem(column.delimiter) is not None
            ):
                raise ValueError("string_agg argument domain")
        elif value.arguments:
            if argument is None:
                raise ValueError("aggregate argument missing")
            _verify_row_value(
                request,
                argument,
                value.arguments[0],
                columns,
                children,
                state,
                reference_type=reference_type,
            )
            if function == "filtered_sum":
                if column.delimiter is None:
                    raise ValueError("conditional sum test missing")
                _verify_row_value(
                    request,
                    column.delimiter,
                    value.arguments[1],
                    columns,
                    children,
                    state,
                    reference_type=reference_type,
                )
            if (
                grouping.filtered_problem(
                    function,
                    argument,
                    argument if column.delimiter is None else column.delimiter,
                    request.family,
                    paired=pairing.project_form(request) is not None,
                    # S03: emission's blockers, which verification re-derives
                    # first, leave a MySQL conditional sum only in its cell.
                    mysql_s03=request.family == "mysql",
                )
                if function in grouping.FILTERED_FUNCTIONS
                else grouping.argument_problem(
                    function,
                    argument,
                    request.family,
                    # S02, S03: emission's blockers, which verification
                    # re-derives first, leave a MySQL sum(Int) only in its cell.
                    request.family == "mysql" and function == "sum",
                    cell=request.family == "mysql"
                    and function in grouping.SPREAD_FUNCTIONS
                    and grouping.mysql_spread_cell(request.plan, value, argument),
                    ranked=ranked,
                    mysql_s03=request.family == "mysql" and function == "sum",
                )
            ) is not None:
                raise ValueError("aggregate argument outside its admitted domain")
            if function == "quantile":
                if column.delimiter is None:
                    raise ValueError("quantile fraction missing")
                _verify_row_value(
                    request,
                    column.delimiter,
                    value.arguments[1],
                    columns,
                    children,
                    state,
                    reference_type=reference_type,
                )
                if (
                    grouping._input_terminals(column.delimiter)
                    or rows.realization_of(column.delimiter, request.family).tag
                    != "Float"
                ):
                    raise ValueError("quantile fraction domain")
        elif argument is not None or function != "count":
            raise ValueError("row count keeps no scalar argument")
        if len(column.order_by) != len(value.order_by):
            raise ValueError("internal order denominator")
        for actual, expected_order, authored in zip(
            column.order_by, value.order_by, ordered, strict=True
        ):
            _verify_row_value(
                request,
                actual.value,
                expected_order,
                columns,
                children,
                state,
                reference_type=reference_type,
            )
            if (
                actual.direction
                != ("asc" if authored.direction is None else authored.direction)
                or grouping.order_key_problem(
                    function,
                    request.family,
                    rows.realization_of(actual.value, request.family),
                )
                is not None
            ):
                raise ValueError("internal order domain")
        retained = grouping.result_value(value.source)
        if retained is None:
            raise ValueError("aggregate result logical type evidence")
        expected = _aggregate_result_realization(
            request.family, function, argument, retained
        )
        if (
            type(column) is not grouping.AggregateValueColumn
            or column.ordinal != index
            or column.aggregate is not value
            or value.source is not stage.authority.aggregates[offset]
            or column.function != function
            or column.spelling != grouping.spelling(request.family, function)
            or column.distinct is not (function in grouping.DISTINCT_FUNCTIONS)
            or column.argument_cast
            != grouping.argument_cast(request.family, function, argument)
            # Q1: SUM(Int) is cast to bigint before and after it accumulates;
            # a VAR_SAMP is cast to float8 once, under its SQRT; a float8 SUM
            # is not cast.
            or column.result_cast
            != grouping.result_cast(request.family, function, argument)
            or (column.delimiter is not None)
            is not (function in {"string_agg", "quantile", "filtered_sum"})
            or bool(column.order_by) is not (function in grouping.ORDERED_FUNCTIONS)
            or (function != "count_distinct_tuple" and bool(column.extra_arguments))
            or export is None
            or export.source is not value.ref
            or column.export is not export
            or column.label != label
            or column.symbol.position != index + 1
            or column.symbol.binding is not export.ref
            or column.symbol.name != label
            or not identifier_valid(label, request.family)
            or not _same_read(
                column.column,
                rows.StageColumn(
                    index,
                    label,
                    export.ref,
                    expected,
                    aggregate=grouping.AggregateOrigin(
                        "aggregate_result",
                        stage,
                        export.ref,
                        tuple(
                            terminal
                            for current in (
                                argument,
                                column.delimiter,
                                *column.extra_arguments,
                            )
                            if current is not None
                            for terminal in grouping._input_terminals(current)
                        )
                        + tuple(
                            terminal
                            for order in column.order_by
                            for terminal in grouping._input_terminals(order.value)
                        )
                        if argument is not None
                        else tuple(
                            columns[reference].group.column.terminal
                            if type(columns[reference]) is unnesting.NestedRead
                            else columns[reference].terminal
                            for reference in block.inputs
                        ),
                        aggregate=value,
                        function=function,
                    ),
                ),
            )
        ):
            raise ValueError("aggregate occurrence")
        state["nodes"] += 1
        state["symbols"].append(column.symbol)


_I64_MIN = -(1 << 63)
_I64_MAX = (1 << 63) - 1


def _window_frame_expectation(policy):
    """The retained frame re-derived from its policy alone.

    Returns the unit, both exact bounds and the exclusion, plus every finite
    offset in retained order, or None without a frame. A finite offset must be
    an exact non-negative integer inside signed64 (R15-INT-OFFSET-V1).
    """

    resolved = getattr(policy.specification.frame, "resolved", None)
    if resolved is None or resolved.unit is None:
        return None, ()
    bounds = []
    offsets = []
    for bound in (resolved.start, resolved.end):
        if bound is None:
            raise ValueError("window frame bound evidence")
        kind = bound.kind.value
        if kind in windowing.BOUND_SPELLING:
            bounds.append((kind, windowing.BOUND_SPELLING[kind]))
            continue
        suffix = windowing.OFFSET_BOUNDS.get(kind)
        value = getattr(bound.offset, "value", None)
        if suffix is None or type(value) is not int or not 0 <= value <= _I64_MAX:
            raise ValueError("window frame offset domain")
        bounds.append((kind, f"{value} {suffix}"))
        offsets.append((kind, value))
    return (
        (resolved.unit.value, bounds[0], bounds[1], resolved.exclusion),
        tuple(offsets),
    )


def _range_thresholds_exact(unit, offsets, orders) -> bool:
    """Each finite RANGE threshold re-checked from the occurrence's own key read.

    The key's retained domain must sit inside its reviewed signed storage, and
    every endpoint's direction-sensitive translation of that whole domain must
    stay inside signed64; the threshold itself may be wider than the key.
    """

    if unit != "range" or not offsets:
        return True
    if len(orders) != 1:
        return False
    key = orders[0]
    realization = key.read.realization
    bits = rows.INT_WIDTHS.get(realization.storage.get("kind"))
    proof = rows.proven_int_bounds(realization)
    if bits is None or proof is None:
        return False
    low, high = proof
    if not -(1 << (bits - 1)) <= low <= high <= (1 << (bits - 1)) - 1:
        return False
    for kind, offset in offsets:
        below = (kind == "offset_preceding") is (key.direction == "asc")
        lower, upper = (
            (low - offset, high - offset) if below else (low + offset, high + offset)
        )
        if lower < _I64_MIN or upper > _I64_MAX:
            return False
    return True


# Phase70 S04w, independently of the emission table: a structural count is
# non-negative (offset) or positive (bucket, position), int4 on PostgreSQL and
# signed64 on MySQL, and every binding is checked against that interval.
_COUNT_LOWER = {"offset": 0, "bucket": 1, "position": 1}
_COUNT_UPPER = {"postgres": (1 << 31) - 1, "mysql": (1 << 63) - 1}
_COUNT_STORAGE = {"postgres": "pg_int4", "mysql": "my_signed_int"}


def _window_parameter_argument(request, item, leaf, control) -> bool:
    """One header-parameter window argument against the plan alone."""
    family = request.family
    parameter = item.parameter
    if (
        type(leaf) is not rows.SQLParameterRead
        or type(item.expression) is not ast_nodes.ParameterRefExpr
        or parameter is None
        or not any(parameter is p for p in request.plan.parameters)
        or leaf.original is not item
        or control.original is not item
        or type(leaf.use) is not parameters.NativeUse
        or leaf.use is not control.use
        or leaf.use.original is not item
        or leaf.use.slot is not None
        or leaf.use.parameter is not parameter
        or leaf.physical_type != parameters.parameter_physical(family, parameter.tag)
        or leaf.use.physical_type != leaf.physical_type
    ):
        return False
    nullable = parameter.value_type.nullability.value == "nullable"
    role = item.role.value
    if role in _COUNT_LOWER:
        low, high = _COUNT_LOWER[role], _COUNT_UPPER[family]
        expected = rows.Realization(
            "Int",
            {"kind": _COUNT_STORAGE[family]},
            False,
            {"kind": "int_range", "min": str(low), "max": str(high)},
            (low, high),
            binding=True,
            obligation="structural_count_interval",
        )
        if parameter.tag != "Int" or nullable:
            return False
    elif (role, parameter.tag) in {
        ("value", "Int"),
        ("value", "Float"),
        ("default", "Int"),
    }:
        expected = rows.parameter_realization(family, parameter.tag, nullable)
    else:
        return False
    return _same_realization(leaf.realization, expected) and _same_realization(
        control.realization, expected
    )


def _verify_window_column(request, column, window, export, columns, definitions, state):
    """Re-derive one window result column from the retained plan alone.

    Nothing here calls the construction path: every field is checked against the
    plan's own authority, so a builder that invented a function, a direction, a
    partition or a result port cannot certify itself.
    """

    plan = request.plan
    policies = windowing.window_policies(plan)
    uses = windowing.window_uses(plan)
    arguments = windowing.window_arguments(plan)
    if type(column) is not windowing.WindowColumn or column.window is not window:
        return False
    if export.source is not window.ref:
        return False
    function = windowing.function_identity(window)
    if function is None or function not in windowing.SPELLING:
        return False
    if column.function != function or column.selected is not (
        window.selected is not None
    ):
        return False
    aggregate = function in windowing.AGGREGATE
    paired = pairing.project_form(request) is not None
    if aggregate and request.family != "postgres" and not paired:
        return False
    policy = policies.get(window.ref)
    if policy is None:
        return False
    if windowing.unsupported_modifier(policy.modifiers) is not None:
        return False
    items = arguments.get(window.ref, ())
    low, high = windowing.ARITY[function]
    if (
        not low <= len(items) <= high
        or len(items) != len(window.arguments)
        or len(column.arguments) != len(items)
    ):
        return False
    # Independently recheck the selected native signature from retained
    # structural facts, before consuming any builder argument reconstruction.
    if request.family == "postgres":
        native_value = None
        minimum = 1
        if function == "ntile":
            native_value = policy.bucket_count
        elif function == "nth_value":
            native_value = policy.frame_value.position_fact.effective_value
        elif function in {"lag", "lead"} and any(
            item.role.value == "offset" for item in items
        ):
            native_value = policy.navigation.offset_fact.effective_value
            minimum = 0
        if native_value is not None and (
            type(native_value) is not int or not minimum <= native_value <= 2147483647
        ):
            return False
    # A placeholder's use (order, index) is checked by verify_row_parameters;
    # here the control takes the same use and re-derives everything else.
    native = parameters.occurrence_uses(
        tuple(a.parameter.use for a in column.arguments if a.parameter is not None)
    )
    expected, problem = windowing.independent_arguments(
        policy,
        items,
        uses.get(window.ref, ()),
        columns,
        family=request.family,
        native=native,
        paired=paired,
    )
    if expected is None or problem is not None:
        return False
    # An aggregate over a window keeps R13's argument law and casts (Q1).
    control_read = expected[0].read if aggregate and expected else None
    if aggregate and (
        (control_read is None) is bool(expected)
        or (control_read is None and function != "count")
        or windowing.aggregate_argument_problem(request.family, function, expected)
        is not None
    ):
        return False
    if column.argument_cast != (
        grouping.argument_cast(request.family, function, control_read)
        if function in {"sum", "avg"}
        else None
    ) or column.result_cast != (
        # MySQL sends a rank or bucket as BIGINT UNSIGNED; it is cast to SIGNED.
        "SIGNED"
        if request.family == "mysql"
        and function in {"row_number", "rank", "dense_rank", "ntile"}
        else {"sum": "pg_catalog.int8"}.get(function)
    ):
        return False
    for item, realized, control in zip(items, column.arguments, expected, strict=True):
        if (
            realized.position != control.position
            or realized.role != control.role
            or realized.literal != control.literal
            or (realized.read is None) is not (control.read is None)
            or (
                realized.read is not None
                and not _same_read(realized.read, control.read)
            )
            or (realized.parameter is None) is not (control.parameter is None)
            or (
                realized.parameter is not None
                and not _window_parameter_argument(
                    request, item, realized.parameter, control.parameter
                )
            )
        ):
            return False
    specification = column.specification
    if specification.parent is not None:
        return False
    named = policy.named_use
    referenced = None
    if named is None:
        if specification.symbol is not None:
            return False
    else:
        # The occurrence's own complete specification is the authority: the one
        # generated definition its symbol names must be that same specification,
        # not merely a definition of the same declaration.
        declaration = named.composed.base.target_declaration
        if declaration is None or specification.symbol is None:
            return False
        matches = [item for item in definitions if item.symbol is specification.symbol]
        if (
            len(matches) != 1
            or matches[0].named_use.composed.base.target_declaration is not declaration
            or matches[0].specification.symbol is not None
            or matches[0].specification.parent is not None
        ):
            return False
        referenced = matches[0].specification
    partitions = [
        u for u in uses.get(window.ref, ()) if u.role.value == "window_partition"
    ]
    orders = [u for u in uses.get(window.ref, ()) if u.role.value == "window_order"]
    try:
        frame_expected, offsets = _window_frame_expectation(policy)
    except ValueError:
        return False
    for candidate in (specification, *(() if referenced is None else (referenced,))):
        own = candidate is specification
        if len(candidate.partitions) != len(partitions) or len(candidate.orders) != len(
            orders
        ):
            return False
        for (binding, read), use in zip(candidate.partitions, partitions, strict=True):
            if (
                (own and binding is not policy.partitions[use.role_position])
                or not _same_read(read, columns[use.input])
                or not _order_key(read.realization, request.family)
            ):
                return False
        for item, use in zip(candidate.orders, orders, strict=True):
            binding = policy.orders[use.role_position]
            if (
                (own and item.binding is not binding)
                or item.direction != binding.effective_direction
                or item.direction not in {"asc", "desc"}
                or item.nulls is not None
                or not _same_read(item.read, columns[use.input])
                or not _order_key(item.read.realization, request.family)
            ):
                return False
        frame = candidate.frame
        if frame_expected is None:
            if frame is not None:
                return False
        elif (
            frame is None
            or (frame.unit, frame.start, frame.end) != frame_expected[:3]
            or frame.exclusion is not frame_expected[3]
            or windowing.frame_problem(frame, request.family) is not None
            or windowing.offset_range_problem(frame, candidate.orders) is not None
            or not _range_thresholds_exact(frame.unit, offsets, candidate.orders)
        ):
            return False
    if column.column.window is None or column.column.terminal is not export.ref:
        return False
    retained = windowing.result_value(window)
    if retained is None:
        return False
    try:
        # The control arguments read the verifier's own stage columns, so a
        # carrier's origin class is never taken from the artifact's own claim.
        realization = _window_result_realization(
            request.family, function, expected, retained
        )
    except ValueError:
        return False
    if not _same_realization(column.column.realization, realization):
        return False
    state["nodes"] += windowing.column_nodes(column)
    return True


def _verify_helper_carry(column, ordinal, helper, columns) -> bool:
    """A hidden ORDER helper: an exact carry of one pre-projection stage port.

    It is labelled as the closed projection stage's own column and is never a
    canonical export, so it can be read by ORDER BY without entering the
    visible tuple.
    """
    label = f"c{ordinal}"
    read = columns.get(helper.source)
    return (
        helper.canonical is None
        and read is not None
        and type(column) is RowCarryColumn
        and column.ordinal == ordinal
        and column.export is helper
        and column.input_port is helper.source
        and column.label == label
        and column.symbol.position == ordinal + 1
        and column.symbol.binding is helper.ref
        and column.symbol.name == label
        and _same_read(column.read, read)
        and _same_read(
            column.column,
            replace(read, position=ordinal, name=label, terminal=helper.ref),
        )
    )


def _verify_aggregate_projection(
    request, body, block, stage, projections, columns, state, *, terminals=None
):
    """The exact canonical visible mapping; a hidden determinant stays hidden."""
    exports = body.definition.original.exports
    if terminals is None:
        terminals = body.definition.terminals
    helpers = terminals[len(exports) :]
    if (
        body.aggregation is not None
        or len(body.columns) != len(exports) + len(helpers)
        or len(projections) != len(exports)
        or len(terminals) < len(exports)
        or body.terminals != terminals
    ):
        raise ValueError("aggregate projection denominator")
    for offset, (column, helper) in enumerate(
        zip(body.columns[len(exports) :], helpers, strict=True)
    ):
        if body.final or not _verify_helper_carry(
            column, len(exports) + offset, helper, columns
        ):
            raise ValueError("aggregate projection helper carry")
        state["symbols"].append(column.symbol)
    for position, (column, projection, export, terminal) in enumerate(
        zip(
            body.columns[: len(exports)],
            projections,
            exports,
            terminals[: len(exports)],
            strict=True,
        )
    ):
        read = columns.get(projection.input)
        if type(read) is unnesting.NestedRead:
            if (
                projection.block is not block.ref
                or projection.aggregation is not stage.ref
                or projection.export is not export.ref
                or not _same_carried_group(
                    request.plan,
                    column,
                    read,
                    export,
                    terminal,
                    position,
                    body.final,
                )
            ):
                raise ValueError("nested aggregate result projection")
            state["nodes"] += 2 * (len(column.carriers) - 1)
            state["symbols"].append(column.symbol)
            continue
        label = export.identity.name if body.final else f"c{position}"
        if (
            type(column) is not grouping.AggregateProjectionColumn
            or column.ordinal != position
            or column.projection is not projection
            or projection.block is not block.ref
            or projection.aggregation is not stage.ref
            or projection.export is not export.ref
            or column.export is not export
            or column.input_port is not projection.input
            or read is None
            or not _same_read(column.read, read)
            or column.label != label
            or column.symbol.position != position + 1
            or column.symbol.binding is not export.ref
            or column.symbol.name != label
            or not identifier_valid(label, request.family, label=body.final)
            or not identifier_valid(read.name, request.family)
            or not _same_read(
                column.column,
                rows.StageColumn(
                    position,
                    label,
                    terminal.ref,
                    read.realization,
                    field=read.field,
                    source_port=read.source_port,
                    literal=read.literal,
                    scope=read.scope,
                    aggregate=read.aggregate,
                    window=read.window,
                ),
            )
        ):
            raise ValueError("aggregate result projection")
        state["symbols"].append(column.symbol)


def _same_realization(actual, expected):
    return (
        type(actual) is rows.Realization
        and (actual.tag, actual.nullable) == (expected.tag, expected.nullable)
        and actual.storage == expected.storage
        and actual.domain == expected.domain
        and actual.proven_int_range == expected.proven_int_range
        and actual.binding is expected.binding
        and actual.obligation == expected.obligation
    )


@dataclass(frozen=True, slots=True, eq=False)
class _BlockScope:
    """The verifier's own image of one readable expression block use."""

    use: Any
    producer: Any
    source: Any


def _inline_body(unit) -> bool:
    """An inline let body: a stage or result body with no unit name that is
    not final (a capturing let's ORDER BY and LIMIT are its result body)."""
    return (
        type(unit) in (RowBody, resulting.RowResultBody)
        and unit.symbol is None
        and not unit.final
    )


def _captured_lets(plan) -> frozenset[Any]:
    """The lets with capture lines, inline at their one read, whatever it is."""
    return frozenset(c.inner for c in plan.captures)


def _inline_reads(unit):
    """The inline body one inline body scans, or None."""
    scan = unit.scan
    if type(scan) in (RowStageUse, resulting.RowResultUse) and _inline_body(scan.body):
        return scan.body
    return None


@dataclass(frozen=True, slots=True, eq=False)
class _CaptureImage:
    """The verifier's own image of one capture record's outer row scope."""

    capture: Any
    alias: Any
    reads: tuple[Any, ...]


def _block_scopes(request, definition, produced, source_refs, inline=frozenset()):
    """Each block use this definition reads, bound to its realized producer;
    an inline let is bound where its read is verified."""
    result = {}
    for use in request.plan.expression_block_uses:
        if use.consumer is not definition.original.ref or use.producer in inline:
            continue
        source = source_refs.get(use.producer)
        if source is not None:
            matches = tuple(
                s for s in request.sources if s.owner is source.source.owner
            )
            if len(matches) != 1:
                raise ValueError("block read source")
            result[use.ref] = _BlockScope(use, matches[0], source)
        else:
            producer = produced.get(use.producer)
            if producer is None:
                raise ValueError("block read producer")
            result[use.ref] = _BlockScope(use, producer, None)
    return result


def _block_scope_column(scope, column):
    """The realization of one output of a readable block, from the scope image."""
    if type(column) is not int:
        return None
    if scope.source is not None:
        fields = tuple(f for f in scope.producer.fields if f.ordinal == column)
        return None if len(fields) != 1 else rows.field_realization(fields[0])
    columns = scope.producer.columns
    if not 0 <= column < len(columns):
        return None
    return columns[column].column.realization


def _verify_block_membership(
    request, value, expression, columns, children, state, *, reference_type
):
    """``v [NOT] IN`` the one column of the block use's own realized producer."""
    expected = columns.get(getattr(expression, "use", None))
    target = value.target
    if (
        type(expression) is not row.ProjectSQLRelationMembership
        or value.original is not expression
        or value.kind != ("not_in" if expression.expression.negated else "in")
        or children.get(expression.ref, ()) != (expression.value,)
        or len(value.operands) != 1
        or rows.root_expression(value.operands[0]).ref is not expression.value
        or type(expected) is not _BlockScope
        or type(target) is not rows.SQLBlockTarget
        or target.use is not expected.use
        or expected.use.ref is not expression.use
        or expected.use.edge.column != 0
        or value.column != 0
        or target.producer is not expected.producer
        or target.source is not expected.source
        or target.symbol.binding is not expected.use.ref
        or target.symbol.position != 0
        or target.symbol.name != f"e{expected.use.ref.position}"
        or (rows.value_tag(expression), rows.value_nullable(expression))
        != ("Bool", True)
    ):
        raise ValueError("membership read")
    if expected.source is not None:
        fields = expected.producer.fields
        candidate = rows.field_realization(fields[0]) if len(fields) == 1 else None
    else:
        unit = expected.producer
        candidate = (
            unit.columns[0].column.realization
            if len(unit.columns) == 1
            and len(unit.cte_columns) == (0 if _inline_body(unit) else 1)
            else None
        )
    state["expressions"].append(expression)
    state["nodes"] += 1
    state["symbols"].append(target.symbol)
    state.setdefault("block_reads", []).append(expected.use)
    left = _verify_row_value(
        request,
        value.operands[0],
        expression.value,
        columns,
        children,
        state,
        reference_type=reference_type,
    )
    if candidate is None or left.tag != candidate.tag:
        raise ValueError("membership read column")
    checked, _ = rows.resolved_membership_realization(
        request.family, "Bool", True, (left, candidate), row_option_pair=False
    )
    if checked is None or not _same_realization(value.realization, checked):
        raise ValueError("membership read realization")
    # R01 (rows.mysql_float_memberships), read again from the plan: MySQL
    # emits a Float read of a let with capture lines only as a SELECT item,
    # unless emission derives as main (rows.AS_MAIN).
    if (
        request.family == "mysql"
        and not rows.AS_MAIN.get()
        and left.tag == "Float"
        and expected.use.producer in {c.inner for c in request.plan.captures}
        and getattr(expression.site, "role", None)
        is not row.ProjectSQLExpressionRole.SELECT
    ):
        raise ValueError("membership read correlated Float")
    return value.realization


def _verify_row_value(
    request,
    value,
    reference,
    columns,
    children,
    state,
    *,
    reference_type: rows.ReferenceNode = row.ProjectSQLReference,
):
    """Walk the supplied tree against retained operand links and stage ports."""
    plan = request.plan
    expression = plan.expressions[reference.position]
    if expression.ref is not reference:
        raise ValueError("expression identity")
    if type(value) is rows.SQLBlockRead and value.kind in ("in", "not_in"):
        return _verify_block_membership(
            request,
            value,
            expression,
            columns,
            children,
            state,
            reference_type=reference_type,
        )
    if type(value) is rows.SQLCapturedReference:
        # The independent capture image names the outer row of this read.
        scope = columns.get(getattr(expression, "capture", None))
        if (
            type(expression) is not row.ProjectSQLCapturedField
            or value.original is not expression
            or reference in children
            or type(scope) is not _CaptureImage
            or value.capture is not scope.capture
            or scope.capture.ref is not expression.capture
            or expression.position not in scope.capture.edge.fields
            or value.scope is not scope.alias
        ):
            raise ValueError("captured reference")
        column = scope.reads[scope.capture.edge.fields.index(expression.position)]
        tag, nullable = rows.value_tag(expression), rows.value_nullable(expression)
        expected = column.realization
        if expected.nullable != nullable and nullable is True:
            expected = replace(expected, nullable=True)
        if (
            not _same_read(value.column, column)
            or expected.tag != tag
            or expected.nullable != nullable
            or not _same_realization(value.realization, expected)
        ):
            raise ValueError("captured reference realization")
        state["expressions"].append(expression)
        state["nodes"] += 1
        return value.realization
    if type(value) is rows.SQLBlockRead:
        # The independent scope image names each readable block use's producer.
        expected = columns.get(getattr(expression, "use", None))
        target = value.target
        scalar = type(expression) is row.ProjectSQLRelationScalar
        any_value = type(expression) is row.ProjectSQLAny
        if (
            type(expression)
            not in {
                row.ProjectSQLRelationExists,
                row.ProjectSQLRelationScalar,
                row.ProjectSQLAny,
            }
            or value.original is not expression
            or value.kind != ("scalar" if scalar else "exists")
            or children.get(reference, ())
            != ((expression.predicate,) if any_value else ())
            or (value.predicate is not None) is not any_value
            or value.operands
            or type(expected) is not _BlockScope
            or type(target) is not rows.SQLBlockTarget
            or target.use is not expected.use
            or expected.use.ref is not expression.use
            or target.producer is not expected.producer
            or target.source is not expected.source
            or target.symbol.binding is not expected.use.ref
            or target.symbol.position != 0
            or target.symbol.name != f"e{expected.use.ref.position}"
            or value.column != (expected.use.edge.column if scalar else None)
        ):
            raise ValueError("block read")
        if scalar:
            # The read producer's own output realization, NULL for no row.
            read = _block_scope_column(expected, value.column)
            if read is None or (
                rows.value_tag(expression),
                rows.value_nullable(expression),
            ) != (read.tag, True):
                raise ValueError("scalar read")
            expected_realization = rows.Realization(
                read.tag, read.storage, True, read.domain, read.proven_int_range
            )
        elif (rows.value_tag(expression), rows.value_nullable(expression)) != (
            "Bool",
            False,
        ):
            raise ValueError("block read")
        else:
            expected_realization = rows.Realization(
                "Bool",
                {"kind": rows.BOOL_RESULT[request.family]},
                False,
                {"kind": "bool01"},
            )
        if not _same_realization(value.realization, expected_realization):
            raise ValueError("block read realization")
        state["expressions"].append(expression)
        state["nodes"] += 1
        state["symbols"].append(target.symbol)
        state.setdefault("block_reads", []).append(expected.use)
        if any_value:
            predicate = _verify_row_value(
                request,
                value.predicate,
                expression.predicate,
                {**columns, (expression.use, "any"): target.symbol},
                children,
                state,
                reference_type=reference_type,
            )
            if predicate.tag != "Bool":
                raise ValueError("ANY predicate type")
        return value.realization
    if type(value) is rows.SQLListOperation:
        return _verify_list_operation(
            request,
            value,
            expression,
            columns,
            children,
            state,
            reference_type=reference_type,
        )
    if type(value) is rows.SQLStageReference and (
        type(expression) is row.ProjectSQLElementReference
    ):
        # `o.f`: one element column of the list operation that reads it.
        operation = columns.get((expression.operation, "list"))
        group = (
            _original_collect(operation.read.group)
            if type(operation) is rows.SQLListOperation
            else None
        )
        position = expression.position
        if (
            value.original is not expression
            or reference in children
            or group is None
            or operation.original.ref is not expression.operation
            or operation.symbol is None
            or value.port is not expression.operation
            or value.scope is not operation.symbol
            or type(position) is not int
            or not 0 <= position < len(group.collect.children)
        ):
            raise ValueError("element reference")
        child = group.lateral.target.producer.columns[position].column
        expected = replace(
            child,
            position=position,
            name=f"c{position}",
            terminal=group.collect.children[position],
            scope=operation.symbol,
        )
        tag, nullable = rows.value_tag(expression), rows.value_nullable(expression)
        if expected.realization.nullable != nullable and nullable is True:
            expected = replace(
                expected, realization=replace(expected.realization, nullable=True)
            )
        if (
            not _same_read(
                value.column, replace(expected, realization=child.realization)
            )
            or (expected.realization.tag, expected.realization.nullable)
            != (tag, nullable)
            or not _same_realization(value.realization, expected.realization)
        ):
            raise ValueError("element reference realization")
        state["expressions"].append(expression)
        state["nodes"] += 1
        return value.realization
    if type(value) is rows.SQLStageReference:
        if type(expression) is row.ProjectSQLAnyReference:
            if value.original is not expression or reference in children:
                raise ValueError("ANY reference node")
            if expression.use is None:
                expected = columns.get(expression.port)
                port = expression.port
            else:
                scope = columns.get(expression.use)
                alias = columns.get((expression.use, "any"))
                if (
                    type(scope) is not _BlockScope
                    or type(alias) is not SQLSymbol
                    or alias.binding is not expression.use
                ):
                    raise ValueError("ANY lexical input")
                position = expression.position
                if type(position) is not int or position < 0:
                    raise ValueError("ANY field position")
                if scope.source is not None:
                    definitions = tuple(
                        d
                        for d in plan.bindings.definitions
                        if d.ref is scope.use.producer
                    )
                    fields = tuple(
                        f for f in scope.producer.fields if f.ordinal == position
                    )
                    if (
                        len(definitions) != 1
                        or len(fields) != 1
                        or position >= len(definitions[0].exports)
                    ):
                        raise ValueError("ANY source field")
                    port = definitions[0].exports[position].ref
                    realization = rows.field_realization(fields[0])
                    if realization is None:
                        raise ValueError("ANY source realization")
                    expected = rows.StageColumn(
                        position,
                        fields[0].column,
                        port,
                        realization,
                        field=fields[0],
                        source_port=port,
                        scope=alias,
                    )
                else:
                    producer = scope.producer
                    if position >= len(producer.columns):
                        raise ValueError("ANY output field")
                    port = producer.columns[position].column.terminal
                    name = (
                        producer.columns[position].label
                        if _inline_body(producer)
                        else producer.cte_columns[position].name
                    )
                    expected = replace(
                        producer.columns[position].column, name=name, scope=alias
                    )
            if (
                expected is None
                or value.port is not port
                or not _same_read(value.column, expected)
                or value.scope is not expected.scope
                or not _same_realization(value.realization, expected.realization)
                or (rows.value_tag(expression), rows.value_nullable(expression))
                != (expected.realization.tag, expected.realization.nullable)
            ):
                raise ValueError("ANY reference correspondence")
            state["expressions"].append(expression)
            state["nodes"] += 1
            return value.realization
        if (
            type(expression)
            not in {reference_type, plan_windows.ProjectSQLWindowReference}
            or value.original is not expression
            or value.port is not expression.port
            or reference in children
        ):
            raise ValueError("reference node")
        column = columns.get(expression.port)
        if column is None or not _same_read(value.column, column):
            raise ValueError("reference stage column")
        tag, nullable = rows.value_tag(expression), rows.value_nullable(expression)
        if (column.realization.tag, column.realization.nullable) != (tag, nullable):
            raise ValueError("reference type or NULL drift")
        if not _same_realization(value.realization, column.realization):
            raise ValueError("reference realization")
        if value.scope is not getattr(column, "scope", None):
            raise ValueError("reference scope")
        state["expressions"].append(expression)
        state["nodes"] += 1
        return value.realization
    if type(value) is rows.SQLParameterRead:
        if type(expression) is not row.ProjectSQLParameterRead:
            raise ValueError("parameter read node")
        parameter = expression.parameter
        tag, nullable = parameter.tag, rows.value_nullable(expression)
        use = value.use
        if (
            value.original is not expression
            or reference in children
            or not any(parameter is item for item in plan.parameters)
            or rows.value_tag(expression) != tag
            or type(nullable) is not bool
            or value.physical_type != parameters.parameter_physical(request.family, tag)
            or type(use) is not parameters.NativeUse
            or use.original is not expression
            or use.slot is not None
            or use.parameter is not parameter
            or use.physical_type != value.physical_type
        ):
            raise ValueError("parameter read correspondence")
        from pietto._project.query_parameters import declared_decimal

        # A Decimal carrier is re-read from the authored declaration.
        decimal = declared_decimal(parameter.declaration.type)
        if parameter.decimal != decimal or not _same_realization(
            value.realization,
            rows.parameter_realization(request.family, tag, nullable, decimal=decimal),
        ):
            raise ValueError("parameter read realization")
        state["expressions"].append(expression)
        state["nodes"] += 2
        return value.realization
    if type(value) is not rows.SQLOperation:
        if not _verify_value(
            request, value, expression, state["expressions"], state["value_nodes"]
        ):
            raise ValueError("constant chain")
        state["nodes"] += len(parameters.value_nodes(value))
        return rows.constant_realization(value, request.family)
    if value.original is not expression:
        raise ValueError("operation identity")
    expected_kind = {
        row.ProjectSQLIsNull: "null_test",
        row.ProjectSQLComparison: "comparison",
        row.ProjectSQLBetween: "between",
        row.ProjectSQLConditional: "conditional",
        row.ProjectSQLMembership: "membership",
        row.ProjectSQLCast: "cast",
        row.ProjectSQLScalarCall: "scalar_call",
        plan_aggregation.ProjectSQLAggregateArgumentCall: "scalar_call",
    }.get(type(expression))
    if type(expression) is row.ProjectSQLUnary:
        expected_kind = "not" if expression.expression.operator == "not" else "sign"
    if expected_kind is None:
        if type(expression) is not row.ProjectSQLBinary:
            raise ValueError("operator node")
        expected_kind = (
            "logical"
            if expression.expression.operator in rows.LOGICAL
            else "arithmetic"
        )
    if value.kind != expected_kind:
        raise ValueError("operator kind")
    links = children.get(reference, ())
    if len(links) != len(value.operands):
        raise ValueError("operand denominator")
    state["expressions"].append(expression)
    state["nodes"] += 1
    operands = []
    for link, operand in zip(links, value.operands, strict=True):
        if rows.root_expression(operand).ref is not link:
            raise ValueError("operand order")
        operands.append(
            _verify_row_value(
                request,
                operand,
                link,
                columns,
                children,
                state,
                reference_type=reference_type,
            )
        )
    expected = _row_realization(request, expression, tuple(operands), value.operands)
    if not _same_realization(value.realization, expected):
        raise ValueError("operator realization")
    return value.realization


def _verify_list_operation(
    request, value, expression, columns, children, state, *, reference_type
):
    """A list operation (S06) reads the independent image of its port's
    whole group and realizes its result from its operation alone."""
    reference = expression.ref
    expected_read = columns.get(getattr(expression, "port", None))
    operands = tuple(
        child
        for child in (
            getattr(expression, "body", None),
            getattr(expression, "condition", None),
        )
        if child is not None
    )
    if (
        type(expression) is not row.ProjectSQLListOperation
        or value.original is not expression
        or value.operation != expression.operation
        or value.port is not expression.port
        or request.family != "postgres"
        or not _same_nested_read(value.read, expected_read)
        or not value.read.arrays
        or children.get(reference, ()) != operands
        or len(value.operands) != len(operands)
    ):
        raise ValueError("list operation")
    tag, nullable = rows.value_tag(expression), rows.value_nullable(expression)
    if nullable is None:
        raise ValueError("list operation nullability")
    operation = expression.operation
    if operation == "len":
        if value.symbol is not None or operands or tag != "Int":
            raise ValueError("list length")
        maximum = (1 << 63) - 1
        expected = rows.Realization(
            "Int",
            {"kind": "pg_int8"},
            nullable,
            {"kind": "int_range", "min": "0", "max": str(maximum)},
            (0, maximum),
        )
    elif operation in ("sum", "any"):
        symbol = value.symbol
        if (
            type(symbol) is not SQLSymbol
            or symbol.position != 0
            or symbol.binding is not reference
            or symbol.name != rows.LIST_ALIAS
            or tag != ("Int" if operation == "sum" else "Bool")
            or expression.body is None
            or (operation == "any" and expression.condition is not None)
        ):
            raise ValueError("list reduction")
        low, high = -(1 << 63), (1 << 63) - 1
        expected = (
            rows.Realization(
                "Bool",
                {"kind": rows.BOOL_RESULT[request.family]},
                nullable,
                {"kind": "bool01"},
            )
            if operation == "any"
            else rows.Realization(
                "Int",
                {"kind": "pg_int8"},
                nullable,
                {"kind": "int_range", "min": str(low), "max": str(high)},
                (low, high),
            )
        )
    else:
        raise ValueError("list operation kind")
    if not _same_realization(value.realization, expected):
        raise ValueError("list operation realization")
    state["expressions"].append(expression)
    state["nodes"] += rows.list_node_count(value)
    scoped = {**columns, (reference, "list"): value}
    for position, (operand, child) in enumerate(
        zip(value.operands, operands, strict=True)
    ):
        realized = _verify_row_value(
            request,
            operand,
            child,
            scoped,
            children,
            state,
            reference_type=reference_type,
        )
        wanted = "Int" if operation == "sum" and position == 0 else "Bool"
        if realized.tag != wanted or (
            wanted == "Bool" and realized.domain.get("kind") != "bool01"
        ):
            raise ValueError("list operation operand")
    return value.realization


def _original_collect(column):
    """The one Collect authority beneath carried whole-group columns."""
    seen = set()
    while type(column) is resulting.ResultGroupColumn:
        if id(column) in seen:
            return None
        seen.add(id(column))
        column = column.group
    return column if type(column) is nested.CollectColumn else None


def _nested_group_read(column, *, position, port, scope):
    """Independently rebuild a non-scalar JOIN input's exact group read."""
    group = _original_collect(column)
    if group is None:
        return None
    children = tuple(
        item.column.realization for item in group.lateral.target.producer.columns
    )
    carriers: tuple[Any, ...] = getattr(column, "carriers", ())
    if len(carriers) != len(children) + 1:
        return None
    try:
        count = carriers[0][1]
        arrays = tuple(carrier[1] for carrier in carriers[1:])
    except (IndexError, TypeError):
        return None
    if not isinstance(count, str) or any(not isinstance(name, str) for name in arrays):
        return None
    return unnesting.NestedRead(position, port, scope, column, count, arrays, children)


def _same_nested_read(actual, expected):
    """Exact independent image of one whole-group JOIN input."""
    return (
        type(actual) is unnesting.NestedRead
        and type(expected) is unnesting.NestedRead
        and actual.position == expected.position
        and actual.port is expected.port
        and (
            actual.scope is expected.scope
            or type(actual.scope) is SQLSymbol
            and type(expected.scope) is SQLSymbol
            and actual.scope.position == expected.scope.position
            and actual.scope.name == expected.scope.name
            and actual.scope.binding is expected.scope.binding
        )
        and actual.group is expected.group
        and actual.count == expected.count
        and actual.arrays == expected.arrays
        and len(actual.children) == len(expected.children)
        and all(
            _same_realization(left, right)
            for left, right in zip(actual.children, expected.children, strict=True)
        )
    )


def _same_carried_group(
    plan, column, read, export, terminal, position, final, expression=None
):
    """Verify a whole-group image from exact plan children and its input."""
    if type(read) is not unnesting.NestedRead:
        return False
    group = _original_collect(read.group)
    if group is None:
        return False
    definitions = tuple(
        item for item in plan.bindings.definitions if item.ref is group.collect.producer
    )
    if len(definitions) != 1:
        return False
    children = definitions[0].exports
    if not _same(tuple(item.ref for item in children), tuple(group.collect.children)):
        return False
    label = export.identity.name if final else f"c{position}"
    labels = (
        (label, *(item.identity.name for item in children))
        if final
        else (label, *(f"c{position}_{i}" for i in range(len(children))))
    )
    expected = tuple(
        zip(
            (read.count, *read.arrays),
            labels,
            (export.ref, *group.collect.children),
            strict=True,
        )
    )
    source = replace(
        read.group.column, position=position, name=read.count, scope=read.scope
    )
    return (
        type(column) is resulting.ResultGroupColumn
        and column.ordinal == position
        and column.export is export
        and column.output is terminal
        and column.projection_port is read.port
        and column.group is group
        and column.stages == ()
        and column.expression is expression
        and type(column.symbol) is SQLSymbol
        and (column.symbol.position, column.symbol.name) == (position + 1, label)
        and column.symbol.binding is export.ref
        and column.label == label
        and _same_group_read(column.read, source)
        and _same_group_read(
            column.column,
            replace(source, name=label, terminal=terminal.ref, scope=None),
        )
        and len(column.carriers) == len(expected)
        and all(
            type(actual) is tuple
            and len(actual) == 3
            and actual[:2] == wanted[:2]
            and actual[2] is wanted[2]
            for actual, wanted in zip(column.carriers, expected, strict=True)
        )
    )


def _join_reads(
    request,
    original,
    uses_by_ref,
    source_refs,
    produced,
    by_join,
    ports,
    *,
    inline=None,
    unnest=None,
):
    """Independently rebuild one JOIN input's pre-match columns and alias;
    ``inline`` is the verified capturing let a LATERAL right input executes."""
    alias = ast.SQLSymbol(0, original.ref, f"m{original.ref.position}")
    reads = []
    producer: Any = None
    source_ref: Any = None
    use = None
    if original.binding_use is not None:
        use = uses_by_ref.get(original.binding_use)
        if use is None:
            raise ValueError("join input use")
        if use.original.producer in source_refs:
            source = source_refs[use.original.producer]
            bound = tuple(
                item for item in request.sources if item.owner is source.source.owner
            )
            if len(bound) != 1:
                raise ValueError("join input source mapping")
            producer = bound[0]
            source_ref = source.ref
            for position, reference in enumerate(original.ports):
                link = use.bindings[position]
                fields = tuple(
                    item
                    for item in producer.fields
                    if item.field is link.canonical.field
                )
                if len(fields) != 1 or link.terminal is not link.canonical:
                    raise ValueError("join input source field")
                realization = rows.field_realization(fields[0])
                if realization is None:
                    raise ValueError("join input representation")
                reads.append(
                    rows.StageColumn(
                        position,
                        fields[0].column,
                        link.canonical.ref,
                        realization,
                        field=fields[0],
                        source_port=link.canonical.ref,
                        scope=alias,
                    )
                )
        else:
            producer = produced.get(use.original.producer) if inline is None else inline
            if producer is None:
                raise ValueError("join input producer")
            for position, reference in enumerate(original.ports):
                produced = producer.columns[position]
                if type(produced) in (
                    nested.CollectColumn,
                    resulting.ResultGroupColumn,
                ):
                    read = _nested_group_read(
                        produced,
                        position=position,
                        port=ports[reference],
                        scope=alias,
                    )
                    if read is None:
                        raise ValueError("join input nested group")
                    reads.append(read)
                    continue
                column = produced.column
                if column.terminal is not use.bindings[position].terminal.ref:
                    raise ValueError("join input terminal")
                reads.append(
                    replace(column, position=position, name=f"c{position}", scope=alias)
                )
    else:
        producer = by_join.get(original.predecessor)
        if producer is None:
            raise ValueError("join predecessor")
        for position, reference in enumerate(original.ports):
            column = producer.columns[position]
            if column.port.ref is not ports[reference].source:
                raise ValueError("join predecessor port")
            if type(column) is resulting.ResultGroupColumn:
                read = _nested_group_read(
                    column, position=position, port=ports[reference], scope=alias
                )
                if read is None:
                    raise ValueError("join predecessor nested group")
                reads.append(read)
            elif type(column) is unnesting.WithheldPort:
                if column.read is None:
                    raise ValueError("join predecessor nested source")
                reads.append(
                    replace(
                        column.read,
                        position=position,
                        port=ports[reference],
                        scope=alias,
                    )
                )
            else:
                reads.append(
                    replace(
                        column.column,
                        position=position,
                        name=column.label,
                        scope=alias,
                    )
                )
    columns = []
    for position, reference in enumerate(original.ports):
        if unnest is not None and original.ordinal == 0 and reference is unnest.source:
            read = reads[position]
            if type(read) is not unnesting.NestedRead:
                raise ValueError("unnest nested source")
            columns.append(read)
            continue
        if type(reads[position]) is unnesting.NestedRead:
            columns.append(reads[position])
            continue
        realization, problem = joining.port_realization(
            ports[reference], reads[position], outer=False
        )
        if realization is None:
            raise ValueError("pre-match realization")
        columns.append(replace(reads[position], realization=realization))
    return alias, producer, use, tuple(columns), source_ref


def _verify_join_unit(request, unit, join, index, context, state):
    """Independent JOIN inventory, scopes, condition and published ports."""
    plan = request.plan
    if (
        type(unit) is not joining.JoinBody
        or unit.join is not join
        or unit.index != index
        or unit.symbol.name != f"p{index}"
        or unit.symbol.binding is not join.ref
        or join.kind not in joining.EXPECTED_ROWS
        or join.rows is not joining.EXPECTED_ROWS[join.kind]
        or unit.membership != joining.MEMBERSHIP.get(join.kind)
        or (unit.sentinel is None) != (unit.membership is None)
        or (unit.sentinel is not None and unit.sentinel is not join.ref)
    ):
        raise ValueError("join unit identity")
    inputs, ports, equalities = (
        context["inputs"],
        context["ports"],
        context["equalities"],
    )
    unnests = tuple(value for value in plan.unnests if value.join is join.ref)
    if len(unnests) > 1:
        raise ValueError("unnest inventory")
    unnest = unnests[0] if unnests else None
    if unnest is not None and _unnest_problems(request, unit, unnest):
        raise ValueError("unnest correspondence")
    state["nodes"] += joining_node_count(unit)
    available: dict[Any, Any] = {}
    if len(unit.inputs) != 2 or len(join.inputs) != 2:
        raise ValueError("join arity")
    for ordinal, (reference, item) in enumerate(
        zip(join.inputs, unit.inputs, strict=True)
    ):
        original = inputs[reference]
        if (
            type(item) is not joining.JoinInput
            or item.original is not original
            or item.ordinal != ordinal
            or original.ordinal != ordinal
            or item.ports != tuple(original.ports)
            or (original.producer is None) == (original.predecessor is None)
            or (original.binding_use is None) != (original.producer is None)
        ):
            raise ValueError("join input identity")
        inline = (
            context["lateral"](original, unit.inputs[0], item.producer)
            if ordinal and "lateral" in context
            else None
        )
        if unnest is not None and ordinal == 1:
            use = context["uses_by_ref"].get(original.binding_use)
            if use is None or use.original.producer is not unnest.definition:
                raise ValueError("unnest binding use")
            alias = ast.SQLSymbol(0, original.ref, f"m{original.ref.position}")
            producer, source_ref = item.producer, None
            nested_read: Any = unit.inputs[0].columns[
                unit.inputs[0].ports.index(unnest.source)
            ]
            if type(nested_read) is not unnesting.NestedRead:
                raise ValueError("unnest nested input")
            group = nested_read.group
            if type(group) is resulting.ResultGroupColumn:
                group = group.group
            children = tuple(
                column.column for column in group.lateral.target.producer.columns
            )
            columns = []
            for position, (reference_port, child, binding) in enumerate(
                zip(original.ports, children, use.bindings, strict=True)
            ):
                element = replace(
                    child,
                    position=position,
                    name=f"c{position}",
                    terminal=binding.terminal.ref,
                    scope=None,
                )
                if not _same_read(item.producer.columns[position].column, element):
                    raise ValueError("unnest element column")
                realization, problem = joining.port_realization(
                    ports[reference_port], element, outer=False
                )
                if realization is None:
                    raise ValueError("unnest pre-match realization")
                columns.append(replace(element, scope=alias, realization=realization))
        else:
            alias, producer, use, columns, source_ref = _join_reads(
                request,
                original,
                context["uses_by_ref"],
                context["source_refs"],
                context["produced"],
                context["by_join"],
                ports,
                inline=inline,
                unnest=unnest,
            )
        if (
            item.symbol.name != alias.name
            or item.symbol.binding is not original.ref
            or item.producer is not producer
            or item.use is not use
            or item.source is not source_ref
            or len(item.columns) != len(columns)
            or any(
                (
                    not _same_nested_read(actual, expected)
                    if type(expected) is unnesting.NestedRead
                    else not _same_read(actual, expected)
                )
                for actual, expected in zip(item.columns, columns, strict=True)
            )
            or any(column.scope is not item.symbol for column in item.columns)
        ):
            raise ValueError("join input columns")
        state["symbols"].append(item.symbol)
        for reference_port, column in zip(item.ports, item.columns, strict=True):
            available[reference_port] = column
    left, right = unit.inputs
    if len(unit.equalities) != len(join.equalities):
        raise ValueError("relationship equality denominator")
    for reference, item in zip(join.equalities, unit.equalities, strict=True):
        original = equalities[reference]
        if (
            type(item) is not joining.JoinEquality
            or item.original is not original
            or original.join is not join.ref
            or item.left_port is not original.left
            or item.right_port is not original.right
            or not _same_read(item.left, available[original.left])
            or not _same_read(item.right, available[original.right])
            or item.left_scope is not left.symbol
            or item.right_scope is not right.symbol
        ):
            raise ValueError("relationship equality image")
    if (unit.predicate is None) != (join.on is None):
        raise ValueError("match condition presence")
    if join.on is not None:
        local_reads = {
            expression.use
            for expression in plan.expressions
            if type(expression) is row.ProjectSQLAny
            and expression.site.block is join.ref
        }
        for block_use in plan.expression_block_uses:
            if block_use.ref not in local_reads:
                continue
            source = context["source_refs"].get(block_use.producer)
            if source is None:
                producer = context["produced"].get(block_use.producer)
                if producer is None:
                    raise ValueError("ANY producer scope")
            else:
                candidates = tuple(
                    s for s in request.sources if s.owner is source.source.owner
                )
                if len(candidates) != 1:
                    raise ValueError("ANY source scope")
                producer = candidates[0]
            available[block_use.ref] = _BlockScope(block_use, producer, source)
        realization = _verify_row_value(
            request,
            unit.predicate,
            join.on,
            available,
            context["children"],
            state,
            reference_type=row.ProjectSQLMatchReference,
        )
        if realization.tag != "Bool" or realization.domain.get("kind") != "bool01":
            raise ValueError("match condition root")
        site = join.site
        if site is None or plan.expressions[join.on.position].site is not site:
            raise ValueError("match condition site")
    if join.kind is AuthoredJoinKind.CROSS and (unit.equalities or unit.predicate):
        raise ValueError("cross join invented a condition")
    if join.kind is not AuthoredJoinKind.CROSS and not (
        unit.equalities or unit.predicate is not None
    ):
        raise ValueError("missing match condition")
    if join.kind is AuthoredJoinKind.FULL and (
        joining.full_admissible(join, unit.equalities, unit.predicate, request.family)
        is not None
    ):
        raise ValueError("full join outside its restricted domain")
    match = tuple(ports[reference] for reference in (*left.ports, *right.ports))
    expected = len(left.ports) if unit.membership is not None else len(match)
    if len(join.outputs) != expected or len(unit.columns) != expected:
        raise ValueError("join output arity")
    carriers = (*left.columns, *right.columns)
    rejected = joining.null_rejected_ports(join, unit.equalities, unit.predicate)
    match_refs = (*left.ports, *right.ports)
    for position, (reference, column) in enumerate(
        zip(join.outputs, unit.columns, strict=True)
    ):
        port = ports[reference]
        scalar = carriers[position]
        if type(scalar) is unnesting.NestedRead:
            group = _original_collect(scalar.group)
            if group is None:
                raise ValueError("nested join source")
            try:
                from pietto._project.project_sql_plan_nested import collect_of

                retained = (
                    any(
                        block.definition is join.definition
                        and block.kind.value != "projection"
                        for block in plan.blocks
                    )
                    or any(
                        value.field.evidence.resolved_type.nested is not None
                        and collect_of(plan, value.ref).ref is group.collect.ref
                        for value in plan.exports
                    )
                    or any(
                        value.owner is join.definition
                        and value.field.evidence.resolved_type.nested is not None
                        and collect_of(plan, value.ref).ref is group.collect.ref
                        for value in plan.all_exports
                    )
                    or any(
                        value.collect is group.collect.ref
                        and value.join is not join.ref
                        and value.join not in context["by_join"]
                        for value in plan.unnests
                    )
                )
            except (AttributeError, TypeError, ValueError):
                raise ValueError("nested join retention") from None
            if not retained:
                if (
                    type(column) is not unnesting.WithheldPort
                    or column.position != position
                    or column.port is not port
                    or (
                        column.read is not None
                        and not _same_nested_read(column.read, scalar)
                    )
                ):
                    raise ValueError("unexpected withheld join output")
                continue
            labels = (
                f"c{position}",
                *(f"c{position}_{i}" for i in range(len(scalar.arrays))),
            )
            subjects = (port.ref, *group.collect.children)
            source = replace(
                scalar.group.column,
                position=position,
                name=scalar.count,
                scope=scalar.scope,
            )
            if (
                type(column) is not resulting.ResultGroupColumn
                or column.position != position
                or column.port is not port
                or column.export is not port
                or column.projection_port is not scalar.port
                or not _same_group_read(column.read, source)
                or column.output is not port
                or column.label != labels[0]
                or column.symbol.position != position + 1
                or column.symbol.binding is not port.ref
                or column.symbol.name != labels[0]
                or not _same_group_read(
                    column.column,
                    replace(
                        source,
                        name=labels[0],
                        terminal=port.ref,
                        scope=None,
                    ),
                )
                or column.group is not group
                or column.expression is not None
                or len(column.carriers) != len(labels)
                or any(
                    actual[0] != read or actual[1] != label or actual[2] is not subject
                    for actual, read, label, subject in zip(
                        column.carriers,
                        (scalar.count, *scalar.arrays),
                        labels,
                        subjects,
                        strict=True,
                    )
                )
                or port.source is not scalar.port.ref
                or port.kind is not ProjectSQLJoinPortKind.OUTPUT
                or port.block is not join.ref
                or port.position != position
            ):
                raise ValueError("nested join output")
            state["symbols"].append(column.symbol)
            continue
        if type(column) is unnesting.WithheldPort:
            raise ValueError("unexpected withheld join output")
        if not isinstance(scalar, rows.StageColumn):
            raise ValueError("non-scalar published JOIN output")
        realization, problem = joining.port_realization(
            port,
            scalar,
            outer=True,
            proved=match_refs[position] in rejected,
        )
        if (
            realization is None
            or type(column) is not joining.JoinColumn
            or column.position != position
            or column.port is not port
            or column.match is not match[position]
            or port.source is not match[position].ref
            or port.kind is not ProjectSQLJoinPortKind.OUTPUT
            or port.block is not join.ref
            or port.position != position
            or column.label != f"c{position}"
            or column.symbol.position != position + 1
            or column.symbol.binding is not port.ref
            or column.symbol.name != column.label
            or not _same_read(column.read, carriers[position])
            or column.scope is not carriers[position].scope
            or not _same_realization(column.column.realization, realization)
            or column.column.terminal is not port.ref
            or column.column.name != column.label
            or tuple(port.nulling) != tuple(port.field.nulling_joins)
        ):
            raise ValueError("join output column")
        state["symbols"].append(column.symbol)
    published = tuple(
        column for column in unit.columns if type(column) is not unnesting.WithheldPort
    )
    if len(unit.cte_columns) != len(published):
        raise ValueError("join cte columns")
    for position, (symbol, column) in enumerate(
        zip(unit.cte_columns, published, strict=True)
    ):
        if (
            symbol.position != column.position
            or symbol.binding is not column.port.ref
            or symbol.name != column.label
        ):
            raise ValueError("join cte column symbol")
    state["symbols"].extend((unit.symbol, *unit.cte_columns))


def joining_node_count(unit) -> int:
    """This unit's own structural nodes; its condition is counted by the walk."""
    total = 4 + 3 * len(unit.columns) + 2 * len(unit.equalities)
    total += 3 * sum(
        len(column.carriers) - 1
        for column in unit.columns
        if type(column) is resulting.ResultGroupColumn
    )
    total += sum(
        4 + 4 * len(item.producer.arrays)
        for item in unit.inputs
        if type(item.producer) is unnesting.UnnestRows
    )
    if unit.membership is not None:
        total += 3
    return total


def _result_ports(plan):
    grouped: dict[tuple[Any, Any], list[Any]] = {}
    for port in plan.result_ports:
        grouped.setdefault((port.boundary, port.role), []).append(port)

    def ordered(boundary, role):
        items = sorted(grouped.get((boundary, role), ()), key=lambda p: p.position)
        if [p.position for p in items] != list(range(len(items))):
            raise ValueError("result port positions")
        return tuple(items)

    return ordered


def _result_carrier(entry, boundary, order) -> str:
    """Independently classify the ORDER carrier from the entry's own authority."""
    from pietto._project.project_final_outputs import ProjectRelationOrdering
    from pietto._project.project_ir_properties import (
        ProjectIRProvidedRelationOrdering,
    )
    from pietto._project.project_query_block_ir import (
        ProjectIRCompletedQueryBlockOutput,
        ProjectIRReboundExistingOutput,
    )

    source = order.source
    if type(source) is not ProjectRelationOrdering or source.inputs is None:
        raise ValueError("relation ordering authority")
    properties = boundary.properties
    if type(entry) is ProjectIRCompletedQueryBlockOutput:
        if (
            boundary.operator.evidence is not source
            or properties.ordering is not source
        ):
            raise ValueError("completed ORDER carrier")
        return resulting.COMPLETED
    active = entry.active_properties.ordering
    if (
        type(active) is not ProjectIRProvidedRelationOrdering
        or active.output is not entry.active_output
        or active.items is not source.clause.items
    ):
        raise ValueError("active ORDER authority")
    if type(entry) is ProjectIRReusedEffectiveOutput:
        stage = entry.semantic_entry.fragment.property_stage
        provided = [
            p
            for p in stage.provided
            if type(p) is ProjectIRProvidedRelationOrdering
            and p.output.occurrence.producer is boundary.operator.node
        ]
        if (
            properties is not stage
            or len(provided) != 1
            or provided[0].items is not source.clause.items
        ):
            raise ValueError("ordinary ORDER carrier")
        return resulting.ORDINARY
    if type(entry) is ProjectIRReboundExistingOutput:
        provided = properties.ordering
        if (
            type(provided) is not ProjectIRProvidedRelationOrdering
            or provided.items is not source.clause.items
            or provided.output is not properties.relational.output
            or all(properties is not p for p in entry.row_properties)
            or entry.active_output is entry.semantic_entry.output
        ):
            raise ValueError("rebound ORDER carrier")
        return resulting.REBOUND
    raise ValueError("ORDER carrier")


def _same_order_expression(left, right):
    """Independently match a computed ORDER key to a visible projection."""
    if type(left) not in _KNOWN_EXPRESSIONS or type(right) not in _KNOWN_EXPRESSIONS:
        raise ValueError("Unknown ORDER expression")
    if type(left) is not type(right):
        return False
    if type(left) is NameExpr:
        return left.name == right.name
    if type(left) is DottedNameExpr:
        return left.parts == right.parts
    if type(left) is LiteralExpr:
        return type(left.value) is type(right.value) and left.value == right.value
    if type(left) is ast_nodes.ParameterRefExpr:
        # Matching only: one header parameter is one value, never a new use.
        return (left.name, left.ordinal) == (right.name, right.ordinal)
    if type(left) is UnaryExpr:
        return left.operator == right.operator and _same_order_expression(
            left.operand, right.operand
        )
    if type(left) in {BinaryExpr, ComparisonExpr}:
        return (
            left.operator == right.operator
            and _same_order_expression(left.left, right.left)
            and _same_order_expression(left.right, right.right)
        )
    if type(left) is IsNullExpr:
        return left.negated == right.negated and _same_order_expression(
            left.value, right.value
        )
    if type(left) is BetweenExpr:
        return (
            _same_order_expression(left.value, right.value)
            and _same_order_expression(left.lower, right.lower)
            and _same_order_expression(left.upper, right.upper)
        )
    if type(left) is CallExpr:
        return (
            _same_order_expression(left.callee, right.callee)
            and len(left.arguments) == len(right.arguments)
            and all(
                _same_order_expression(a, b)
                for a, b in zip(left.arguments, right.arguments, strict=True)
            )
        )
    if type(left) is ConditionalExpr:
        return (
            _same_order_expression(left.when_true, right.when_true)
            and _same_order_expression(left.condition, right.condition)
            and _same_order_expression(left.when_false, right.when_false)
        )
    if type(left) is MembershipExpr:
        return (
            left.negated == right.negated
            and _same_order_expression(left.value, right.value)
            and len(left.options) == len(right.options)
            and all(
                _same_order_expression(a, b)
                for a, b in zip(left.options, right.options, strict=True)
            )
        )
    if type(left) is CastExpr:
        return left.target == right.target and _same_order_expression(
            left.value, right.value
        )
    return False


def _computed_order_inputs_visible(root, expressions, previous, plan) -> bool:
    """Independently require every computed key leaf to be result-visible."""
    pending = [root]
    seen = set()
    while pending:
        node = pending.pop()
        if node is None or node.ref in seen:
            return False
        seen.add(node.ref)
        if node.use is not None:
            if not any(
                type(column) is RowValueColumn
                and _same_order_expression(
                    plan.expressions[column.expression.position].expression,
                    node.expression,
                )
                for column in previous.columns
            ):
                return False
            continue
        pending.extend(expressions.get(ref) for ref in node.operands)
    return True


def _verify_result_body(
    request,
    body,
    definition,
    boundaries,
    position,
    previous,
    last,
    state,
    *,
    inline=False,
):
    """Independent result-boundary correspondence from the retained plan alone.

    The visible tuple, the DISTINCT quotient, every ORDER key's exact port and
    direction, the static LIMIT and the terminal image are re-derived here from
    the plan collections; the builder's own walk is never reused. ``inline``:
    a capturing let's ORDER BY and LIMIT, an unnamed body over its unnamed
    projection inside its read, at ``position`` = the let's block count.
    """
    plan = request.plan
    family = request.family
    entry = definition.original.entry
    exports = definition.original.exports
    authored = entry.owner.definition
    kinds = resulting.KINDS
    roles = resulting.ROLES
    if (
        type(body) is not resulting.RowResultBody
        or body.definition is not definition
        or body.boundaries != tuple(boundaries)
        or body.index != position
        or body.final != last
        or body.final != (entry.owner is plan.scope.selected_owner)
        or type(previous) is not RowBody
        or previous.definition is not definition
        or previous.block.kind.value != "projection"
        or previous.final
        or (previous.symbol is None) is not inline
        or (inline and (last or definition.original.ref not in _captured_lets(plan)))
    ):
        raise ValueError("result body placement")
    scan = body.scan
    first = boundaries[0]
    if (
        type(scan) is not resulting.RowResultUse
        or scan.body is not previous
        or scan.boundary is not first
        or scan.symbol.position != 0
        or scan.symbol.binding is not first.ref
        or scan.symbol.name != f"t{first.ref.position}"
    ):
        raise ValueError("result scan")
    state["symbols"].append(scan.symbol)
    ordered = _result_ports(plan)
    carried = ordered(previous.block.ref, roles.PROJECTION)
    if len(carried) != len(previous.columns) or previous.terminals != carried:
        raise ValueError("result projection inventory")
    reads: dict[Any, tuple[Any, Any]] = {}
    for port, column in zip(carried, previous.columns, strict=True):
        if column.column.terminal is not port.ref or port.definition is not (
            definition.original.ref
        ):
            raise ValueError("result projection port")
        reads[port.ref] = (port, column.column)
    traces: dict[Any, tuple[Any, ...]] = {
        port.ref: () for port in carried if port.canonical is not None
    }
    seen: set[Any] = set()
    predecessor = previous.block.ref
    distinct = order = limit = None
    for index, boundary in enumerate(boundaries):
        if (
            boundary.definition is not definition.original.ref
            or boundary.position != index
            or boundary.predecessor is not predecessor
            or boundary.kind not in set(kinds)
            or boundary.kind in seen
        ):
            raise ValueError("result boundary chain")
        seen.add(boundary.kind)
        inputs = ordered(boundary.ref, roles.INPUT)
        outputs = ordered(boundary.ref, roles.OUTPUT)
        if len(inputs) != len(carried) or any(
            port.source is not previous_port.ref
            or port.canonical is not previous_port.canonical
            or port.key is not previous_port.key
            or port.definition is not definition.original.ref
            for port, previous_port in zip(inputs, carried, strict=True)
        ):
            raise ValueError("result boundary inputs")
        visible = tuple(port for port in inputs if port.canonical is not None)
        if (
            len(outputs) != len(visible)
            or any(
                port.source is not previous_port.ref
                or port.canonical is not previous_port.canonical
                for port, previous_port in zip(outputs, visible, strict=True)
            )
            or tuple(port.canonical for port in visible) != tuple(exports)
        ):
            raise ValueError("result boundary outputs")
        for port, previous_port in zip(inputs, carried, strict=True):
            reads[port.ref] = reads[previous_port.ref]
            if previous_port.ref in traces:
                traces[port.ref] = traces[previous_port.ref]
        fields_by_input: dict[Any, Any] = {}
        if boundary.kind is kinds.DISTINCT:
            (value,) = tuple(d for d in plan.distincts if d.boundary is boundary.ref)
            fields = sorted(
                (f for f in plan.quotient_fields if f.distinct is value.ref),
                key=lambda f: f.position,
            )
            if (
                distinct is not None
                or len(visible) != len(inputs)
                or len(fields) != len(inputs)
                or tuple(f.ref for f in fields) != tuple(value.fields)
                or any(
                    f.position != i
                    or f.input is not inputs[i].ref
                    or f.output is not outputs[i].ref
                    or f.canonical is not exports[i]
                    or f.equivalence.reason is not None
                    or (
                        # A nested DISTINCT field (D73.05) on PostgreSQL.
                        family != "postgres"
                        if type(previous.columns[i]) is resulting.ResultGroupColumn
                        else type(previous.columns[i]) is nested.CollectColumn
                        or resulting.distinct_problem(
                            family, reads[inputs[i].ref][1].realization
                        )
                        is not None
                    )
                    for i, f in enumerate(fields)
                )
            ):
                raise ValueError("distinct quotient")
            if distinct is not None:
                raise ValueError("distinct image")
            distinct = body.distinct
            if (
                type(distinct) is not resulting.ResultDistinct
                or distinct.distinct is not value
                or distinct.boundary is not boundary
                or distinct.fields != tuple(fields)
            ):
                raise ValueError("distinct image")
            fields_by_input = {
                port.ref: f for port, f in zip(inputs, fields, strict=True)
            }
            state["nodes"] += 1
        elif boundary.kind is kinds.ORDER:
            (value,) = tuple(o for o in plan.orders if o.boundary is boundary.ref)
            carrier = _result_carrier(entry, boundary, value)
            items = sorted(
                (i for i in plan.order_items if i.ordering is value.ref),
                key=lambda i: i.position,
            )
            hidden = {h.item for h in plan.hidden_order_requirements}
            if order is not None or type(body.order) is not resulting.ResultOrder:
                raise ValueError("order image")
            order = body.order
            if (
                order.order is not value
                or order.boundary is not boundary
                or order.carrier != carrier
                or tuple(i.ref for i in items) != tuple(value.items)
                or len(order.items) != len(items)
                or not items
            ):
                raise ValueError("order inventory")
            expressions = {e.ref: e for e in plan.order_expressions}
            uses = {u.ref: u for u in plan.order_uses}
            by_ref = {port.ref: port for port in inputs}
            for position_, (item, realized) in enumerate(
                zip(items, order.items, strict=True)
            ):
                root = expressions.get(item.expression)
                use = None if root is None or root.use is None else uses.get(root.use)
                computed_position = None
                if root is not None and (root.use is None or root.operands):
                    matches = tuple(
                        index
                        for index, column in enumerate(previous.columns)
                        if type(column) is RowValueColumn
                        and _same_order_expression(
                            plan.expressions[column.expression.position].expression,
                            item.source.expression,
                        )
                    )
                    if len(matches) == 1:
                        computed_position = matches[0]
                if computed_position is not None and not _computed_order_inputs_visible(
                    root, expressions, previous, plan
                ):
                    computed_position = None
                if (
                    type(realized) is not resulting.ResultOrderItem
                    or realized.item is not item
                    or realized.position != position_
                    or item.position != position_
                    or item.value is not item.expression
                    or item.ref in hidden
                    or root is None
                    or root.item is not item.ref
                    or root.expression is not item.source.expression
                    or (
                        computed_position is None
                        and (
                            root.operands != ()
                            or use is None
                            or use.item is not item.ref
                            or use.scope is not boundary.ref
                            or use.requirement is not None
                            or use.source.expression is not root.expression
                        )
                    )
                    or realized.expression is not root
                    or realized.use is not use
                    or (
                        computed_position is None
                        and (
                            use is None
                            or not use.ports
                            or any(ref not in by_ref for ref in use.ports)
                        )
                    )
                ):
                    raise ValueError("order item authority")
                if computed_position is not None:
                    port = inputs[computed_position]
                else:
                    assert use is not None
                    port = min(
                        (by_ref[ref] for ref in use.ports),
                        key=lambda p: p.position,
                    )
                read = reads[port.ref][1]
                direction = item.source.direction.value
                if (
                    realized.port is not port
                    or not _same_read(realized.read, read)
                    or realized.direction != direction
                    or direction not in {"asc", "desc"}
                    or (
                        item.source.item.direction is not None
                        and item.source.item.direction != direction
                    )
                    or realized.nulls is not None
                    or realized.carrier != carrier
                    or not (
                        _order_key(read.realization, request.family)
                        or _float_carrier(read.realization, request.family)
                    )
                    # A Float orders by real value on both targets, where
                    # MySQL still refuses its DISTINCT.
                    or read.realization.tag != "Float"
                    and resulting.distinct_problem(request.family, read.realization)
                    is not None
                    or rows.value_tag(item.source) != read.realization.tag
                ):
                    raise ValueError("order item binding")
                state["nodes"] += 1
        else:
            (value,) = tuple(
                v for v in plan.result_limits if v.boundary is boundary.ref
            )
            if limit is not None:
                raise ValueError("limit image")
            limit = body.limit
            if (
                type(limit) is not resulting.ResultLimit
                or limit.limit is not value
                or limit.boundary is not boundary
                or value.clause is not authored.limit_clause
                or value.literal is not value.clause.expression
                or type(value.value) is not int
                or isinstance(value.value, bool)
                or limit.value != value.value
                or value.value != value.literal.value
                or not 0 <= value.value <= value.maximum
                or value.row_count_upper_bound != value.value
            ):
                raise ValueError("static limit")
            state["nodes"] += 1
        for port, previous_port in zip(outputs, visible, strict=True):
            reads[port.ref] = reads[previous_port.ref]
            traces[port.ref] = (
                *traces[previous_port.ref],
                (boundary, previous_port, port, fields_by_input.get(previous_port.ref)),
            )
        carried = outputs
        predecessor = boundary.ref
    if (body.distinct is None) != (distinct is None) or (
        (body.order is None) != (order is None)
        or (body.limit is None) != (limit is None)
    ):
        raise ValueError("result stage denominator")
    # A terminal some Collect reads without DISTINCT carries one private
    # ordinal: ROW_NUMBER over exactly its verified ORDER items (D-S08-2).
    value = body.ordinal
    collected = any(c.producer is definition.original.ref for c in plan.collects)
    if (value is not None) != (collected and distinct is None):
        raise ValueError("collect ordinal placement")
    if value is not None:
        assert order is not None
        width = len(body.columns)
        if (
            type(value) is not nested.CollectOrdinal
            or value.order is not order
            or value.scope is not scan.symbol
            or value.symbol.position != width
            or value.symbol.binding is not order.order.ref
            or value.symbol.name != f"c{width}"
            or len(value.keys) != len(order.items)
            or any(
                key[0] is not item
                or key[1] != item.read.name
                or key[2] != item.direction
                for key, item in zip(value.keys, order.items, strict=True)
            )
        ):
            raise ValueError("collect ordinal")
        state["symbols"].append(value.symbol)
        state["nodes"] += 1 + len(value.keys)
    if (
        carried != tuple(definition.terminals)
        or body.terminals != carried
        or len(body.columns) != len(carried)
        or len(carried) != len(exports)
    ):
        raise ValueError("result terminal inventory")
    for ordinal, (column, port, export) in enumerate(
        zip(body.columns, carried, exports, strict=True)
    ):
        projection_port, read = reads[port.ref]
        label = export.identity.name if body.final else f"c{ordinal}"
        trace = traces[port.ref]
        # A nested group is carried whole: its read is the projection's
        # Collect column itself, which has no scalar realization.
        group = type(column) is resulting.ResultGroupColumn
        if group and (
            # A DISTINCT body compares a nested group on PostgreSQL (D73.05).
            (body.distinct is not None and request.family != "postgres")
            or _collect_group_problems(request, body, column)
            or column.read is not read
            or column.column.realization is not None
            or (column.column.position, column.column.name) != (ordinal, label)
            or column.column.terminal is not port.ref
        ):
            raise ValueError("result group")
        if (
            type(column)
            is not (resulting.ResultGroupColumn if group else resulting.ResultColumn)
            or column.ordinal != ordinal
            or column.export is not export
            or port.canonical is not export
            or column.projection_port is not projection_port
            or column.output is not port
            or not (group or _same_read(column.read, read))
            or not (
                group
                or _same_read(
                    column.column,
                    replace(read, position=ordinal, name=label, terminal=port.ref),
                )
            )
            or column.label != label
            or column.symbol.position != ordinal + 1
            or column.symbol.binding is not export.ref
            or column.symbol.name != label
            or not identifier_valid(label, family, label=body.final)
            or not identifier_valid(read.name, family)
            or len(column.stages) != len(trace)
            or any(
                type(stage) is not resulting.ResultStage
                or stage.boundary is not expected[0]
                or stage.input_port is not expected[1]
                or stage.output_port is not expected[2]
                or stage.quotient_field is not expected[3]
                for stage, expected in zip(column.stages, trace, strict=True)
            )
        ):
            raise ValueError("result column")
        state["symbols"].append(column.symbol)
        if type(column) is resulting.ResultGroupColumn:
            state["nodes"] += len(column.carriers) - 1
    if inline:
        # An inline body's own structure counts like any other body.
        state["nodes"] += 3 + 2 * len(body.columns)
    _verify_body_scope(body, position, state, inline=inline)


def _set_column_realization(kind, quantifier, column, reads, evidence):
    """Independently re-derive one SET output's realization from operand reads."""
    return resolved_set_column_realization(
        kind,
        quantifier,
        setting.NULLABILITY[column.source.nullability],
        reads,
        tuple(item.reason for item in evidence),
    )


def resolved_set_column_realization(
    kind, quantifier, expected_nullability, reads, equivalence_reasons
):
    """Independent original R22 check over resolved operand evidence."""
    from pietto.ast_nodes import SetOperationKind as Kind
    from pietto.ast_nodes import SetOperationQuantifier as Quantifier

    tags = {read.realization.tag for read in reads}
    if len(tags) != 1:
        raise ValueError("set column tags")
    (tag,) = tags
    union_all = (kind, quantifier) == (Kind.UNION, Quantifier.ALL)
    if tag not in {"Int", "Bool", "Text", "Decimal", "Float"} and not (
        kind is Kind.UNION and tag == "Timestamp"
    ):
        raise ValueError("set comparison domain")
    if (
        tag == "Float"
        and not union_all
        and not all(
            _float_carrier(read.realization, "postgres", distribution=True)
            for read in reads
        )
    ):
        raise ValueError("set comparison domain")
    if not union_all and any(reason is not None for reason in equivalence_reasons):
        raise ValueError("set equivalence evidence")
    first = reads[0].realization
    storage = first.storage
    domain = dict(first.domain)
    proofs = []
    if tag == "Int":
        kinds = {r.realization.storage["kind"] for r in reads}
        # On MySQL a my_signed_int joins SMALLINT, INT or BIGINT operands of one
        # width as itself, in any order; MySQL types the column BIGINT.
        if "my_signed_int" in kinds and kinds <= {
            "my_signed_int",
            "my_smallint",
            "my_int",
            "my_bigint",
        }:
            kinds.discard("my_signed_int")
            storage = {"kind": "my_signed_int"}
        widths = {rows.INT_WIDTHS.get(kind) for kind in kinds}
        bounds = [rows.int_bounds(r.realization) for r in reads]
        proofs = [rows.proven_int_bounds(r.realization) for r in reads]
        if None in widths or len(widths) > 1 or any(b is None for b in bounds):
            raise ValueError("set int width")
        low = min(b[0] for b in bounds if b is not None)
        high = max(b[1] for b in bounds if b is not None)
        domain = {"kind": "int_range", "min": str(low), "max": str(high)}
    else:
        if any(r.realization.storage != storage for r in reads):
            raise ValueError("set storage")
        if tag == "Text":
            keys = ("encoding", "collation", "padding")
            if (
                len({tuple(r.realization.domain.get(k) for k in keys) for r in reads})
                != 1
            ):
                raise ValueError("set text domain")
            domain["max_characters"] = max(
                int(r.realization.domain.get("max_characters", 0)) for r in reads
            )
        elif tag == "Decimal":
            pairs = {
                (
                    r.realization.domain.get("precision"),
                    r.realization.domain.get("scale"),
                )
                for r in reads
            }
            if len(pairs) != 1 or None in next(iter(pairs)):
                raise ValueError("set decimal parameters")
        elif any(r.realization.domain != first.domain for r in reads):
            raise ValueError("set domain")
    states = tuple(r.realization.nullable for r in reads)
    if kind is Kind.EXCEPT:
        nullable = states[0]
    elif kind is Kind.INTERSECT and False in states:
        nullable = False
    elif all(state is False for state in states):
        nullable = False
    elif "unknown" in states:
        nullable = "unknown"
    else:
        nullable = True
    expected = expected_nullability
    if nullable != expected:
        raise ValueError("set nullability")
    proof = (
        None
        if tag != "Int" or any(b is None for b in proofs)
        else (
            min(b[0] for b in proofs if b is not None),
            max(b[1] for b in proofs if b is not None),
        )
    )
    return rows.Realization(tag, storage, nullable, domain, proof)


def _verify_set_unit(request, unit, definition, body, position, produced, last, state):
    """Independent SET correspondence from the retained plan alone.

    The operand inventory, each operand's complete terminal read, the
    positional column map, every output's realization and the terminal image
    are re-derived here from the plan collections; the builder's walk and the
    renderer are never reused.
    """
    plan = request.plan
    family = request.family
    exports = definition.original.exports
    uses_by_ref = {u.original.ref: u for u in request.layout.uses}
    source_refs = {source.ref: source for source in plan.sources}
    if (
        type(unit) is not setting.SetBody
        or unit.definition is not definition
        or unit.body is not body
        or unit.index != position
        or unit.final != last
        or unit.final != (definition.original.entry.owner is plan.scope.selected_owner)
        or unit.kind is not body.kind
        or unit.quantifier is not body.quantifier
        or body.fold != "source_order_left_fold"
        or unit.predicate is not None
        or unit.aggregation is not None
        or unit.window is not None
    ):
        raise ValueError("set unit placement")
    operands = sorted(
        (o for o in plan.set_operands if o.body is body.ref), key=lambda o: o.position
    )
    inputs = {i.ref: i for i in plan.set_inputs}
    columns = sorted(
        (c for c in plan.set_columns if c.body is body.ref), key=lambda c: c.position
    )
    if (
        tuple(o.ref for o in operands) != tuple(body.operands)
        or tuple(c.ref for c in columns) != tuple(body.columns)
        or len(operands) < 2
        or len(unit.operands) != len(operands)
        or len(unit.columns) != len(columns)
        or len(columns) != len(exports)
    ):
        raise ValueError("set inventory")
    reads_by_operand = []
    for realized, operand in zip(unit.operands, operands, strict=True):
        use = uses_by_ref[operand.use.ref]
        if (
            type(realized) is not setting.SetOperandBody
            or realized.operand is not operand
            or realized.position != operand.position
            or realized.use is not use
            or use.original.consumer is not definition.original.ref
            or realized.symbol.position != 0
            or realized.symbol.binding is not operand.ref
            or realized.symbol.name != f"o{operand.ref.position}"
            or tuple(f.ref for f in realized.inputs) != tuple(operand.fields)
            or len(realized.columns) != len(operand.fields)
            or len(use.bindings) != len(operand.fields)
        ):
            raise ValueError("set operand")
        state["symbols"].append(realized.symbol)
        reads = []
        if use.original.producer in source_refs:
            source = source_refs[use.original.producer]
            bound = tuple(
                item for item in request.sources if item.owner is source.source.owner
            )
            if (
                len(bound) != 1
                or realized.producer is not bound[0]
                or realized.source is not source
            ):
                raise ValueError("set operand source")
            for slot, (ref, link) in enumerate(
                zip(operand.fields, use.bindings, strict=True)
            ):
                field = inputs[ref]
                matches = tuple(
                    item
                    for item in bound[0].fields
                    if item.field is link.canonical.field
                )
                if (
                    len(matches) != 1
                    or link.terminal is not link.canonical
                    or field.terminal is not link.terminal
                    or field.binding is not link.input_port
                    or field.operand is not operand.ref
                    or field.position != slot
                ):
                    raise ValueError("set operand field")
                realization = rows.field_realization(matches[0])
                if realization is None:
                    raise ValueError("set operand representation")
                reads.append(
                    rows.StageColumn(
                        slot,
                        matches[0].column,
                        link.canonical.ref,
                        realization,
                        field=matches[0],
                        source_port=link.canonical.ref,
                    )
                )
        else:
            producer = produced.get(use.original.producer)
            if (
                producer is None
                or realized.producer is not producer
                or realized.source is not None
                or getattr(producer, "final", True)
            ):
                raise ValueError("set operand producer")
            for slot, (ref, link) in enumerate(
                zip(operand.fields, use.bindings, strict=True)
            ):
                field = inputs[ref]
                column = producer.columns[slot].column
                if (
                    column.terminal is not link.terminal.ref
                    or field.terminal is not link.terminal
                    or field.binding is not link.input_port
                    or field.operand is not operand.ref
                    or field.position != slot
                ):
                    raise ValueError("set operand terminal")
                reads.append(replace(column, position=slot, name=f"c{slot}"))
        if any(
            not _same_read(actual, expected)
            for actual, expected in zip(realized.columns, reads, strict=True)
        ):
            raise ValueError("set operand columns")
        reads_by_operand.append(reads)
    for ordinal, (realized, column, export, terminal) in enumerate(
        zip(unit.columns, columns, exports, definition.terminals, strict=True)
    ):
        reads = tuple(item[ordinal] for item in reads_by_operand)
        evidence = tuple(inputs[ref].evidence for ref in column.inputs)
        realization = _set_column_realization(
            body.kind, body.quantifier, column, reads, evidence
        )
        label = export.identity.name if unit.final else f"c{ordinal}"
        if (
            type(realized) is not setting.SetColumn
            or realized.ordinal != ordinal
            or realized.source is not column
            or realized.export is not export
            or realized.output is not terminal
            or column.output is not terminal.ref
            or terminal.canonical is not export
            or column.position != ordinal
            or tuple(column.inputs) != tuple(o.fields[ordinal] for o in operands)
            or any(
                not _same_read(actual, expected)
                for actual, expected in zip(realized.inputs, reads, strict=True)
            )
            or not _same_realization(realized.realization, realization)
            or realized.label != label
            or realized.symbol.position != ordinal + 1
            or realized.symbol.binding is not export.ref
            or realized.symbol.name != label
            or not identifier_valid(label, family, label=unit.final)
            or not _same_read(
                realized.column,
                rows.StageColumn(ordinal, label, terminal.ref, realization),
            )
        ):
            raise ValueError("set column")
        state["symbols"].append(realized.symbol)
    if unit.terminals != tuple(definition.terminals):
        raise ValueError("set terminals")
    _verify_body_scope(unit, position, state)
    state["nodes"] += setting.node_count(unit)


def _values_column_realization(tag, nullable, cells, family):
    """Independent declared-type realization of one VALUES column's fixed cells."""
    present = tuple(cell for cell in cells if cell is not None)
    valid = {
        "Bool": lambda v: type(v) is bool,
        "Int": lambda v: type(v) is int and -(2**63) <= v <= 2**63 - 1,
        "Float": lambda v: type(v) is float and math.isfinite(v),
        "Text": lambda v: (
            type(v) is str
            and (family != "postgres" or "\0" not in v)
            and v.encode("utf-8") is not None
        ),
    }[tag]
    if not all(valid(v) for v in present):
        raise ValueError("values cell domain")
    storage = {
        ("postgres", "Bool"): "pg_bool",
        ("postgres", "Int"): "pg_int8",
        ("postgres", "Float"): "pg_float8",
        ("postgres", "Text"): "pg_text",
        ("mysql", "Bool"): "my_signed_bool",
        ("mysql", "Int"): "my_signed_int",
        ("mysql", "Float"): "my_double",
        ("mysql", "Text"): "my_utf8mb4_text",
    }[(family, tag)]
    proven = None
    if tag == "Int":
        low, high = (min(present), max(present)) if present else (-(2**63), 2**63 - 1)
        domain = {"kind": "int_range", "min": str(low), "max": str(high)}
        proven = (-(2**63), 2**63 - 1)
    elif tag == "Text":
        domain = {
            "kind": "text",
            "max_characters": max(map(len, present), default=0),
            "encoding": "UTF8" if family == "postgres" else "utf8mb4",
            "collation": "C" if family == "postgres" else "utf8mb4_0900_bin",
            "padding": "NO PAD",
        }
    else:
        domain = (
            {"kind": "bool01"}
            if tag == "Bool"
            else {"kind": "finite_float", "format": "binary64"}
        )
    return storage, rows.Realization(tag, {"kind": storage}, nullable, domain, proven)


def _verify_values_unit(request, unit, definition, body, position, last, state):
    """Independent VALUES correspondence from the retained plan alone.

    The column inventory, each declared column's type, nullability and fixed
    cells, every output's realization and the terminal image are re-derived from
    the plan collections and the authored body; the builder is never reused.
    """
    plan = request.plan
    family = request.family
    exports = definition.original.exports
    relation = body.relation
    authored = relation.definition
    columns = sorted(
        (c for c in plan.values_columns if c.body is body.ref),
        key=lambda c: c.position,
    )
    if type(authored) is TableFunctionRelationDef or body.function is not None:
        _verify_function_unit(
            request, unit, definition, body, columns, position, last, state
        )
        return
    if (
        type(unit) is not valuing.ValuesBody
        or unit.definition is not definition
        or unit.body is not body
        or unit.index != position
        or unit.final != last
        or unit.final != (definition.original.entry.owner is plan.scope.selected_owner)
        or unit.predicate is not None
        or unit.aggregation is not None
        or unit.window is not None
        # A VALUES unit is never a table function, whatever its rows look like.
        or unit.function is not None
        or unit.arguments != ()
        or body.arguments != ()
        or body.row_count is not None
        or authored is not definition.original.entry.owner.definition
        or relation.diagnostics
        or unit.rows is not body.rows
        or body.rows is not relation.rows
        or len(body.rows) != len(authored.body.rows)
        or tuple(c.ref for c in columns) != tuple(body.columns)
        or len(columns) != len(authored.body.columns)
        or len(unit.columns) != len(columns)
        or len(exports) != len(columns)
        or len(definition.terminals) != len(columns)
        or any(len(row) != len(columns) for row in body.rows)
        or any(
            u.original.consumer is definition.original.ref for u in request.layout.uses
        )
        or type(unit.scope) is not SQLSymbol
        or unit.scope.position != 0
        or unit.scope.binding is not body.ref
        or unit.scope.name != f"v{body.ref.position}"
    ):
        raise ValueError("values unit placement")
    for ordinal, (realized, column, export, terminal, declared) in enumerate(
        zip(
            unit.columns,
            columns,
            exports,
            definition.terminals,
            authored.body.columns,
            strict=True,
        )
    ):
        nullable = declared.type.nullability.value == "nullable"
        if (
            declared.type.name not in {"Bool", "Int", "Float", "Text"}
            or declared.type.arguments
            or declared.type.nullability.value not in {"nullable", "not_null"}
            or column.source.name != declared.name
            or column.source.logical_type != declared.type.name
            or column.source.nullable != nullable
            or any(row[ordinal] is None and not nullable for row in body.rows)
        ):
            raise ValueError("values declared column")
        storage, realization = _values_column_realization(
            declared.type.name,
            nullable,
            tuple(row[ordinal] for row in body.rows),
            family,
        )
        label = export.identity.name if unit.final else f"c{ordinal}"
        if (
            type(realized) is not valuing.ValuesOutputColumn
            or realized.ordinal != ordinal
            or realized.source is not column
            or realized.export is not export
            or realized.output is not terminal
            or column.output is not terminal.ref
            or terminal.canonical is not export
            or column.position != ordinal
            or realized.physical != storage
            or not _same_realization(realized.realization, realization)
            or realized.label != label
            or realized.symbol.position != ordinal + 1
            or realized.symbol.binding is not export.ref
            or realized.symbol.name != label
            or not identifier_valid(label, family, label=unit.final)
            or not _same_read(
                realized.column,
                rows.StageColumn(ordinal, label, terminal.ref, realization),
            )
        ):
            raise ValueError("values column")
        state["symbols"].append(realized.symbol)
    if unit.terminals != tuple(definition.terminals):
        raise ValueError("values terminals")
    _verify_body_scope(unit, position, state)
    state["nodes"] += 2 + len(unit.columns) * (1 + len(unit.rows))


def _verify_function_unit(
    request, unit, definition, body, columns, position, last, state
):
    """Independent table-function correspondence from the authored call.

    The function identity, three values and row bound are re-derived from the
    AST; the unit is one PostgreSQL CTE of exactly one non-null Int column.
    """
    from pietto._project.project_query_block_ir_verification import (
        table_function_facts,
    )

    authored = body.relation.definition
    facts = table_function_facts(authored)
    exports = definition.original.exports
    if (
        facts is None
        or authored is not definition.original.entry.owner.definition
        or request.family != "postgres"
        or type(unit) is not valuing.ValuesBody
        or unit.definition is not definition
        or unit.body is not body
        or unit.index != position
        or unit.final
        or last
        or definition.original.entry.owner is request.plan.scope.selected_owner
        or unit.predicate is not None
        or unit.aggregation is not None
        or unit.window is not None
        or unit.rows != ()
        or body.rows != ()
        or unit.function != facts[0]
        or body.function != facts[0]
        or unit.function != valuing.SERIES_IDENTITY
        or unit.arguments != facts[1]
        or body.arguments != facts[1]
        or any(type(value) is not int for value in unit.arguments)
        or body.row_count != facts[2]
        or tuple(c.ref for c in columns) != tuple(body.columns)
        or len(columns) != 1
        or len(unit.columns) != 1
        or len(exports) != 1
        or len(definition.terminals) != 1
        or any(
            u.original.consumer is definition.original.ref for u in request.layout.uses
        )
        or type(unit.scope) is not SQLSymbol
        or unit.scope.position != 0
        or unit.scope.binding is not body.ref
        or unit.scope.name != authored.name
        or not identifier_valid(authored.name, "postgres")
    ):
        raise ValueError("table function unit placement")
    realized, column, export, terminal = (
        unit.columns[0],
        columns[0],
        exports[0],
        definition.terminals[0],
    )
    storage, realization = _values_column_realization("Int", False, (), "postgres")
    if (
        type(realized) is not valuing.ValuesOutputColumn
        or realized.ordinal != 0
        or realized.source is not column
        or realized.export is not export
        or realized.output is not terminal
        or column.output is not terminal.ref
        or terminal.canonical is not export
        or column.position != 0
        or column.source.name != authored.name
        or column.source.logical_type != "Int"
        or column.source.nullable
        or storage != valuing.SERIES_PHYSICAL
        or realized.physical != storage
        or not _same_realization(realized.realization, realization)
        or realized.label != "c0"
        or realized.symbol.position != 1
        or realized.symbol.binding is not export.ref
        or realized.symbol.name != "c0"
        or not _same_read(
            realized.column, rows.StageColumn(0, "c0", terminal.ref, realization)
        )
    ):
        raise ValueError("table function column")
    state["symbols"].append(realized.symbol)
    if unit.terminals != tuple(definition.terminals):
        raise ValueError("table function terminals")
    _verify_body_scope(unit, position, state)
    state["nodes"] += 2 + len(unit.columns) + len(unit.arguments)


def _collect_problems(request, body, column, order, limit) -> tuple[str, ...]:
    """Every rule one Collect column of ``body`` breaks, in a fixed order.

    ``order`` and ``limit`` are the plan's own ORDER and LIMIT records of the
    collected let (LIMIT None when it has none), given by the caller and never
    taken from the nodes. Names, reads and labels are re-derived here; the
    builder is never called. Empty when the column corresponds.
    """
    try:
        plan = request.plan
        collect = column.collect
        lateral = column.lateral
        target = lateral.target
        unit = target.producer
        parent = body.definition.original
        uses = {item.ref: item for item in plan.expression_block_uses}
        definitions = {item.ref: item for item in plan.bindings.definitions}
        use = uses.get(collect.use)
        producer = definitions.get(collect.producer)
        if (
            use is None
            or producer is None
            or not any(block.ref is collect.block for block in plan.blocks)
            or not any(port.ref is collect.export for port in plan.all_exports)
        ):
            return ("collect_foreign",)
        position = column.ordinal
        issues = []
        if (
            use.producer is not collect.producer
            or use.consumer is not parent.ref
            or collect.block is not body.block.ref
            or not 0 <= position < len(parent.exports)
            or column.export is not parent.exports[position]
            or column.export.ref is not collect.export
            or body.columns[position] is not column
            or lateral.collect is not collect
        ):
            issues.append("collect_placement")
        # The arrays and carriers below follow the let's own exports.
        ports = tuple(port.ref for port in producer.exports)
        children = tuple(collect.children)
        if (
            not children
            or len(children) != len(ports)
            or any(child is not port for child, port in zip(children, ports))
        ):
            issues.append("collect_children")
        terminals = tuple(
            d.terminals for d in request.layout.definitions if d.original is producer
        )
        if (
            target.use is not use
            or target.source is not None
            or type(unit) is not resulting.RowResultBody
            or unit.definition.original is not producer
            or len(terminals) != 1
            or tuple(unit.terminals) != tuple(terminals[0])
        ):
            return (*issues, "collect_terminal")
        closed = unit.symbol is not None
        # A captured let is read once: this read completes every capture line
        # of the let, in capture order, and a closed let has none.
        captures = tuple(c for c in plan.captures if c.inner is collect.producer)
        if (
            bool(captures) is closed
            or len(collect.captures) != len(captures)
            or any(
                ref is not capture.ref
                or capture.read is not collect.ref
                or capture.block is not collect.block
                for ref, capture in zip(collect.captures, captures)
            )
        ):
            issues.append("collect_capture")
        if order is None or unit.order is None or unit.order.order is not order:
            return (*issues, "collect_order")
        if (None if unit.limit is None else unit.limit.limit) is not limit:
            issues.append("collect_limit")
        n = use.ref.position
        width = len(unit.columns)
        wrapper = lateral.wrapper
        if (
            target.symbol.name != f"e{n}"
            or lateral.symbol.name != f"g{n}"
            or (wrapper is not None and wrapper.name != f"d{n}")
        ):
            issues.append("collect_symbols")
        visible = tuple(
            unit.cte_columns[j].name if closed else unit.columns[j].label
            for j in range(width)
        )
        ordinal = lateral.ordinal
        if unit.distinct is None and unit.ordinal is None:
            issues.append("collect_ordinal_missing")
        elif (
            unit.distinct is None
            and (wrapper is not None or ordinal is not unit.ordinal)
        ) or (
            unit.distinct is not None and (unit.ordinal is not None or wrapper is None)
        ):
            issues.append("collect_ordinal_placement")
        else:
            # The ordinal restates exactly the let's ORDER items: the same
            # reads under its own scope, the same directions, in order.
            items = {item.ref: item for item in plan.order_items}
            keys = ordinal.keys
            scope = unit.scan.symbol if wrapper is None else wrapper
            expected = []
            for k, ref in enumerate(order.items):
                written = unit.order.items[k] if k < len(unit.order.items) else None
                if written is None or written.item is not items.get(ref):
                    break
                if wrapper is None:
                    expected.append((written, written.read.name))
                    continue
                at = tuple(
                    j for j, c in enumerate(unit.columns) if c.read is written.read
                )
                if len(at) != 1:
                    break
                expected.append((written, visible[at[0]]))
            if (
                len(expected) != len(order.items)
                or len(keys) != len(expected)
                or ordinal.order is not unit.order
                or ordinal.scope is not scope
                or ordinal.symbol.name != f"c{width}"
                or any(
                    key[0] is not item
                    or key[1] != name
                    or key[2] != items[ref].source.direction.value
                    for key, (item, name), ref in zip(
                        keys, expected, order.items, strict=True
                    )
                )
            ):
                issues.append("collect_ordinal")
        reads = visible if wrapper is None else tuple(f"c{j}" for j in range(width))
        arrays = lateral.arrays
        if (
            tuple(lateral.sources) != visible
            or len(arrays) != len(ports)
            or len(arrays) != width
            or any(
                array[0] is not port or array[1] != read or array[3] != f"a{j}"
                for j, (array, port, read) in enumerate(
                    zip(arrays, ports, reads, strict=True)
                )
            )
        ):
            issues.append("collect_arrays")
        elif any(array[2] != ordinal.symbol.name for array in arrays):
            issues.append("collect_array_order")
        # The count column under the field's label, then each child's array
        # under the child's label; a closed stage names them c<i>, c<i>_<j>.
        labels = (
            (
                parent.exports[position].identity.name,
                *(port.identity.name for port in producer.exports),
            )
            if body.final
            else (f"c{position}", *(f"c{position}_{j}" for j in range(width)))
        )
        expected_carriers = tuple(
            zip(
                ("n", *(f"a{j}" for j in range(width))),
                labels,
                (collect.export, *ports),
                strict=True,
            )
        )
        if (
            len(column.carriers) != len(expected_carriers)
            or any(
                carrier[0] != read or carrier[1] != label or carrier[2] is not subject
                for carrier, (read, label, subject) in zip(
                    column.carriers, expected_carriers
                )
            )
            or column.label != labels[0]
            or column.column.terminal is not body.terminals[position].ref
        ):
            issues.append("collect_carriers")
        # A final body writes the children's labels as output labels.
        if any(
            not identifier_valid(label, request.family, label=body.final)
            for label in labels
        ):
            issues.append("collect_label")
        # One lateral per nested column, in column order: siblings are never
        # joined before they are collected.
        collected = tuple(c for c in body.columns if type(c) is nested.CollectColumn)
        laterals = tuple(c.lateral for c in collected)
        if (
            len(set(map(id, laterals))) != len(laterals)
            or tuple(body.laterals) != laterals
            or column not in collected
        ):
            issues.append("collect_laterals")
        return tuple(issues)
    except (AttributeError, TypeError, ValueError, IndexError, KeyError):
        return ("collect_structure",)


def _collect_group_problems(request, body, column) -> tuple[str, ...]:
    """The rule one nested group of result body ``body`` breaks, if any.

    ``column`` carries the projection's Collect column read at its position
    whole. Its carriers are re-derived from the plan's exports and the let's
    child order, never from the group's own carriers: the projection's count
    column and then each child's array column, in order, under the field's and
    the children's labels, or ``c<p>`` and ``c<p>_<j>`` when ``body`` is not
    final. The group read is the plan's own projection port of the export at
    its position, never a sibling's. Empty when the group corresponds.
    """
    try:
        projection = body.scan.body
        position = column.ordinal
        exports = body.definition.original.exports
        ports = _result_ports(request.plan)(
            projection.block.ref, resulting.ROLES.PROJECTION
        )
        at = tuple(
            index
            for index, port in enumerate(ports)
            if port.canonical is exports[position]
        )
        projected = projection.columns[at[0]] if len(at) == 1 else None
        if projected is None:
            return ("collect_group",)
        group = _original_collect(projected)
        if (
            len(at) != 1
            or type(group) is not nested.CollectColumn
            or type(projected)
            not in (nested.CollectColumn, resulting.ResultGroupColumn)
            or len(projection.columns) != len(ports)
            or projected.column.terminal is not ports[at[0]].ref
            or column.projection_port is not ports[at[0]]
            or column.group is not group
            or column.expression is not None
            or column.export is not exports[position]
            or body.columns[position] is not column
        ):
            return ("collect_group",)
        source = at[0]
        definitions = {item.ref: item for item in request.plan.bindings.definitions}
        children = definitions[group.collect.producer].exports

        def labels(final, index):
            if final:
                return (
                    exports[index].identity.name,
                    *(port.identity.name for port in children),
                )
            return (f"c{index}", *(f"c{index}_{j}" for j in range(len(children))))

        if not _same_group_read(
            column.read,
            replace(
                projected.column,
                position=position,
                name=labels(projection.final, source)[0],
                scope=column.read.scope,
            ),
        ):
            return ("collect_group",)

        expected = tuple(
            zip(
                labels(projection.final, source),
                labels(body.final, position),
                (exports[position].ref, *(port.ref for port in children)),
                strict=True,
            )
        )
        if len(column.carriers) != len(expected) or any(
            carrier[0] != read or carrier[1] != label or carrier[2] is not subject
            for carrier, (read, label, subject) in zip(column.carriers, expected)
        ):
            return ("collect_group",)
        if any(
            not identifier_valid(label, request.family, label=body.final)
            for label in labels(body.final, position)
        ):
            return ("collect_label",)
        return ()
    except (AttributeError, TypeError, ValueError, IndexError, KeyError):
        return ("collect_structure",)


def _unnest_problems(request, unit, unnest) -> tuple[str, ...]:
    """Every rule one Unnest JOIN body breaks, in a fixed order.

    ``unnest`` is the plan's own Unnest record, given by the caller and never
    taken from the nodes. The JOIN, its inputs and ports come from the plan;
    array names, element columns and withheld ports are re-derived from the
    left input's realized producer. The builder is never called. Empty when
    the body corresponds.
    """
    try:
        plan = request.plan
        issues = []
        if request.family != "postgres":
            issues.append("unnest_target")
        joins = tuple(join for join in plan.joins if join.ref is unnest.join)
        if (
            len(joins) != 1
            or unit.join is not joins[0]
            or unit.join.kind not in unnesting.KINDS
            or unit.join.rows is not joining.EXPECTED_ROWS[unit.join.kind]
            or unit.membership is not None
        ):
            return (*issues, "unnest_join")
        join = joins[0]
        inputs = {item.ref: item for item in plan.join_inputs}
        ports = {item.ref: item for item in plan.join_ports}
        left, right = unit.inputs
        rows_from = right.producer
        if (
            not _same(tuple(join.inputs), (left.original.ref, right.original.ref))
            or right.original.ref is not unnest.input
            or inputs.get(unnest.input) is not right.original
            or right.original.ordinal != 1
            or type(rows_from) is not unnesting.UnnestRows
            or rows_from.unnest is not unnest
        ):
            return (*issues, "unnest_input")
        # The arrays are qualified by the JOIN's own left input alone.
        if rows_from.scope is not left.symbol:
            issues.append("unnest_scope")
        producer = left.producer
        at = tuple(i for i, port in enumerate(left.ports) if port is unnest.source)
        source = ports.get(unnest.source)
        read = left.columns[at[0]] if len(at) == 1 else None
        group = getattr(read, "group", None)
        collected = _original_collect(group)
        if (
            len(at) != 1
            or source is None
            or source.kind is not ProjectSQLJoinPortKind.MATCH
            or source.input is not left.original.ref
            or type(read) is not unnesting.NestedRead
            or read.position != at[0]
            or read.port is not source
            or read.scope is not left.symbol
            or type(collected) is not nested.CollectColumn
            or producer.columns[at[0]] is not group
            or collected.collect.ref is not unnest.collect
        ):
            return (*issues, "unnest_source")
        position = at[0]
        width = len(collected.lateral.arrays)
        # Exactly one group's arrays, in child order: the producer's header
        # names them after the group's count column, c<i>_<j>.
        header = len(producer.cte_columns) == len(producer.columns)
        name = producer.cte_columns[position].name if header else None
        expected = tuple(f"{name}_{j}" for j in range(width))
        if (
            not header
            or read.count != name
            or tuple(read.arrays) != expected
            or tuple(rows_from.arrays) != expected
        ):
            issues.append("unnest_arrays")
        elements = rows_from.columns
        if (
            not width
            or len(elements) != width
            or len(right.columns) != width
            or len(right.ports) != width
            or len(right.use.bindings) != width
            or any(
                element.position != j
                or element.column.position != j
                or element.column.name != f"c{j}"
                or element.column.terminal is not right.use.bindings[j].terminal.ref
                or right.columns[j].name != f"c{j}"
                or right.columns[j].terminal is not element.column.terminal
                or right.columns[j].scope is not right.symbol
                for j, element in enumerate(elements)
            )
        ):
            return (*issues, "unnest_columns")
        # Each element keeps its child terminal's realization (its JOIN output
        # gains NULL only by the JOIN kind). The right input reads it as any
        # JOIN input reads its producer: by the pre-match port law, which keeps
        # no binding mark or deferred obligation.
        children = tuple(
            column.column.realization
            for column in collected.lateral.target.producer.columns
        )

        def pre_match(j, element):
            expected, _ = joining.port_realization(
                ports[right.ports[j]], element.column, outer=False
            )
            return expected is not None and _same_realization(
                right.columns[j].realization, expected
            )

        if (
            len(children) != width
            or len(read.children) != width
            or any(
                not _same_realization(element.column.realization, child)
                or not pre_match(j, element)
                or not _same_realization(read.children[j], child)
                for j, (element, child) in enumerate(
                    zip(elements, children, strict=True)
                )
            )
        ):
            issues.append("unnest_realization")
        split = len(left.ports)
        if not _same(tuple(unnest.outputs), tuple(join.outputs[split:])) or any(
            ports[output].kind is not ProjectSQLJoinPortKind.OUTPUT
            or ports[output].source is not right.ports[j]
            for j, output in enumerate(unnest.outputs)
        ):
            issues.append("unnest_outputs")
        # Only unused nested groups are withheld; selected or later-read
        # groups retain their whole count/array carrier.
        from pietto._project.project_sql_plan_nested import collect_of

        nested_positions, carried = set(), set()
        for i in range(split):
            group = nested.original_group(producer.columns[i])
            if group is None:
                continue
            nested_positions.add(i)
            if any(
                block.definition is join.definition and block.kind.value != "projection"
                for block in request.plan.blocks
            ) or any(
                value.field.evidence.resolved_type.nested is not None
                and collect_of(request.plan, value.ref).ref is group.collect.ref
                and (value in request.plan.exports or value.owner is join.definition)
                for value in request.plan.all_exports
            ):
                carried.add(i)
        withheld = nested_positions - carried
        published = tuple(
            column
            for column in unit.columns
            if type(column) is not unnesting.WithheldPort
        )
        if (
            len(unit.columns) != len(join.outputs)
            or len(join.outputs) != split + width
            or any(
                (type(column) is unnesting.WithheldPort) != (i in withheld)
                or column.position != i
                or column.port is not ports[join.outputs[i]]
                or (
                    type(column) is not unnesting.WithheldPort
                    and (
                        type(column)
                        is not (
                            resulting.ResultGroupColumn
                            if i in carried
                            else joining.JoinColumn
                        )
                        or column.label != f"c{i}"
                    )
                )
                for i, column in enumerate(unit.columns)
            )
            or len(unit.cte_columns) != len(published)
            or any(
                symbol.name != column.label or symbol.binding is not column.port.ref
                for symbol, column in zip(unit.cte_columns, published)
            )
        ):
            issues.append("unnest_withheld")
        return tuple(issues)
    except (AttributeError, TypeError, ValueError, IndexError, KeyError):
        return ("unnest_structure",)


def verify_row_query(request, query, *, _guarded=None):
    """Independent stage schedule, scope, column and expression correspondence."""
    try:
        plan = request.plan
        joined = bool(plan.joins)
        if (
            not prepared_current(request)
            or type(query) not in {SQLRowQuery, SQLJoinQuery}
            or query.request is not request
            or (type(query) is SQLJoinQuery)
            != bool(plan.joins or plan.set_bodies or plan.values_bodies)
            or (
                joining.admitted_join_shape(
                    plan,
                    request.family,
                    rows.nullsafe_join_calls(request),
                    # This reader's own S14 pairing check.
                    paired=pairing.project_form(request) is not None,
                )
                if joined
                else admitted_row_shape(plan)
            )
            is False
            or (joined and admitted_row_shape(plan))
            or projection_chain_shape(plan)
            or _structural_blockers(request, _guarded)
        ):
            return False
        children = _operand_children(plan)
        lets = {value.site.block: value for value in plan.let_values}
        filters = {item.site.block: item for item in plan.filters}
        projections: dict[object, list[Any]] = {}
        for projection in plan.projections:
            projections.setdefault(projection.block, []).append(projection)
        stages = grouping.aggregated_definitions(plan)
        aggregate_keys: dict[object, list[object]] = {}
        for key in sorted(plan.group_keys, key=lambda item: item.position):
            aggregate_keys.setdefault(key.aggregation, []).append(key)
        aggregate_values: dict[object, list[object]] = {}
        for value in sorted(plan.aggregates, key=lambda item: item.position):
            aggregate_values.setdefault(value.aggregation, []).append(value)
        aggregate_projections: dict[object, list[Any]] = {}
        for projection in plan.aggregate_projections:
            aggregate_projections.setdefault(projection.block, []).append(projection)
        window_projections: dict[object, list[Any]] = {}
        for projection in plan.window_projections:
            window_projections.setdefault(projection.block, []).append(projection)
        window_blocks = windowing.windowed_blocks(plan)
        uses_by_consumer = {u.consumer.original.ref: u for u in request.layout.uses}
        uses_by_ref = {u.original.ref: u for u in request.layout.uses}
        source_refs = {source.ref: source for source in plan.sources}
        join_groups = joining.joined_definitions(plan) if joined else {}
        tails = {tail.definition: tail for tail in plan.join_tails}
        join_context: dict[str, Any] = {
            "inputs": {item.ref: item for item in plan.join_inputs},
            "ports": {port.ref: port for port in plan.join_ports},
            "equalities": {item.ref: item for item in plan.relationship_matches},
            "uses_by_ref": uses_by_ref,
            "source_refs": source_refs,
            "children": children,
        }
        result_groups = resulting.boundaries_by_definition(plan)
        set_groups = setting.bodies_by_definition(plan)
        values_groups = {body.definition: body for body in plan.values_bodies}
        expected = []
        # A capturing let is verified inline, at its outer body's single read.
        inline = frozenset(capture.inner for capture in plan.captures)
        inline_blocks = {}
        for definition, blocks in definition_blocks(request):
            if definition.original.ref in inline:
                inline_blocks[definition.original.ref] = (definition, blocks)
                continue
            values_body = values_groups.get(definition.original.ref)
            if values_body is not None:
                if blocks or join_groups.get(definition.original.ref):
                    return False
                expected.append((definition, values_body, "values"))
                continue
            set_body = set_groups.get(definition.original.ref)
            if set_body is not None:
                if blocks or join_groups.get(definition.original.ref):
                    return False
                expected.append((definition, set_body, "set"))
                continue
            for join in join_groups.get(definition.original.ref, ()):
                expected.append((definition, join, None))
            for index, block in enumerate(blocks):
                expected.append((definition, block, index))
            boundaries = result_groups.get(definition.original.ref, ())
            if boundaries:
                # The result body follows the visible projection of its own
                # definition and is that definition's terminal producer.
                expected.append((definition, boundaries, "result"))
        units = query.units if type(query) is SQLJoinQuery else query.bodies
        if len(expected) != len(units):
            return False
        state = {"expressions": [], "value_nodes": [], "nodes": 0, "symbols": []}
        symbols = state["symbols"]
        produced: dict[object, object] = {}
        by_join: dict[object, object] = {}
        columns_by_body = {}
        join_context["produced"] = produced
        join_context["by_join"] = by_join

        def verify_inline(block_use, block, scan, columns, body):
            """The capturing let a body reads, verified at that body's read.

            None outside the read's own block, False when it does not verify.
            """
            local = tuple(
                capture
                for capture in plan.captures
                if capture.edge.checkpoint.read is block_use.edge
            )
            if not local or block_use.producer not in inline_blocks:
                return False
            if local[0].block is not block.ref:
                return None
            images = {}
            for capture in local:
                reads = tuple(columns.get(port) for port in capture.ports)
                if capture.block is not block.ref or any(r is None for r in reads):
                    return False
                images[capture.ref] = _CaptureImage(capture, scan.symbol, reads)
            reads = tuple(
                node
                for value in (
                    *(getattr(column, "value", None) for column in body.columns),
                    None if body.predicate is None else body.predicate.value,
                )
                if value is not None
                for node in rows.value_nodes(value)
                if type(node) is rows.SQLBlockRead and node.target.use is block_use
            ) + tuple(
                lateral for lateral in body.laterals if lateral.target.use is block_use
            )
            if len(reads) != 1:
                return False
            terminal = reads[0].target.producer
            # D70.05: MySQL reads a capturing let's ORDER BY and LIMIT only
            # LATERAL, never inside an expression read.
            if request.family != "postgres" and type(terminal) is not RowBody:
                return False
            if not verify_inline_chain(block_use.producer, terminal, images):
                return False
            return _BlockScope(block_use, terminal, None)

        def verify_inline_chain(let, terminal, images) -> bool:
            """A capturing let's inline bodies ending in ``terminal``, whatever
            reads it: its stage bodies, innermost first, then the result body of
            its ORDER BY and LIMIT, if it has them, over its projection."""
            chain = [terminal]
            while _inline_body(chain[-1]) and _inline_reads(chain[-1]) is not None:
                chain.append(chain[-1].scan.body)
            chain.reverse()
            definition, blocks = inline_blocks[let]
            boundaries = result_groups.get(definition.original.ref, ())
            if len(chain) != len(blocks) + bool(boundaries) or not all(
                map(_inline_body, chain)
            ):
                return False
            previous = None
            for index, (inner_block, inner_body) in enumerate(
                zip(blocks, chain[: len(blocks)], strict=True)
            ):
                if not verify_stage(
                    definition,
                    inner_block,
                    index,
                    inner_body,
                    -1,
                    previous,
                    False,
                    images,
                ):
                    return False
                previous = inner_body
            if boundaries:
                _verify_result_body(
                    request,
                    chain[-1],
                    definition,
                    boundaries,
                    len(blocks),
                    previous,
                    False,
                    state,
                    inline=True,
                )
            return True

        def verify_lateral(original, left, terminal):
            """The capturing let a JOIN's right input executes LATERAL, verified
            over that JOIN's verified left input; None for any other input."""
            local = tuple(c for c in plan.captures if c.read is original.ref)
            if not local:
                return None
            if (
                original.ordinal != 1
                or local[0].inner not in inline_blocks
                or any(c.block is not original.join for c in local)
            ):
                raise ValueError("lateral capture")
            images = {}
            for capture in local:
                reads = []
                for port in capture.ports:
                    positions = tuple(
                        i for i, item in enumerate(left.ports) if item is port
                    )
                    if len(positions) != 1:
                        raise ValueError("lateral capture port")
                    reads.append(left.columns[positions[0]])
                images[capture.ref] = _CaptureImage(capture, left.symbol, tuple(reads))
            if not verify_inline_chain(local[0].inner, terminal, images):
                raise ValueError("lateral inline chain")
            return terminal

        join_context["lateral"] = verify_lateral

        def verify_stage(
            definition, block, index, body, position, predecessor, final, captures
        ):
            """One stage body; ``captures`` makes it an inline let's body."""
            joined_definition = bool(join_groups.get(definition.original.ref, ()))
            result_boundaries = result_groups.get(definition.original.ref, ())
            selected = definition.original.entry.owner is plan.scope.selected_owner
            if (
                type(body.scan) not in {RowScan, RowNamedUse, RowStageUse, RowJoinUse}
                or body.definition is not definition
                or body.block is not block
                or body.index != index
                or body.final != final
                or body.final
                != (
                    block.kind.value == "projection"
                    and selected
                    and not result_boundaries
                )
                # One lateral per Collect column, in column order, and no other.
                or tuple(body.laterals)
                != tuple(
                    column.lateral
                    for column in body.columns
                    if type(column) is nested.CollectColumn
                )
            ):
                return False
            binding = uses_by_consumer.get(definition.original.ref)
            scan = body.scan
            if index == 0 and joined_definition:
                tail = tails.get(definition.original.ref)
                joins = join_groups[definition.original.ref]
                if (
                    tail is None
                    or type(scan) is not RowJoinUse
                    or scan.tail is not tail
                    or tail.join is not joins[-1].ref
                    or scan.body is not by_join.get(joins[-1].ref)
                    or scan.symbol.binding is not tail.ref
                    or scan.symbol.name != f"t{tail.ref.position}"
                ):
                    return False
            elif index == 0:
                if binding is None:
                    return False
                use = binding.original
                if (
                    scan.symbol.name != f"s{use.ref.position}"
                    or scan.symbol.binding is not use.ref
                ):
                    return False
                # the producer/source discrimination below is unchanged
                if use.producer in source_refs:
                    if (
                        type(scan) is not RowScan
                        or scan.source is not source_refs[use.producer]
                        or scan.binding is not binding
                        or scan.use is not use
                        or not any(scan.realization is s for s in request.sources)
                        or scan.realization.owner is not scan.source.source.owner
                    ):
                        return False
                elif (
                    type(scan) is not RowNamedUse
                    or scan.binding is not binding
                    or scan.use is not use
                    or scan.body is not produced.get(use.producer)
                ):
                    return False
            elif (
                type(scan) is not RowStageUse
                or scan.block is not block
                or scan.body is not predecessor
                or scan.body.definition is not definition
                or scan.symbol.binding is not block.ref
                or scan.symbol.name != f"t{block.ref.position}"
            ):
                return False
            symbols.append(scan.symbol)
            stage_ports = {port.ref: port for port in plan.stage_ports}
            for slot, reference in enumerate(block.inputs):
                port = stage_ports.get(reference)
                if port is None or port.block is not block.ref:
                    return False
                if index == 0 and joined_definition:
                    if port.source is not tails[definition.original.ref].ports[slot]:
                        return False
                elif index == 0:
                    assert binding is not None
                    if port.source is not binding.bindings[slot].input_port.ref:
                        return False
                elif port.source is not predecessor.block.exports[slot]:
                    return False
            columns = dict(
                zip(block.inputs, _row_reads(request, scan, block), strict=True)
            )
            missing = {
                reference for reference, column in columns.items() if column is None
            }
            if missing:
                if type(scan) is not RowJoinUse or block.kind.value != "projection":
                    return False
                withheld = {
                    reference
                    for position, reference in enumerate(block.inputs)
                    if any(
                        type(column) is unnesting.WithheldPort
                        and column.port.ref is scan.tail.ports[position]
                        for column in scan.body.columns
                    )
                }
                if missing != withheld:
                    return False
                columns = {
                    reference: column
                    for reference, column in columns.items()
                    if column is not None
                }
            scopes = _block_scopes(request, definition, produced, source_refs, inline)
            for block_use in plan.expression_block_uses:
                if (
                    block_use.consumer is definition.original.ref
                    and block_use.producer in inline
                ):
                    scope = verify_inline(block_use, block, scan, columns, body)
                    if scope is False:
                        return False
                    if scope is not None:
                        scopes[block_use.ref] = scope
            readable = {**columns, **scopes, **(captures or {})}
            if captures is not None:
                # An inline body's own structure counts like any other body.
                state["nodes"] += 3 + 2 * len(body.columns)
            if captures is None:
                columns_by_body[position] = columns
            kind = block.kind.value
            stage = stages.get(definition.original.ref)
            if (kind == "aggregate") is not (
                stage is not None and block.ref is stage.block
            ):
                return False
            if kind == "aggregate":
                assert stage is not None
                _verify_aggregate_body(
                    request,
                    body,
                    block,
                    stage,
                    tuple(aggregate_keys.get(stage.ref, ())),
                    tuple(aggregate_values.get(stage.ref, ())),
                    columns,
                    children,
                    state,
                    row.ProjectSQLJoinedReference
                    if joined_definition
                    else row.ProjectSQLReference,
                )
                if body.terminals != tuple(
                    stage_ports.get(ref) for ref in block.exports
                ):
                    return False
                _verify_body_scope(body, position, state, inline=captures is not None)
                return True
            if (
                kind == "projection"
                and stage is not None
                and not window_projections.get(block.ref)
                and not projections.get(block.ref)
            ):
                _verify_aggregate_projection(
                    request,
                    body,
                    block,
                    stage,
                    tuple(aggregate_projections.get(block.ref, ())),
                    columns,
                    state,
                    terminals=(
                        resulting.projection_terminals(plan, block.ref)
                        if result_boundaries
                        else definition.terminals
                    ),
                )
                if body.predicate is not None:
                    return False
                _verify_body_scope(body, position, state, inline=captures is not None)
                produced[definition.original.ref] = body
                return True
            if body.aggregation is not None or (
                aggregate_projections.get(block.ref)
                and not window_projections.get(block.ref)
                and not projections.get(block.ref)
            ):
                # Mixed projections retain every aggregate, scalar and window
                # output claim before resolving the visible export order.
                return False
            if kind == "window" and not window_blocks.get(block.ref):
                return False
            carries = 0 if kind == "projection" else len(block.inputs)
            if kind == "projection":
                claims: dict[Any, Any] = {}
                for entry in projections.get(block.ref, ()):
                    claims[entry.export] = entry
                for entry in aggregate_projections.get(block.ref, ()):
                    if entry.export in claims:
                        return False
                    claims[entry.export] = entry
                for entry in window_projections.get(block.ref, ()):
                    if entry.export in claims:
                        return False
                    claims[entry.export] = entry
                for entry in plan.collects:
                    if entry.block is not block.ref:
                        continue
                    if entry.export in claims:
                        return False
                    claims[entry.export] = entry
                ordered_items = tuple(
                    claims.get(export.ref) for export in definition.original.exports
                )
                if any(entry is None for entry in ordered_items):
                    return False
                items: tuple[Any, ...] = ordered_items
            else:
                items = (lets[block.ref],) if kind == "let" else ()
            if kind == "window":
                items = tuple(window_blocks.get(block.ref, ()))
                # Each generated WINDOW definition is its own emitted structure.
                state["nodes"] += (
                    0 if body.window is None else len(body.window.definitions)
                )
            if len(body.columns) != carries + len(items) + (
                len(resulting.projection_terminals(plan, block.ref))
                - len(definition.original.exports)
                if kind == "projection" and result_boundaries
                else 0
            ):
                return False
            block_exports: tuple[Any, ...] = ()
            if kind != "projection":
                resolved_exports = [stage_ports.get(ref) for ref in block.exports]
                if any(port is None for port in resolved_exports):
                    return False
                block_exports = tuple(resolved_exports)
            terminals: tuple[Any, ...] = (
                definition.original.exports if kind == "projection" else block_exports
            )
            helpers: tuple[Any, ...] = ()
            if kind == "projection" and result_boundaries:
                projection_ports = resulting.projection_terminals(plan, block.ref)
                visible_count = len(definition.original.exports)
                if (
                    body.terminals != projection_ports
                    or len(projection_ports) < visible_count
                    or any(
                        port.canonical is not export
                        for port, export in zip(
                            projection_ports[:visible_count],
                            definition.original.exports,
                            strict=True,
                        )
                    )
                    or len(body.columns) != len(projection_ports)
                ):
                    return False
                helpers = projection_ports[visible_count:]
            elif body.terminals != (
                definition.terminals if kind == "projection" else block_exports
            ):
                return False
            for ordinal, column in enumerate(body.columns):
                if ordinal >= len(terminals) and helpers:
                    helper = helpers[ordinal - len(terminals)]
                    if body.final or not _verify_helper_carry(
                        column, ordinal, helper, columns
                    ):
                        return False
                    symbols.append(column.symbol)
                    continue
                export = terminals[ordinal]
                label = export.identity.name if body.final else f"c{ordinal}"
                if (
                    column.ordinal != ordinal
                    or column.export is not export
                    or column.label != label
                    or column.symbol.position != ordinal + 1
                    or column.symbol.binding is not export.ref
                    or column.symbol.name != label
                    or not identifier_valid(label, request.family, label=body.final)
                ):
                    return False
                symbols.append(column.symbol)
                if ordinal < carries:
                    input_read = columns[block.inputs[ordinal]]
                    if type(input_read) is unnesting.NestedRead:
                        if export.source is not block.inputs[
                            ordinal
                        ] or not _same_carried_group(
                            plan, column, input_read, export, export, ordinal, False
                        ):
                            return False
                        state["nodes"] += 2 * (len(column.carriers) - 1)
                        continue
                    if (
                        type(column) is not RowCarryColumn
                        or column.input_port is not block.inputs[ordinal]
                        or not _same_read(column.read, columns[block.inputs[ordinal]])
                        or export.source is not block.inputs[ordinal]
                        or not identifier_valid(column.read.name, request.family)
                    ):
                        return False
                    continue
                item = items[ordinal - carries]
                if type(item) is plan_nested.ProjectSQLCollect:
                    # The plan's own ORDER and LIMIT of the collected let, never
                    # the nodes'; the read's realized terminal is the one its
                    # scope names (a closed let's CTE, a captured let's chain).
                    scope = readable.get(item.use)
                    if (
                        type(column) is not nested.CollectColumn
                        or column.collect is not item
                        or type(scope) is not _BlockScope
                        or scope.source is not None
                        or column.lateral.target.producer is not scope.producer
                        or (column.column.position, column.column.name)
                        != (ordinal, label)
                        or column.column.realization is not None
                        or _collect_problems(
                            request,
                            body,
                            column,
                            plan_nested.collect_order(plan, item),
                            plan_nested.collect_limit(plan, item),
                        )
                    ):
                        return False
                    lateral = column.lateral
                    symbols.extend(
                        (
                            lateral.target.symbol,
                            lateral.symbol,
                            *(() if lateral.wrapper is None else (lateral.wrapper,)),
                        )
                    )
                    state.setdefault("block_reads", []).append(scope.use)
                    # The lateral, its count, each array's aggregate, ORDER BY
                    # and carrier, and a wrapper's SELECT, FROM, columns and keys.
                    state["nodes"] += 6 + 3 * len(lateral.arrays)
                    if lateral.wrapper is not None:
                        state["nodes"] += (
                            3 + len(lateral.sources) + len(lateral.ordinal.keys)
                        )
                    continue
                if kind == "window":
                    if not _verify_window_column(
                        request,
                        column,
                        item,
                        export,
                        columns,
                        body.window.definitions if body.window is not None else (),
                        state,
                    ):
                        return False
                    continue
                if type(item) is grouping.plan_projection_type():
                    if (
                        type(column) is not grouping.AggregateProjectionColumn
                        or column.projection is not item
                        or column.input_port is not item.input
                        or not _same_read(column.read, columns[item.input])
                        or stage is None
                        or item.aggregation is not stage.ref
                        or item.block is not block.ref
                        or item.export is not export.ref
                    ):
                        return False
                    continue
                if type(item) is windowing.plan_projection_type():
                    if (
                        type(column) is not windowing.WindowProjectionColumn
                        or column.projection is not item
                        or column.input_port is not item.input
                        or not _same_read(column.read, columns[item.input])
                        or column.read.window is None
                        or item.block is not block.ref
                        or item.export is not export.ref
                    ):
                        return False
                    # The window stage already counted this result; carrying it
                    # into the visible projection introduces no new node.
                    continue
                if type(column) is resulting.ResultGroupColumn:
                    expressions = tuple(
                        value
                        for value in plan.expressions
                        if value.ref is item.expression
                    )
                    if len(expressions) != 1:
                        return False
                    (expression,) = expressions
                    if kind != "projection" or type(expression) not in (
                        row.ProjectSQLReference,
                        row.ProjectSQLJoinedReference,
                    ):
                        return False
                    read = columns.get(expression.port)
                    if (
                        not _same_carried_group(
                            plan,
                            column,
                            read,
                            export,
                            body.terminals[ordinal],
                            ordinal,
                            body.final,
                            expression=expression.ref,
                        )
                        or plan_nested.collect_of(plan, export.ref).ref
                        is not column.collect.ref
                    ):
                        return False
                    state["expressions"].append(expression)
                    state["nodes"] += 2 * len(column.carriers)
                    continue
                if (
                    type(column) is not RowValueColumn
                    or column.site is not item.site
                    or column.expression is not item.expression
                    or (
                        column.projection is not item
                        if kind == "projection"
                        else column.projection is not None
                    )
                ):
                    return False
                if kind == "let" and export.source is not item.expression:
                    return False
                if request.family != "postgres" and isinstance(
                    getattr(item.site, "evidence", None),
                    ProjectAggregateCompositionResultFact,
                ):
                    return False
                realization = _verify_row_value(
                    request,
                    column.value,
                    item.expression,
                    readable,
                    children,
                    state,
                    reference_type=grouping.ProjectSQLResultReference
                    if kind == "projection" and stage is not None
                    else row.ProjectSQLJoinedReference
                    if joined_definition
                    else row.ProjectSQLReference,
                )
                image = column.column
                terminal = body.terminals[ordinal].ref
                if (
                    type(image) is not rows.StageColumn
                    or (image.position, image.name) != (ordinal, label)
                    or image.terminal is not terminal
                    or not _same_realization(image.realization, realization)
                ):
                    return False
                if type(column.value) is rows.SQLStageReference:
                    # The retained expression's input was independently checked
                    # above. Derive the image from that input, not the constructor.
                    input_column = columns[column.value.port]
                    if type(input_column) is not rows.StageColumn:
                        return False
                    expected = replace(
                        input_column,
                        position=ordinal,
                        name=label,
                        terminal=terminal,
                    )
                    if image.scope is not expected.scope or not _same_read(
                        image, expected
                    ):
                        return False
                else:
                    if any(
                        value is not None
                        for value in (
                            image.field,
                            image.source_port,
                            image.scope,
                            image.aggregate,
                            image.window,
                        )
                    ):
                        return False
                    if type(column.value) in {
                        rows.SQLOperation,
                        rows.SQLParameterRead,
                        rows.SQLBlockRead,
                        rows.SQLCapturedReference,
                        rows.SQLListOperation,
                    }:
                        if image.literal is not None:
                            return False
                    elif (
                        type(image.literal) is not parameters.LiteralOrigin
                        or image.literal.value is not column.value
                        or image.literal.export is not export
                        or image.literal.terminal is not body.terminals[ordinal]
                    ):
                        return False
                state["nodes"] += 1
            if kind == "window" and body.window is not None:
                # Every generated definition is named by one of this stage's own
                # occurrences, in its exact generated order and spelling.
                named_symbols = {
                    id(column.specification.symbol)
                    for column in body.columns
                    if type(column) is windowing.WindowColumn
                    and column.specification.symbol is not None
                }
                for index, generated in enumerate(body.window.definitions):
                    if (
                        type(generated) is not windowing.WindowDefinition
                        or generated.index != index
                        or generated.label != f"w{index}"
                        or generated.symbol.name != generated.label
                        or generated.symbol.position != index + 1
                        or id(generated.symbol) not in named_symbols
                    ):
                        return False
            if body.predicate is not None:
                if kind not in {"where", "satisfying", "qualify"}:
                    return False
                item = filters[block.ref]
                if (
                    body.predicate.original is not item
                    or body.predicate.expression is not item.predicate
                ):
                    return False
                realization = _verify_row_value(
                    request,
                    body.predicate.value,
                    item.predicate,
                    readable,
                    children,
                    state,
                    reference_type=grouping.ProjectSQLResultReference
                    if kind == "satisfying"
                    else row.ProjectSQLJoinedReference
                    if joined_definition
                    else row.ProjectSQLReference,
                )
                effects = (
                    plan_aggregation.satisfying_effects(
                        stages[definition.original.ref].authority
                    )
                    if kind == "satisfying"
                    else None
                )
                expected_effects = (
                    (("true", True), ("false", False), ("unknown", False))
                    if effects is None
                    else tuple(
                        (effect.truth.value, effect.retain_row) for effect in effects
                    )
                )
                if (
                    realization.tag != "Bool"
                    or tuple(
                        (effect.truth.value, effect.retain_row)
                        for effect in item.retention_effects
                    )
                    != expected_effects
                ):
                    return False
            elif kind in {"where", "satisfying", "qualify"}:
                return False
            _verify_body_scope(body, position, state, inline=captures is not None)
            if kind == "projection" and captures is None:
                produced[definition.original.ref] = body
            return True

        for position, ((definition, block, index), body) in enumerate(
            zip(expected, units, strict=True)
        ):
            if index is None:
                _verify_join_unit(
                    request,
                    body,
                    block,
                    position,
                    join_context,
                    state,
                )
                by_join[block.ref] = body
                continue
            if index == "values":
                _verify_values_unit(
                    request,
                    body,
                    definition,
                    block,
                    position,
                    position == len(units) - 1,
                    state,
                )
                produced[definition.original.ref] = body
                continue
            if index == "set":
                _verify_set_unit(
                    request,
                    body,
                    definition,
                    block,
                    position,
                    produced,
                    position == len(units) - 1,
                    state,
                )
                produced[definition.original.ref] = body
                continue
            if index == "result":
                _verify_result_body(
                    request,
                    body,
                    definition,
                    block,
                    position,
                    units[position - 1],
                    position == len(units) - 1,
                    state,
                )
                produced[definition.original.ref] = body
                continue
            if not verify_stage(
                definition,
                block,
                index,
                body,
                position,
                units[position - 1] if position else None,
                position == len(units) - 1,
                None,
            ):
                return False
        block_reads = state.get("block_reads", [])
        if (
            len({id(s) for s in symbols}) != len(symbols)
            # Each operand and column keeps its checked multiplicity above;
            # a shared DAG node can be visited at several authored uses.
            or len({id(e) for e in state["expressions"]}) != len(plan.expressions)
            or {id(e) for e in state["expressions"]}
            != {id(e) for e in plan.expressions}
            or len(block_reads) != len(plan.expression_block_uses)
            or {id(u) for u in block_reads}
            != {id(u) for u in plan.expression_block_uses}
            or request.verification.envelope is not plan.fixed_envelope
            or request.verification.literal_policy is not plan.literal_policy
        ):
            return False
        limits = resource_limits(request)
        bodies = query.bodies
        nodes = (
            state["nodes"]
            + 3 * len(bodies)
            + 2 * sum(len(b.columns) for b in bodies)
            + sum(2 + len(b.columns) for b in bodies if not b.final)
        )
        return nodes == query.nodes and nodes <= limits["nodes"]
    except (AttributeError, TypeError, ValueError, IndexError, KeyError):
        return False


def _row_reads(request, scan, block):
    """Independently rebuild each scan column; the builder's own walk is not reused."""
    reads = []
    for position in range(len(block.inputs)):
        if type(scan) is RowScan:
            link = scan.binding.bindings[position]
            matches = tuple(
                field
                for field in scan.realization.fields
                if field.field is link.canonical.field
            )
            if len(matches) != 1 or link.terminal is not link.canonical:
                return [None]
            realization = rows.field_realization(matches[0])
            if realization is None:
                return [None]
            reads.append(
                rows.StageColumn(
                    position,
                    matches[0].column,
                    link.canonical.ref,
                    realization,
                    field=matches[0],
                    source_port=link.canonical.ref,
                )
            )
            continue
        if type(scan) is RowNamedUse:
            produced = scan.body.columns[position]
            if type(produced) in (nested.CollectColumn, resulting.ResultGroupColumn):
                ports = tuple(
                    item
                    for item in request.plan.stage_ports
                    if item.ref is block.inputs[position]
                )
                if len(ports) != 1:
                    return [None]
                read = _nested_group_read(
                    produced, position=position, port=ports[0], scope=scan.symbol
                )
                if read is None:
                    return [None]
                reads.append(read)
                continue
            column = scan.body.columns[position].column
            if column.terminal is not scan.binding.bindings[position].terminal.ref:
                return [None]
            reads.append(replace(column, position=position, name=f"c{position}"))
            continue
        if type(scan) is RowJoinUse:
            reference = scan.tail.ports[position]
            matches = tuple(
                item for item in scan.body.columns if item.port.ref is reference
            )
            if len(matches) != 1:
                return [None]
            if type(matches[0]) is resulting.ResultGroupColumn:
                ports = tuple(
                    item
                    for item in request.plan.stage_ports
                    if item.ref is block.inputs[position]
                )
                if len(ports) != 1:
                    return [None]
                read = _nested_group_read(
                    matches[0], position=position, port=ports[0], scope=scan.symbol
                )
                if read is None:
                    return [None]
                reads.append(read)
                continue
            reads.append(
                None
                if type(matches[0]) is unnesting.WithheldPort
                else replace(
                    matches[0].column, position=position, name=matches[0].label
                )
            )
            continue
        assert type(scan) is RowStageUse
        produced = scan.body.columns[position]
        if type(produced) in (nested.CollectColumn, resulting.ResultGroupColumn):
            ports = tuple(
                item
                for item in request.plan.stage_ports
                if item.ref is block.inputs[position]
            )
            if len(ports) != 1:
                return [None]
            read = _nested_group_read(
                produced, position=position, port=ports[0], scope=scan.symbol
            )
            if read is None:
                return [None]
            reads.append(read)
            continue
        reads.append(
            replace(
                scan.body.columns[position].column,
                position=position,
                name=f"c{position}",
            )
        )
    return reads


def verify_row_bytes(query, rendered):
    """Independently re-derive every token, range and enclosing expression span."""
    try:
        request = query.request
        if (
            type(rendered) is not RenderedSQL
            or rendered.ast is not query
            or type(rendered.sql) is not bytes
            or type(rendered.events) is not tuple
            or type(rendered.expression_ranges) is not tuple
        ):
            return False
        data = rendered.sql
        data.decode("utf-8")
        if len(data) > resource_limits(request)["sql_bytes"]:
            return False
        events = iter(rendered.events)
        subjects = emission_origin_subjects(request)
        quote = '"' if request.family == "postgres" else "`"
        spans = []
        offset = 0

        def take(kind, role, subject, expected, *, identifier=False):
            nonlocal offset
            event = next(events)
            if (
                type(event) is not RenderingEvent
                or (event.kind, event.role) != (kind, role)
                or event.subject is not subject
                or type(event.start) is not int
                or type(event.end) is not int
                or event.start != offset
                or not event.start < event.end <= len(data)
                or not _same(
                    event.origins, getattr(subjects.get(subject), "origins", ())
                )
            ):
                raise ValueError("token range or ownership")
            token = data[event.start : event.end].decode("utf-8")
            if identifier:
                if not token.startswith(quote) or not token.endswith(quote):
                    raise ValueError("quoting")
                inner, index, decoded = token[1:-1], 0, []
                while index < len(inner):
                    char = inner[index]
                    if char == quote:
                        if index + 1 >= len(inner) or inner[index + 1] != quote:
                            raise ValueError("undoubled identifier quote")
                        index += 1
                    decoded.append(char)
                    index += 1
                if "".join(decoded) != expected:
                    raise ValueError("identifier binding")
            elif token != expected:
                raise ValueError("SQL token")
            offset = event.end
            return event

        def operation_operand(value, position, alias):
            # A narrow PostgreSQL Int operation computed in bigint CASTs its
            # first operand; independently read from the checked realizations.
            start = offset
            if _null_cast(value, position):
                reference = value.original.ref
                take("syntax", "null_cast_open", reference, "CAST(")
                scalar(value.operands[position], alias)
                take(
                    "syntax",
                    "null_cast_close",
                    reference,
                    parameters.anchor_suffix(
                        parameters.PHYSICAL[request.family]["Int"]
                    ),
                )
                spans.append(("null_cast", reference, start, offset))
                return
            if position or not _int8_widened(request.family, value):
                scalar(value.operands[position], alias)
                return
            reference = value.original.ref
            take("syntax", "int8_widen_open", reference, "CAST(")
            scalar(value.operands[0], alias)
            take("syntax", "int8_widen_close", reference, " AS pg_catalog.int8)")
            spans.append(("int8_widen", reference, start, offset))

        def scalar(value, alias):
            start = offset
            if type(value) is rows.SQLListOperation:
                reference = value.original.ref
                read, port = value.read, value.port
                scope = alias if read.scope is None else read.scope.name

                def count():
                    take("identifier", "list_scope", port, scope, identifier=True)
                    take("syntax", "qualifier", reference, ".")
                    take("identifier", "list_count", port, read.count, identifier=True)

                operation = value.operation
                if operation == "len":
                    count()
                    spans.append(("list_operation", reference, start, offset))
                    return
                take("syntax", "list_open", reference, "CASE WHEN ")
                count()
                take("syntax", "list_present", reference, " IS NULL THEN NULL ELSE ")
                if operation == "sum":
                    take(
                        "syntax",
                        "list_sum_open",
                        reference,
                        "COALESCE((SELECT CAST(SUM(CAST(",
                    )
                    scalar(value.operands[0], alias)
                    take(
                        "syntax",
                        "list_sum_cast",
                        reference,
                        " AS pg_catalog.int8)) AS pg_catalog.int8)",
                    )
                else:
                    take("syntax", "list_any_open", reference, "EXISTS (SELECT 1")
                take("syntax", "list_rows_open", reference, " FROM ROWS FROM (")
                for index, array in enumerate(read.arrays):
                    if index:
                        take("syntax", "separator", reference, ", ")
                    take("syntax", "list_function", reference, "pg_catalog.unnest(")
                    take("identifier", "list_scope", port, scope, identifier=True)
                    take("syntax", "qualifier", reference, ".")
                    take("identifier", "list_array", port, array, identifier=True)
                    take("syntax", "list_function_close", reference, ")")
                take("syntax", "list_alias", reference, ") AS ")
                take(
                    "identifier",
                    "list_rows_scope",
                    reference,
                    value.symbol.name,
                    identifier=True,
                )
                take("syntax", "list_columns_open", reference, " (")
                group = _original_collect(read.group)
                if group is None:
                    raise ValueError("list operation group")
                for index in range(len(read.arrays)):
                    if index:
                        take("syntax", "separator", reference, ", ")
                    take(
                        "identifier",
                        "list_column",
                        group.collect.children[index],
                        f"c{index}",
                        identifier=True,
                    )
                take("syntax", "list_columns_close", reference, ")")
                test = (
                    value.operands[0]
                    if operation == "any"
                    else value.operands[1]
                    if len(value.operands) == 2
                    else None
                )
                if test is not None:
                    take("syntax", "list_where", reference, " WHERE ")
                    scalar(test, alias)
                take(
                    "syntax",
                    "list_close",
                    reference,
                    "), 0) END" if operation == "sum" else ") END",
                )
                spans.append(("list_operation", reference, start, offset))
                return
            if type(value) is rows.SQLBlockRead and value.kind in ("in", "not_in"):
                reference = value.original.ref
                target = value.target
                column = rows.block_read_column(target)
                if column is None or len(value.operands) != 1:
                    raise ValueError("membership read shape")
                take("syntax", "in_open", reference, "(")
                scalar(value.operands[0], alias)
                take(
                    "syntax",
                    "in_operator",
                    reference,
                    " NOT IN (" if value.kind == "not_in" else " IN (",
                )
                take("syntax", "in_select", reference, "SELECT ")
                take(
                    "identifier",
                    "in_column_scope",
                    target.use.ref,
                    target.symbol.name,
                    identifier=True,
                )
                take("syntax", "in_column_qualifier", target.use.ref, ".")
                if target.source is not None:
                    relation = target.source.ref
                    take(
                        "identifier",
                        "in_source_column",
                        relation,
                        column[0],
                        identifier=True,
                    )
                    take("syntax", "in_from", reference, " FROM ")
                    take(
                        "identifier",
                        "in_namespace",
                        relation,
                        target.producer.namespace,
                        identifier=True,
                    )
                    take("syntax", "in_qualifier", relation, ".")
                    take(
                        "identifier",
                        "in_relation",
                        relation,
                        target.producer.name,
                        identifier=True,
                    )
                elif _inline_body(target.producer):
                    producer = target.producer
                    take(
                        "identifier",
                        "in_column",
                        producer.columns[0].column.terminal,
                        column[0],
                        identifier=True,
                    )
                    take("syntax", "in_from", reference, " FROM ")
                    take("syntax", "inline_open", producer.block.ref, "(")
                    if type(producer) is resulting.RowResultBody:
                        result_select(producer)
                    else:
                        select(producer)
                    take("syntax", "inline_close", producer.block.ref, ")")
                else:
                    take(
                        "identifier",
                        "in_column",
                        target.producer.cte_columns[0].binding,
                        column[0],
                        identifier=True,
                    )
                    take("syntax", "in_from", reference, " FROM ")
                    take(
                        "identifier",
                        "in_reference",
                        target.producer.block.ref,
                        target.producer.symbol.name,
                        identifier=True,
                    )
                take("syntax", "in_alias", target.use.ref, " AS ")
                take(
                    "identifier",
                    "in_scope",
                    target.use.ref,
                    target.symbol.name,
                    identifier=True,
                )
                take("syntax", "in_close", reference, "))")
                spans.append(("relation_membership", reference, start, offset))
                return
            if type(value) is rows.SQLBlockRead:
                reference = value.original.ref
                target = value.target
                kind = value.kind
                if kind == "scalar":
                    read = (
                        None
                        if value.column is None
                        else rows.block_column(target, value.column)
                    )
                    if read is None:
                        raise ValueError("scalar read column")
                    take("syntax", "scalar_open", reference, "(")
                    take("syntax", "scalar_select", reference, "SELECT ")
                    take(
                        "identifier",
                        "scalar_scope",
                        target.use.ref,
                        target.symbol.name,
                        identifier=True,
                    )
                    take("syntax", "scalar_column_qualifier", reference, ".")
                    take(
                        "identifier",
                        "scalar_column",
                        reference,
                        read[0],
                        identifier=True,
                    )
                elif kind == "exists":
                    take("syntax", "exists_open", reference, "EXISTS (")
                    take("syntax", "exists_select", reference, "SELECT ")
                    take("literal", "exists_sentinel", reference, joining.SENTINEL)
                else:
                    raise ValueError("block read kind")
                take("syntax", f"{kind}_from", reference, " FROM ")
                if target.source is not None:
                    relation = target.source.ref
                    take(
                        "identifier",
                        f"{kind}_namespace",
                        relation,
                        target.producer.namespace,
                        identifier=True,
                    )
                    take("syntax", f"{kind}_qualifier", relation, ".")
                    take(
                        "identifier",
                        f"{kind}_relation",
                        relation,
                        target.producer.name,
                        identifier=True,
                    )
                elif _inline_body(target.producer):
                    producer = target.producer.block.ref
                    take("syntax", "inline_open", producer, "(")
                    if type(target.producer) is resulting.RowResultBody:
                        result_select(target.producer)
                    else:
                        select(target.producer)
                    take("syntax", "inline_close", producer, ")")
                else:
                    take(
                        "identifier",
                        f"{kind}_reference",
                        target.producer.block.ref,
                        target.producer.symbol.name,
                        identifier=True,
                    )
                take("syntax", f"{kind}_alias", target.use.ref, " AS ")
                take(
                    "identifier",
                    f"{kind}_scope",
                    target.use.ref,
                    target.symbol.name,
                    identifier=True,
                )
                if value.predicate is not None:
                    take("syntax", "exists_where", reference, " WHERE ")
                    scalar(value.predicate, alias)
                take("syntax", f"{kind}_close", reference, ")")
                spans.append((kind, reference, start, offset))
                return
            if type(value) is rows.SQLCapturedReference:
                reference = value.original.ref
                take(
                    "identifier",
                    "capture_scope",
                    value.capture.ref,
                    value.scope.name,
                    identifier=True,
                )
                take("syntax", "capture_qualifier", reference, ".")
                take(
                    "identifier",
                    "capture_column",
                    value.column.terminal,
                    value.column.name,
                    identifier=True,
                )
                spans.append(("capture", reference, start, offset))
                return
            if type(value) is rows.SQLStageReference:
                reference = value.original.ref
                take(
                    "identifier",
                    "value_scope",
                    value.port,
                    alias if value.scope is None else value.scope.name,
                    identifier=True,
                )
                take("syntax", "value_qualifier", reference, ".")
                take(
                    "identifier",
                    "value_column",
                    value.column.terminal,
                    value.column.name,
                    identifier=True,
                )
                spans.append(("reference", reference, start, offset))
                return
            if type(value) is rows.SQLParameterRead:
                reference = value.original.ref
                take("syntax", "anchor_open", reference, "CAST(")
                take(
                    "parameter",
                    value.original.parameter.tag,
                    reference,
                    "$" + str(value.use.server_index)
                    if request.family == "postgres"
                    else "?",
                )
                take(
                    "syntax",
                    "anchor_close",
                    reference,
                    parameters.anchor_suffix(
                        value.physical_type, value.realization.storage
                    ),
                )
                spans.append(("anchor", reference, start, offset))
                return
            if type(value) is not rows.SQLOperation:
                constant(value)
                return
            reference = value.original.ref
            if value.kind == "sign":
                operator = value.original.expression.operator
                if operator not in {"+", "-"}:
                    raise ValueError("unary operator")
                take("syntax", "unary_open", reference, "(" + operator)
                operation_operand(value, 0, alias)
                take("syntax", "unary_close", reference, ")")
                spans.append(("unary", reference, start, offset))
                return
            if value.kind == "not":
                take("syntax", "not_open", reference, "(NOT ")
                scalar(value.operands[0], alias)
                take("syntax", "not_close", reference, ")")
                spans.append(("not", reference, start, offset))
                return
            if value.kind == "null_test":
                take("syntax", "is_null_open", reference, "(")
                scalar(value.operands[0], alias)
                take(
                    "syntax",
                    "is_null_test",
                    reference,
                    " IS NOT NULL" if value.original.expression.negated else " IS NULL",
                )
                take("syntax", "is_null_close", reference, ")")
                spans.append(("is_null", reference, start, offset))
                return
            if value.kind == "between":
                take("syntax", "between_open", reference, "(")
                scalar(value.operands[0], alias)
                take("syntax", "between_operator", reference, " BETWEEN ")
                scalar(value.operands[1], alias)
                take("syntax", "between_separator", reference, " AND ")
                scalar(value.operands[2], alias)
                take("syntax", "between_close", reference, ")")
                spans.append(("between", reference, start, offset))
                return
            if value.kind == "scalar_call":
                name = value.original.callee_symbol.name
                spelling = {
                    "postgres": {
                        "lower": "lower",
                        "upper": "upper",
                        "trim": "trim",
                        "len": "length",
                        "replace": "replace",
                        "abs": "abs",
                        "nullif": "NULLIF",
                        "coalesce": "COALESCE",
                        "concat": "",
                    },
                    "mysql": {
                        "lower": "LOWER",
                        "upper": "UPPER",
                        "trim": "TRIM",
                        "len": "CHAR_LENGTH",
                        "replace": "REPLACE",
                        "abs": "ABS",
                        "nullif": "NULLIF",
                        "coalesce": "COALESCE",
                    },
                }[query.request.family].get(name)
                if name == "now":
                    opening = {
                        "postgres": "(statement_timestamp() AT TIME ZONE 'UTC'",
                        "mysql": "UTC_TIMESTAMP(6",
                    }.get(query.request.family)
                    if opening is None or value.operands:
                        raise ValueError("scalar call family")
                    take("syntax", "scalar_call_open", reference, opening)
                    take("syntax", "scalar_call_close", reference, ")")
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name == "round":
                    if query.request.family != "postgres":
                        raise ValueError("scalar call family")
                    if len(value.operands) == 2:
                        take("syntax", "scalar_call_open", reference, "round(")
                        scalar(value.operands[0], alias)
                        take(
                            "syntax",
                            "scalar_call_separator",
                            reference,
                            ", CAST(",
                        )
                        scalar(value.operands[1], alias)
                        take(
                            "syntax",
                            "scalar_call_close",
                            reference,
                            " AS pg_catalog.int4))",
                        )
                    elif (
                        len(value.operands) == 1 and value.realization.tag == "Decimal"
                    ):
                        take("syntax", "scalar_call_open", reference, "round(")
                        scalar(value.operands[0], alias)
                        take("syntax", "scalar_call_close", reference, ")")
                    elif len(value.operands) == 1 and value.realization.tag == "Float":
                        take(
                            "syntax", "scalar_call_open", reference, "(CASE WHEN abs(("
                        )
                        scalar(value.operands[0], alias)
                        take("syntax", "scalar_call_separator", reference, ") - trunc(")
                        scalar(value.operands[0], alias)
                        take(
                            "syntax",
                            "scalar_call_separator",
                            reference,
                            ") ) >= 0.5 THEN trunc(",
                        )
                        scalar(value.operands[0], alias)
                        take(
                            "syntax",
                            "scalar_call_separator",
                            reference,
                            " ) + (CASE WHEN ",
                        )
                        scalar(value.operands[0], alias)
                        take(
                            "syntax",
                            "scalar_call_separator",
                            reference,
                            " < 0 THEN -1.0 ELSE 1.0 END) ELSE trunc(",
                        )
                        scalar(value.operands[0], alias)
                        take("syntax", "scalar_call_close", reference, " ) END)")
                    else:
                        raise ValueError("scalar call arity")
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name in {"lpad", "add_months"}:
                    texts, positions = {
                        "lpad": (
                            (
                                "(CASE WHEN length(",
                                ") >= ",
                                " THEN ",
                                " ELSE lpad(",
                                ", CAST(",
                                " AS pg_catalog.int4), ",
                                ") END)",
                            ),
                            (0, 1, 0, 0, 1, 2),
                        ),
                        "add_months": (
                            (
                                "CAST((",
                                " + make_interval(months => CAST(",
                                " AS pg_catalog.int4))) AS date)",
                            ),
                            (0, 1),
                        ),
                    }[name]
                    if query.request.family == "mysql" and name == "lpad":
                        texts = (
                            "CASE WHEN CHAR_LENGTH(",
                            ") >= ",
                            " THEN ",
                            " ELSE LPAD(",
                            ", ",
                            ", ",
                            ") END",
                        )
                    elif query.request.family != "postgres":
                        raise ValueError("scalar call family")
                    if len(value.operands) != max(positions) + 1:
                        raise ValueError("scalar call family")
                    for index, text in enumerate(texts):
                        take(
                            "syntax",
                            "scalar_call_open"
                            if index == 0
                            else "scalar_call_close"
                            if index == len(positions)
                            else "scalar_call_separator",
                            reference,
                            text,
                        )
                        if index < len(positions):
                            scalar(value.operands[positions[index]], alias)
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name == "date_trunc":
                    if query.request.family != "postgres" or len(value.operands) != 2:
                        raise ValueError("scalar call family")
                    take(
                        "syntax",
                        "scalar_call_open",
                        reference,
                        "CAST(date_trunc("
                        if value.realization.tag == "Date"
                        else "date_trunc(",
                    )
                    scalar(value.operands[0], alias)
                    take(
                        "syntax",
                        "scalar_call_separator",
                        reference,
                        ", CAST(" if value.realization.tag == "Date" else ", ",
                    )
                    scalar(value.operands[1], alias)
                    take(
                        "syntax",
                        "scalar_call_close",
                        reference,
                        (" AS timestamp))" if value.realization.tag == "Date" else ")"),
                    )
                    if value.realization.tag == "Date":
                        take("syntax", "scalar_call_close", reference, " AS date)")
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name == "substr":
                    take(
                        "syntax",
                        "scalar_call_open",
                        reference,
                        "substring("
                        if query.request.family == "postgres"
                        else "SUBSTRING(",
                    )
                    scalar(value.operands[0], alias)
                    take(
                        "syntax",
                        "scalar_call_separator",
                        reference,
                        " FROM " if query.request.family == "postgres" else ", ",
                    )
                    if query.request.family == "postgres":
                        take(
                            "syntax",
                            "scalar_call_index_cast_open",
                            reference,
                            "CAST(",
                        )
                    scalar(value.operands[1], alias)
                    if query.request.family == "postgres":
                        take(
                            "syntax",
                            "scalar_call_index_cast_close",
                            reference,
                            " AS pg_catalog.int4)",
                        )
                    take(
                        "syntax",
                        "scalar_call_separator",
                        reference,
                        " FOR " if query.request.family == "postgres" else ", ",
                    )
                    if query.request.family == "postgres":
                        take(
                            "syntax",
                            "scalar_call_index_cast_open",
                            reference,
                            "CAST(",
                        )
                    scalar(value.operands[2], alias)
                    if query.request.family == "postgres":
                        take(
                            "syntax",
                            "scalar_call_index_cast_close",
                            reference,
                            " AS pg_catalog.int4)",
                        )
                    take("syntax", "scalar_call_close", reference, ")")
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name == "len":
                    assert spelling is not None
                    take(
                        "syntax",
                        "scalar_call_open",
                        reference,
                        "CAST(" + spelling + "(",
                    )
                    scalar(value.operands[0], alias)
                    take(
                        "syntax",
                        "scalar_call_close",
                        reference,
                        ") AS "
                        + (
                            "pg_catalog.int8"
                            if query.request.family == "postgres"
                            else "SIGNED"
                        )
                        + ")",
                    )
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name == "date_of":
                    take(
                        "syntax",
                        "scalar_call_open",
                        reference,
                        "CAST(" if query.request.family == "postgres" else "DATE(",
                    )
                    scalar(value.operands[0], alias)
                    take(
                        "syntax",
                        "scalar_call_close",
                        reference,
                        " AS date)" if query.request.family == "postgres" else ")",
                    )
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name == "same_value":
                    if len(value.operands) != 2:
                        raise ValueError("scalar call arity")
                    take("syntax", "scalar_call_open", reference, "(")
                    scalar(value.operands[0], alias)
                    take(
                        "syntax",
                        "scalar_call_separator",
                        reference,
                        " IS NOT DISTINCT FROM "
                        if query.request.family == "postgres"
                        else " <=> ",
                    )
                    scalar(value.operands[1], alias)
                    take("syntax", "scalar_call_close", reference, ")")
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name in {"contains", "starts_with", "ends_with"}:
                    if len(value.operands) != 2:
                        raise ValueError("scalar call arity")
                    if name == "contains":
                        take(
                            "syntax",
                            "scalar_call_open",
                            reference,
                            "(strpos("
                            if query.request.family == "postgres"
                            else "(INSTR(",
                        )
                        scalar(value.operands[0], alias)
                        take(
                            "syntax",
                            "scalar_call_separator",
                            reference,
                            ", ",
                        )
                        scalar(value.operands[1], alias)
                        take("syntax", "scalar_call_close", reference, ") > 0)")
                    else:
                        function = {"starts_with": "left", "ends_with": "right"}[name]
                        if query.request.family == "mysql":
                            function = function.upper()
                        take(
                            "syntax",
                            "scalar_call_open",
                            reference,
                            "(" + function + "(",
                        )
                        scalar(value.operands[0], alias)
                        take("syntax", "scalar_call_separator", reference, ", ")
                        take(
                            "syntax",
                            "scalar_call_nested_open",
                            reference,
                            "length("
                            if query.request.family == "postgres"
                            else "CHAR_LENGTH(",
                        )
                        scalar(value.operands[1], alias)
                        take("syntax", "scalar_call_nested_close", reference, ")")
                        take("syntax", "scalar_call_operator", reference, " ) = ")
                        scalar(value.operands[1], alias)
                        take("syntax", "scalar_call_close", reference, ")")
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if name in {"sign", "year", "month", "day", "hour", "minute"}:
                    function = name.upper() if query.request.family == "mysql" else name
                    if query.request.family == "postgres" and name in {
                        "year",
                        "month",
                        "day",
                        "hour",
                        "minute",
                    }:
                        take(
                            "syntax",
                            "scalar_call_open",
                            reference,
                            "CAST(EXTRACT(" + name.upper() + " FROM ",
                        )
                        scalar(value.operands[0], alias)
                        take(
                            "syntax",
                            "scalar_call_close",
                            reference,
                            ") AS pg_catalog.int8)",
                        )
                    else:
                        cast_type = (
                            "pg_catalog.int8"
                            if query.request.family == "postgres"
                            else "SIGNED"
                        )
                        take(
                            "syntax",
                            "scalar_call_open",
                            reference,
                            "CAST(" + function + "(",
                        )
                        scalar(value.operands[0], alias)
                        take(
                            "syntax",
                            "scalar_call_close",
                            reference,
                            ") AS " + cast_type + ")",
                        )
                    spans.append(("scalar_call", reference, start, offset))
                    return
                if spelling is None or not value.operands:
                    raise ValueError("scalar call spelling")
                opening, closing = spelling + "(", ")"
                if (
                    name == "nullif"
                    and query.request.family == "mysql"
                    and value.realization.tag == "Timestamp"
                ):
                    # MySQL types this NULLIF as VARCHAR; the cast of its
                    # text is the DATETIME(6) the realization claims.
                    opening = "CAST(CAST(NULLIF("
                    closing = ") AS CHAR) AS DATETIME(6))"
                take("syntax", "scalar_call_open", reference, opening)
                separator = " || " if spelling == "" else ", "
                for position in range(len(value.operands)):
                    if position:
                        take("syntax", "scalar_call_separator", reference, separator)
                    operation_operand(value, position, alias)
                take("syntax", "scalar_call_close", reference, closing)
                spans.append(("scalar_call", reference, start, offset))
                return
            if value.kind == "conditional":
                take("syntax", "conditional_open", reference, "(CASE WHEN ")
                scalar(value.operands[1], alias)
                take("syntax", "conditional_then", reference, " THEN ")
                scalar(value.operands[0], alias)
                take("syntax", "conditional_else", reference, " ELSE ")
                scalar(value.operands[2], alias)
                take("syntax", "conditional_close", reference, " END)")
                spans.append(("conditional", reference, start, offset))
                return
            if value.kind == "membership":
                if len(value.operands) == 1:
                    take(
                        "syntax",
                        "membership_constant",
                        reference,
                        "TRUE" if value.original.expression.negated else "FALSE",
                    )
                else:
                    take("syntax", "membership_open", reference, "(")
                    scalar(value.operands[0], alias)
                    take(
                        "syntax",
                        "membership_operator",
                        reference,
                        " NOT IN (" if value.original.expression.negated else " IN (",
                    )
                    for position, operand in enumerate(value.operands[1:]):
                        if position:
                            take("syntax", "membership_separator", reference, ", ")
                        scalar(operand, alias)
                    take("syntax", "membership_close", reference, "))")
                spans.append(("membership", reference, start, offset))
                return
            if value.kind == "cast":
                take(
                    "syntax",
                    "cast_open",
                    reference,
                    "(CAST(" if value.realization.tag == "Text" else "CAST(",
                )
                scalar(value.operands[0], alias)
                take(
                    "syntax",
                    "cast_close",
                    reference,
                    " AS pg_catalog.float8)"
                    if value.realization.tag == "Float"
                    and query.request.family == "postgres"
                    else " AS DOUBLE)"
                    if value.realization.tag == "Float"
                    else ' AS pg_catalog.text) COLLATE "C")',
                )
                spans.append(("cast", reference, start, offset))
                return
            if value.kind == "comparison" and value.original.expression.operator in {
                "like",
                "not like",
            }:
                take("syntax", "comparison_open", reference, "(")
                scalar(value.operands[0], alias)
                take("syntax", "comparison_operator", reference, operator_token(value))
                scalar(value.operands[1], alias)
                take("syntax", "comparison_escape", reference, " ESCAPE '!'")
                take("syntax", "comparison_close", reference, ")")
                spans.append(("comparison", reference, start, offset))
                return
            if (
                value.kind == "arithmetic"
                and value.original.expression.operator == "%"
                and value.realization.tag == "Float"
                # S15: a MySQL cell is the plain `(l % r)`.
                and query.request.family == "postgres"
            ):
                take(
                    "syntax", "float_remainder_open", reference, FLOAT_REMAINDER_PREFIX
                )
                operation_operand(value, 0, alias)
                take(
                    "syntax",
                    "float_remainder_between",
                    reference,
                    FLOAT_REMAINDER_BETWEEN,
                )
                operation_operand(value, 1, alias)
                take(
                    "syntax", "float_remainder_close", reference, FLOAT_REMAINDER_SUFFIX
                )
                spans.append(("binary", reference, start, offset))
                return
            if (
                query.request.family == "postgres"
                and value.kind == "arithmetic"
                and value.realization.tag == "Decimal"
                and (
                    value.original.expression.operator in {"+", "-"}
                    and len(
                        {
                            rows.realization_of(o, "postgres").storage.get("scale")
                            for o in value.operands
                        }
                    )
                    > 1
                    or {rows.realization_of(o, "postgres").tag for o in value.operands}
                    == {"Decimal", "Int"}
                )
            ):
                precision = value.realization.storage.get("precision")
                scale = value.realization.storage.get("scale")
                if (
                    query.request.family != "postgres"
                    or value.original.expression.operator not in {"+", "-", "*"}
                    or type(precision) is not int
                    or type(scale) is not int
                ):
                    raise ValueError("unrenderable Decimal arithmetic")
                take("syntax", "decimal_arithmetic_open", reference, "CAST((")
                operation_operand(value, 0, alias)
                take("syntax", "arithmetic_operator", reference, operator_token(value))
                operation_operand(value, 1, alias)
                take(
                    "syntax",
                    "decimal_arithmetic_close",
                    reference,
                    f") AS pg_catalog.numeric({precision}, {scale}))",
                )
                spans.append(("binary", reference, start, offset))
                return
            if (
                query.request.family == "mysql"
                and value.kind == "arithmetic"
                and value.original.expression.operator == "*"
                and value.realization.tag == "Float"
                and not all(
                    _float_literal_value(operand) is not None
                    for operand in value.operands
                )
            ):
                # MC.05: the guarded product, its operands x, y three times.
                for position, (guard_role, text) in enumerate(
                    (
                        ("product_guard_open", "CASE WHEN ("),
                        ("arithmetic_operator", " * "),
                        ("product_guard_zero", ") = 0 AND "),
                        ("product_guard_and", " <> 0 AND "),
                        (
                            "product_guard_then",
                            " <> 0 THEN CAST(9223372036854775807 AS SIGNED)"
                            " + CAST(1 AS SIGNED) ELSE (",
                        ),
                        ("arithmetic_operator", " * "),
                        ("product_guard_close", ") END"),
                    )
                ):
                    if position:
                        operation_operand(value, (position - 1) % 2, alias)
                    take("syntax", guard_role, reference, text)
                spans.append(("binary", reference, start, offset))
                return
            opening, operator, closing, role = OPERATORS[value.kind]
            take("syntax", opening, reference, "(")
            operation_operand(value, 0, alias)
            take("syntax", operator, reference, operator_token(value))
            operation_operand(value, 1, alias)
            take("syntax", closing, reference, ")")
            spans.append((role, reference, start, offset))

        def constant(value):
            nodes = parameters.value_nodes(value)
            opened = []
            for node in nodes[:-1]:
                opened.append((node, offset))
                if type(node) is parameters.SQLUnary:
                    take(
                        "syntax",
                        "unary_open",
                        node.original.ref,
                        "(" + node.original.expression.operator,
                    )
                else:
                    take("syntax", "anchor_open", node.original.ref, "CAST(")
            leaf = nodes[-1]
            tag = parameters.tag_of(leaf.original)
            if type(leaf) is parameters.SQLParameter:
                take(
                    "parameter",
                    tag,
                    leaf.site.ref,
                    "$" + str(leaf.use.server_index)
                    if request.family == "postgres"
                    else "?",
                )
            else:
                take(
                    "literal",
                    tag,
                    leaf.site.ref,
                    parameters.literal_token(leaf, request.family),
                )
            for node, start in reversed(opened):
                unary = type(node) is parameters.SQLUnary
                take(
                    "syntax",
                    "unary_close" if unary else "anchor_close",
                    node.original.ref,
                    ")" if unary else parameters.anchor_suffix(node.physical_type),
                )
                spans.append(
                    ("unary" if unary else "anchor", node.original.ref, start, offset)
                )

        def carriers(column, scope, role, subject, expression=None):
            # A nested group: its count, then each array, all under one scope.
            if len(column.carriers) < 2:
                raise ValueError("nested group without arrays")
            for index, (read, label, carrier) in enumerate(column.carriers):
                if index:
                    take("syntax", "separator", carrier, ", ")
                start = offset
                take("identifier", role, subject, scope, identifier=True)
                take("syntax", "qualifier", carrier, ".")
                take(
                    "identifier",
                    "collect_carrier_column",
                    carrier,
                    read,
                    identifier=True,
                )
                if index == 0 and expression is not None:
                    spans.append(("reference", expression, start, offset))
                take("syntax", "alias", carrier, " AS ")
                take("identifier", "label", carrier, label, identifier=True)

        def ordinal(value):
            # ROW_NUMBER over exactly the keys, one per ORDER item, no NULLS.
            reference = value.order.order.ref
            if not value.keys:
                raise ValueError("ordinal without keys")
            take(
                "syntax",
                "ordinal_window",
                reference,
                "ROW_NUMBER() OVER (ORDER BY ",
            )
            for position, (item, name, direction) in enumerate(value.keys):
                if position:
                    take("syntax", "order_separator", item.item.ref, ", ")
                take(
                    "identifier",
                    "order_scope",
                    item.port.ref,
                    value.scope.name,
                    identifier=True,
                )
                take("syntax", "order_qualifier", item.item.ref, ".")
                take(
                    "identifier",
                    "order_column",
                    item.read.terminal,
                    name,
                    identifier=True,
                )
                take(
                    "syntax",
                    "order_direction",
                    item.item.ref,
                    {"asc": " ASC", "desc": " DESC"}[direction],
                )
            take("syntax", "ordinal_window", reference, ")")
            take("syntax", "alias", reference, " AS ")
            take(
                "identifier",
                "ordinal_column",
                reference,
                value.symbol.name,
                identifier=True,
            )

        def collect_lateral(lateral):
            # LEFT ... ON TRUE: one single-row aggregate per parent row that
            # reads only its own collected terminal under its own alias.
            reference = lateral.collect.ref
            target = lateral.target
            unit = target.producer
            use = target.use.ref
            scope = target.symbol.name
            if not lateral.arrays or type(unit) is not resulting.RowResultBody:
                raise ValueError("collect lateral shape")
            take("syntax", "collect_lateral_open", reference, " LEFT JOIN LATERAL (")
            take("syntax", "select", reference, "SELECT ")
            take("syntax", "collect_count", reference, "COUNT(*)")
            take("syntax", "alias", reference, " AS ")
            take("identifier", "label", reference, "n", identifier=True)
            for child, read, order, alias in lateral.arrays:
                take("syntax", "separator", child, ", ")
                take("syntax", "collect_array", child, "ARRAY_AGG(")
                take("identifier", "collect_reference", use, scope, identifier=True)
                take("syntax", "qualifier", child, ".")
                take("identifier", "collect_array", child, read, identifier=True)
                take("syntax", "collect_array_order", child, " ORDER BY ")
                take("identifier", "collect_reference", use, scope, identifier=True)
                take("syntax", "qualifier", child, ".")
                take("identifier", "ordinal_column", child, order, identifier=True)
                take("syntax", "collect_array", child, ")")
                take("syntax", "alias", child, " AS ")
                take("identifier", "label", child, alias, identifier=True)
            take("syntax", "from", reference, " FROM ")
            wrapper = lateral.wrapper
            if wrapper is not None:
                take("syntax", "distinct_wrapper_open", reference, "(")
                take("syntax", "select", reference, "SELECT ")
                for position, ((child, read, _, _), source) in enumerate(
                    zip(lateral.arrays, lateral.sources, strict=True)
                ):
                    if position:
                        take("syntax", "separator", child, ", ")
                    take(
                        "identifier",
                        "result_carry_scope",
                        child,
                        wrapper.name,
                        identifier=True,
                    )
                    take("syntax", "result_carry_qualifier", child, ".")
                    take(
                        "identifier",
                        "result_carry_column",
                        child,
                        source,
                        identifier=True,
                    )
                    take("syntax", "alias", child, " AS ")
                    take("identifier", "label", child, read, identifier=True)
                take("syntax", "separator", lateral.ordinal.order.order.ref, ", ")
                ordinal(lateral.ordinal)
                take("syntax", "from", reference, " FROM ")
            if _inline_body(unit):
                take("syntax", "inline_open", unit.block.ref, "(")
                result_select(unit)
                take("syntax", "inline_close", unit.block.ref, ")")
            else:
                take(
                    "identifier",
                    "collect_reference",
                    unit.block.ref,
                    unit.symbol.name,
                    identifier=True,
                )
            if wrapper is not None:
                take("syntax", "alias", reference, " AS ")
                take(
                    "identifier",
                    "result_scope",
                    reference,
                    wrapper.name,
                    identifier=True,
                )
                take("syntax", "distinct_wrapper_close", reference, ")")
            take("syntax", "alias", use, " AS ")
            take("identifier", "collect_reference", use, scope, identifier=True)
            take("syntax", "collect_lateral_close", reference, ") AS ")
            take(
                "identifier",
                "collect_scope",
                reference,
                lateral.symbol.name,
                identifier=True,
            )
            take("syntax", "collect_on_true", reference, " ON TRUE")

        def select(body):
            scan = body.scan
            alias = scan.symbol.name
            ranked = grouping.ranked_body(request.family, body.aggregation)
            ranks = dict(grouping.ranked_layout(body.aggregation)[1]) if ranked else {}
            if ranked and len(ranks) != len(body.aggregation.values):
                raise ValueError("ranked aggregation beside another aggregate")
            take("syntax", "select", body.block.ref, "SELECT ")
            for position, column in enumerate(body.columns):
                if position:
                    take("syntax", "separator", column.export.ref, ", ")
                if type(column) is nested.CollectColumn:
                    carriers(
                        column,
                        column.lateral.symbol.name,
                        "collect_scope",
                        column.collect.ref,
                    )
                    continue
                if type(column) is resulting.ResultGroupColumn:
                    carriers(
                        column,
                        alias,
                        "result_carry_scope",
                        column.projection_port.ref,
                        expression=column.expression,
                    )
                    continue
                carrier = {
                    RowCarryColumn: ("carry_scope", "carry_qualifier", "carry_column"),
                    grouping.AggregateKeyColumn: (
                        "group_key_scope",
                        "group_key_qualifier",
                        "group_key_column",
                    ),
                    grouping.AggregateProjectionColumn: (
                        "result_scope",
                        "result_qualifier",
                        "result_column",
                    ),
                    windowing.WindowProjectionColumn: (
                        "window_result_scope",
                        "window_result_qualifier",
                        "window_result_column",
                    ),
                }.get(type(column))
                if carrier is not None:
                    take(
                        "identifier",
                        carrier[0],
                        column.input_port,
                        alias,
                        identifier=True,
                    )
                    take("syntax", carrier[1], column.export.ref, ".")
                    take(
                        "identifier",
                        carrier[2],
                        column.read.terminal,
                        column.read.name,
                        identifier=True,
                    )
                elif type(column) is grouping.AggregateValueColumn:
                    if ranked:
                        ranked_value(column, alias, ranks[column])
                    else:
                        aggregate_value(column, alias)
                elif type(column) is windowing.WindowColumn:
                    window_value(column, alias)
                else:
                    scalar(column.value, alias)
                take("syntax", "alias", column.export.ref, " AS ")
                take(
                    "identifier",
                    "label",
                    column.export.ref,
                    column.label,
                    identifier=True,
                )
            if ranked:
                reference = body.aggregation.aggregation.ref
                take("syntax", "from", reference, " FROM ")
                ranked_rows(body, alias, ranks)
            else:
                scan_from(scan, alias)
            select_tail(body, alias)

        def scan_from(scan, alias):
            if type(scan) is RowScan:
                take("syntax", "from", scan.source.ref, " FROM ")
                take(
                    "identifier",
                    "namespace",
                    scan.source.ref,
                    scan.realization.namespace,
                    identifier=True,
                )
                take("syntax", "qualifier", scan.source.ref, ".")
                take(
                    "identifier",
                    "relation",
                    scan.source.ref,
                    scan.realization.name,
                    identifier=True,
                )
                take("syntax", "alias", scan.use.ref, " AS ")
                take(
                    "identifier", "relation_scope", scan.use.ref, alias, identifier=True
                )
            elif type(scan) is RowNamedUse:
                reference = scan.body.block.ref
                take("syntax", "from", reference, " FROM ")
                take(
                    "identifier",
                    "cte_reference",
                    reference,
                    scan.body.symbol.name,
                    identifier=True,
                )
                take("syntax", "alias", scan.use.ref, " AS ")
                take(
                    "identifier", "relation_scope", scan.use.ref, alias, identifier=True
                )
            elif type(scan) is RowJoinUse:
                reference = scan.body.join.ref
                take("syntax", "from", reference, " FROM ")
                take(
                    "identifier",
                    "join_reference",
                    reference,
                    scan.body.symbol.name,
                    identifier=True,
                )
                take("syntax", "alias", scan.tail.ref, " AS ")
                take("identifier", "join_scope", scan.tail.ref, alias, identifier=True)
            else:
                if type(scan) is not RowStageUse:
                    raise ValueError("unknown SQL relation")
                reference = scan.body.block.ref
                take("syntax", "from", reference, " FROM ")
                if _inline_body(scan.body):
                    take("syntax", "inline_open", reference, "(")
                    select(scan.body)
                    take("syntax", "inline_close", reference, ")")
                else:
                    take(
                        "identifier",
                        "stage_reference",
                        reference,
                        scan.body.symbol.name,
                        identifier=True,
                    )
                take("syntax", "alias", scan.block.ref, " AS ")
                take(
                    "identifier", "stage_scope", scan.block.ref, alias, identifier=True
                )

        def select_tail(body, alias):
            # One lateral per nested column, in column order, right after FROM.
            laterals = tuple(
                c.lateral for c in body.columns if type(c) is nested.CollectColumn
            )
            if len(laterals) != len(body.laterals) or any(
                a is not b for a, b in zip(laterals, body.laterals)
            ):
                raise ValueError("collect laterals")
            for lateral in body.laterals:
                collect_lateral(lateral)
            stage = body.aggregation
            if stage is not None and stage.keys:
                take("syntax", "group_by", stage.aggregation.ref, " GROUP BY ")
                for position, column in enumerate(stage.keys):
                    if type(column) is resulting.ResultGroupColumn:
                        # A nested key (D73.05): each carrier, in order.
                        if len(column.carriers) < 2:
                            raise ValueError("nested group key without arrays")
                        for index, (name, _label, subject) in enumerate(
                            column.carriers
                        ):
                            if position or index:
                                take(
                                    "syntax",
                                    "group_separator",
                                    subject if index else column.export.ref,
                                    ", ",
                                )
                            take(
                                "identifier",
                                "result_carry_scope",
                                column.projection_port.ref,
                                alias,
                                identifier=True,
                            )
                            take("syntax", "qualifier", subject, ".")
                            take(
                                "identifier",
                                "collect_carrier_column",
                                subject,
                                name,
                                identifier=True,
                            )
                        continue
                    if position:
                        take("syntax", "group_separator", column.key.ref, ", ")
                    start = offset
                    take(
                        "identifier",
                        "grouping_scope",
                        column.input_port,
                        alias,
                        identifier=True,
                    )
                    take("syntax", "grouping_qualifier", column.key.ref, ".")
                    take(
                        "identifier",
                        "grouping_column",
                        column.read.terminal,
                        column.read.name,
                        identifier=True,
                    )
                    spans.append(("grouping", column.key.ref, start, offset))
            elif stage is not None and body.block.kind.value != "aggregate":
                raise ValueError("grouping outside its aggregation stage")
            window_clause(body.window, alias)
            if body.predicate is not None:
                satisfying = body.block.kind.value == "satisfying"
                take(
                    "syntax",
                    "satisfying" if satisfying else "where",
                    body.predicate.original.ref,
                    " WHERE ",
                )
                scalar(body.predicate.value, alias)

        def ranked_value(column, alias, rank):
            # A MySQL `first` or `last` (Phase77 S13): MAX(CASE WHEN the
            # row's own ROW_NUMBER is 1 THEN its value END).
            reference = column.aggregate.ref
            start = offset
            if (
                column.function not in grouping.ORDERED_VALUE_FUNCTIONS
                or column.spelling != "MAX"
                or column.distinct
                or column.argument_cast is not None
                or column.result_cast is not None
                or column.delimiter is not None
                or column.extra_arguments
                or not column.order_by
            ):
                raise ValueError("ranked aggregate rendering")
            take("syntax", "aggregate_open", reference, "MAX(")
            take("syntax", "aggregate_rank_open", reference, "CASE WHEN ")
            take("identifier", "rank_scope", reference, alias, identifier=True)
            take("syntax", "aggregate_rank_qualifier", reference, ".")
            take("identifier", "rank_column", reference, rank, identifier=True)
            take("syntax", "aggregate_rank_then", reference, " = 1 THEN ")
            scalar(column.argument, alias)
            take("syntax", "aggregate_rank_close", reference, " END")
            take("syntax", "aggregate_close", reference, ")")
            spans.append(("aggregate", reference, start, offset))

        def ranked_rows(body, alias, ranks):
            # Its derived table: each read column once, keys first, then one
            # ROW_NUMBER per `first` or `last` in its own order, `last` in
            # the reversed one, over the body's own scan.
            stage = body.aggregation
            reference = stage.aggregation.ref
            listed, layout = grouping.ranked_layout(stage)
            if dict(layout) != ranks:
                raise ValueError("ranked layout")
            take("syntax", "rank_open", reference, "(SELECT ")
            for position, read in enumerate(listed):
                if position:
                    take("syntax", "rank_separator", reference, ", ")
                take(
                    "identifier", "rank_carry_scope", reference, alias, identifier=True
                )
                take("syntax", "rank_carry_qualifier", reference, ".")
                take(
                    "identifier",
                    "rank_carry_column",
                    read.terminal,
                    read.name,
                    identifier=True,
                )
            for column, name in layout:
                subject = column.aggregate.ref
                take("syntax", "rank_separator", subject, ", ")
                take("syntax", "aggregate_rank_window", subject, "ROW_NUMBER() OVER (")
                if stage.keys:
                    take("syntax", "aggregate_rank_partition", subject, "PARTITION BY ")
                    for position, key in enumerate(stage.keys):
                        if position:
                            take("syntax", "aggregate_rank_separator", subject, ", ")
                        take(
                            "identifier",
                            "rank_partition_scope",
                            subject,
                            alias,
                            identifier=True,
                        )
                        take(
                            "syntax",
                            "aggregate_rank_partition_qualifier",
                            subject,
                            ".",
                        )
                        take(
                            "identifier",
                            "rank_partition_column",
                            key.read.terminal,
                            key.read.name,
                            identifier=True,
                        )
                    take("syntax", "aggregate_rank_spec_separator", subject, " ")
                take("syntax", "aggregate_rank_order", subject, "ORDER BY ")
                for position, item in enumerate(column.order_by):
                    if position:
                        take("syntax", "aggregate_rank_separator", subject, ", ")
                    scalar(item.value, alias)
                    text, role = grouping.rendered_direction(
                        column.function, item.direction
                    )
                    take("syntax", role, subject, text)
                take("syntax", "aggregate_rank_alias", subject, ") AS ")
                take("identifier", "rank_label", subject, name, identifier=True)
            scan_from(body.scan, alias)
            take("syntax", "rank_close", reference, ") AS ")
            take("identifier", "rank_scope", reference, alias, identifier=True)

        def aggregate_value(column, alias):
            reference = column.aggregate.ref
            start = offset
            if (
                query.request.family == "mysql"
                and column.function == "sum"
                and column.argument is not None
                and rows.realization_of(column.argument, "mysql").tag == "Int"
            ):
                # S02: the guarded SUM, the argument read three times.
                if column.distinct or column.argument_cast or column.result_cast:
                    raise ValueError("MySQL sum shape")
                take("syntax", "aggregate_guard_open", reference, "CASE WHEN SUM(")
                scalar(column.argument, alias)
                take(
                    "syntax",
                    "aggregate_guard_high",
                    reference,
                    ") > 9223372036854775807 THEN CAST(9223372036854775807 AS"
                    " SIGNED) + CAST(1 AS SIGNED) WHEN SUM(",
                )
                scalar(column.argument, alias)
                take(
                    "syntax",
                    "aggregate_guard_low",
                    reference,
                    ") < -9223372036854775808 THEN CAST(-9223372036854775808 AS"
                    " SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(",
                )
                scalar(column.argument, alias)
                take("syntax", "aggregate_guard_close", reference, ") AS SIGNED) END")
                spans.append(("aggregate", reference, start, offset))
                return
            if query.request.family == "mysql" and column.function == "filtered_sum":
                # S03: COALESCE(the guarded SUM of CASE WHEN test THEN x END, 0).
                if (
                    column.distinct
                    or column.order_by
                    or column.delimiter is None
                    or column.argument_cast
                    or column.result_cast
                ):
                    raise ValueError("MySQL conditional sum shape")
                take("syntax", "aggregate_zero_open", reference, "COALESCE(")
                for role, text in (
                    ("aggregate_guard_open", "CASE WHEN SUM("),
                    (
                        "aggregate_guard_high",
                        ") > 9223372036854775807 THEN CAST(9223372036854775807 AS"
                        " SIGNED) + CAST(1 AS SIGNED) WHEN SUM(",
                    ),
                    (
                        "aggregate_guard_low",
                        ") < -9223372036854775808 THEN CAST(-9223372036854775808"
                        " AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(",
                    ),
                ):
                    take("syntax", role, reference, text)
                    take("syntax", "aggregate_filter_open", reference, "CASE WHEN ")
                    scalar(column.delimiter, alias)
                    take("syntax", "aggregate_filter_then", reference, " THEN ")
                    scalar(column.argument, alias)
                    take("syntax", "aggregate_filter_close", reference, " END")
                take("syntax", "aggregate_guard_close", reference, ") AS SIGNED) END")
                take("syntax", "aggregate_zero_close", reference, ", 0)")
                spans.append(("aggregate", reference, start, offset))
                return
            if column.function in grouping.GROUP_TEST_FUNCTIONS:
                take("syntax", "aggregate_test_open", reference, "(")
            root = grouping.rooted(query.request.family, column.function)
            if root:
                take("syntax", "aggregate_root_open", reference, "SQRT(")
            if column.function == "filtered_sum":
                take("syntax", "aggregate_zero_open", reference, "COALESCE(")
            if column.function in grouping.ORDERED_VALUE_FUNCTIONS:
                take("syntax", "aggregate_element_open", reference, "(")
            if column.result_cast is not None:
                take("syntax", "aggregate_result_cast_open", reference, "CAST(")
            take("syntax", "aggregate_open", reference, column.spelling + "(")
            if column.function in grouping.FILTERED_FUNCTIONS:
                counted = column.function != "filtered_sum"
                test = column.argument if counted else column.delimiter
                if (
                    column.distinct
                    or column.order_by
                    or test is None
                    or (column.argument_cast is None) is not counted
                ):
                    raise ValueError("conditional aggregate rendering")
                take("syntax", "aggregate_filter_open", reference, "CASE WHEN ")
                scalar(test, alias)
                take("syntax", "aggregate_filter_then", reference, " THEN ")
                if column.function == "group_all":
                    take("syntax", "aggregate_filter_else", reference, "NULL ELSE 1")
                elif counted:
                    take("syntax", "aggregate_filter_one", reference, "1")
                else:
                    take("syntax", "aggregate_argument_cast_open", reference, "CAST(")
                    scalar(column.argument, alias)
                    take(
                        "syntax",
                        "aggregate_argument_cast_close",
                        reference,
                        " AS " + column.argument_cast + ")",
                    )
                take("syntax", "aggregate_filter_close", reference, " END")
            elif column.argument is None:
                take("syntax", "aggregate_row_count", reference, "*")
            elif column.function in grouping.ORDERED_FUNCTIONS:
                if (
                    column.distinct
                    or column.argument_cast is not None
                    or (column.delimiter is None) is (column.function == "string_agg")
                    or not column.order_by
                ):
                    raise ValueError("ordered aggregate rendering")
                scalar(column.argument, alias)
                if column.delimiter is not None:
                    take("syntax", "aggregate_separator", reference, ", ")
                    scalar(column.delimiter, alias)
                take("syntax", "aggregate_order", reference, " ORDER BY ")
                for position, item in enumerate(column.order_by):
                    if position:
                        take("syntax", "aggregate_order_separator", reference, ", ")
                    scalar(item.value, alias)
                    text, role = grouping.rendered_direction(
                        column.function, item.direction
                    )
                    take("syntax", role, reference, text)
            elif column.function == "count_distinct_tuple":
                members = (column.argument, *column.extra_arguments)
                if (
                    not column.distinct
                    or column.argument_cast is not None
                    or column.delimiter is not None
                    or column.order_by
                    or len(members) < 2
                ):
                    raise ValueError("count_distinct_tuple rendering")
                native = request.family == "mysql"
                take("syntax", "aggregate_distinct", reference, "DISTINCT ")
                if not native:
                    take("syntax", "aggregate_tuple_open", reference, "CASE WHEN ")
                    for position, member in enumerate(members):
                        scalar(member, alias)
                        if position == len(members) - 1:
                            take(
                                "syntax",
                                "aggregate_tuple_then",
                                reference,
                                " IS NOT NULL THEN ROW(",
                            )
                        else:
                            take(
                                "syntax",
                                "aggregate_tuple_and",
                                reference,
                                " IS NOT NULL AND ",
                            )
                for position, member in enumerate(members):
                    if position:
                        take("syntax", "aggregate_separator", reference, ", ")
                    scalar(member, alias)
                if not native:
                    take("syntax", "aggregate_tuple_close", reference, ") END")
            elif column.function in grouping.QUANTILE_FUNCTIONS:
                if (
                    column.distinct
                    or column.order_by
                    or column.argument_cast is None
                    or (column.delimiter is None) is not (column.function == "median")
                ):
                    raise ValueError("quantile rendering")
                if column.delimiter is None:
                    take("syntax", "aggregate_fraction", reference, "0.5")
                else:
                    scalar(column.delimiter, alias)
                take(
                    "syntax",
                    "aggregate_within",
                    reference,
                    ") WITHIN GROUP (ORDER BY ",
                )
                take("syntax", "aggregate_argument_cast_open", reference, "CAST(")
                scalar(column.argument, alias)
                take(
                    "syntax",
                    "aggregate_argument_cast_close",
                    reference,
                    " AS " + column.argument_cast + ")",
                )
            else:
                if column.distinct:
                    take("syntax", "aggregate_distinct", reference, "DISTINCT ")
                if column.argument_cast is not None:
                    take("syntax", "aggregate_argument_cast_open", reference, "CAST(")
                scalar(column.argument, alias)
                if column.argument_cast is not None:
                    take(
                        "syntax",
                        "aggregate_argument_cast_close",
                        reference,
                        " AS " + column.argument_cast + ")",
                    )
            take("syntax", "aggregate_close", reference, ")")
            if column.result_cast is not None:
                take(
                    "syntax",
                    "aggregate_result_cast_close",
                    reference,
                    " AS " + column.result_cast + ")",
                )
            if root:
                take("syntax", "aggregate_root_close", reference, ")")
            if column.function == "filtered_sum":
                take("syntax", "aggregate_zero_close", reference, ", 0)")
            if column.function in grouping.GROUP_TEST_FUNCTIONS:
                take(
                    "syntax",
                    "aggregate_test_close",
                    reference,
                    " > 0)" if column.function == "group_any" else " = 0)",
                )
            if column.function in grouping.ORDERED_VALUE_FUNCTIONS:
                take("syntax", "aggregate_element_close", reference, ")[1]")
            spans.append(("aggregate", reference, start, offset))

        def window_specification(specification, reference, alias):
            """The exact OVER body, shared by an inline use and a definition."""
            if specification.partitions:
                take("syntax", "window_partition", reference, "PARTITION BY ")
                for position, (_binding, read) in enumerate(specification.partitions):
                    if position:
                        take("syntax", "window_partition_separator", reference, ", ")
                    take(
                        "identifier",
                        "window_partition_scope",
                        read.terminal,
                        alias,
                        identifier=True,
                    )
                    take("syntax", "window_partition_qualifier", reference, ".")
                    take(
                        "identifier",
                        "window_partition_column",
                        read.terminal,
                        read.name,
                        identifier=True,
                    )
            if specification.orders:
                if specification.partitions:
                    take("syntax", "window_spec_separator", reference, " ")
                take("syntax", "window_order", reference, "ORDER BY ")
                for item in specification.orders:
                    if item.position:
                        take("syntax", "window_order_separator", reference, ", ")
                    take(
                        "identifier",
                        "window_order_scope",
                        item.read.terminal,
                        alias,
                        identifier=True,
                    )
                    take("syntax", "window_order_qualifier", reference, ".")
                    take(
                        "identifier",
                        "window_order_column",
                        item.read.terminal,
                        item.read.name,
                        identifier=True,
                    )
                    take(
                        "syntax",
                        "window_order_direction",
                        reference,
                        " ASC" if item.direction == "asc" else " DESC",
                    )
            frame = specification.frame
            if frame is not None:
                if specification.partitions or specification.orders:
                    take("syntax", "window_frame_separator", reference, " ")
                take(
                    "syntax",
                    "window_frame_unit",
                    reference,
                    windowing.UNIT_SPELLING[frame.unit] + " BETWEEN ",
                )
                take("syntax", "window_frame_start", reference, frame.start[1])
                take("syntax", "window_frame_and", reference, " AND ")
                take("syntax", "window_frame_end", reference, frame.end[1])
                spelling = windowing.EXCLUSION_SPELLING.get(frame.exclusion)
                if spelling is not None:
                    take("syntax", "window_frame_exclusion", reference, " " + spelling)

        def window_clause(stage, alias):
            """Re-derive the generated WINDOW clause, definition by definition."""
            if stage is None or not stage.definitions:
                return
            take("syntax", "window_clause", stage.ref, " WINDOW ")
            for definition in stage.definitions:
                if definition.index:
                    take("syntax", "window_clause_separator", stage.ref, ", ")
                reference = definition.symbol.binding
                take(
                    "identifier",
                    "window_definition",
                    reference,
                    definition.symbol.name,
                    identifier=True,
                )
                take("syntax", "window_definition_as", reference, " AS ")
                start = offset
                take("syntax", "window_spec_open", reference, "(")
                window_specification(definition.specification, reference, alias)
                take("syntax", "window_spec_close", reference, ")")
                spans.append(("window_specification", reference, start, offset))

        def window_value(column, alias):
            """Re-derive one window occurrence's exact bytes from its own plan."""
            reference = column.window.ref
            start = offset
            if column.result_cast is not None:
                take("syntax", "window_result_cast_open", reference, "CAST(")
            take(
                "syntax",
                "window_open",
                reference,
                windowing.SPELLING[column.function] + "(",
            )
            if column.function == "count" and not column.arguments:
                take("syntax", "window_row_count", reference, "*")
            for argument in column.arguments:
                if argument.position:
                    take("syntax", "window_argument_separator", reference, ", ")
                if argument.read is not None:
                    if column.argument_cast is not None:
                        take("syntax", "window_argument_cast_open", reference, "CAST(")
                    take(
                        "identifier",
                        "window_argument_scope",
                        argument.read.terminal,
                        alias,
                        identifier=True,
                    )
                    take("syntax", "window_argument_qualifier", reference, ".")
                    take(
                        "identifier",
                        "window_argument_column",
                        argument.read.terminal,
                        argument.read.name,
                        identifier=True,
                    )
                    if column.argument_cast is not None:
                        take(
                            "syntax",
                            "window_argument_cast_close",
                            reference,
                            " AS " + column.argument_cast + ")",
                        )
                elif argument.parameter is None:
                    take(
                        "literal",
                        "window_argument_literal",
                        reference,
                        argument.literal,
                    )
                elif argument.role not in _COUNT_LOWER:
                    scalar(argument.parameter, alias)
                elif request.family == "postgres":
                    take("syntax", "window_count_open", reference, "CAST(")
                    scalar(argument.parameter, alias)
                    take(
                        "syntax",
                        "window_count_close",
                        reference,
                        " AS pg_catalog.int4)",
                    )
                else:
                    take("parameter", "Int", argument.parameter.original.ref, "?")
            take("syntax", "window_close", reference, ")")
            take("syntax", "window_over", reference, " OVER ")
            specification = column.specification
            if specification.symbol is not None:
                take(
                    "identifier",
                    "window_reference",
                    reference,
                    specification.symbol.name,
                    identifier=True,
                )
            else:
                inner = offset
                take("syntax", "window_spec_open", reference, "(")
                window_specification(specification, reference, alias)
                take("syntax", "window_spec_close", reference, ")")
                spans.append(("window_specification", reference, inner, offset))
            if column.result_cast is not None:
                take(
                    "syntax",
                    "window_result_cast_close",
                    reference,
                    " AS " + column.result_cast + ")",
                )
            spans.append(("window", reference, start, offset))

        def result_select(body):
            scan = body.scan
            alias = scan.symbol.name
            reference = body.block.ref
            take("syntax", "select", reference, "SELECT ")
            if body.distinct is not None:
                take("syntax", "distinct", body.distinct.distinct.ref, "DISTINCT ")
            for position, column in enumerate(body.columns):
                if position:
                    take("syntax", "separator", column.export.ref, ", ")
                if type(column) is resulting.ResultGroupColumn:
                    if body.distinct is not None and request.family != "postgres":
                        raise ValueError("DISTINCT over a nested group")
                    carriers(
                        column,
                        alias,
                        "result_carry_scope",
                        column.projection_port.ref,
                    )
                    continue
                take(
                    "identifier",
                    "result_carry_scope",
                    column.projection_port.ref,
                    alias,
                    identifier=True,
                )
                take("syntax", "result_carry_qualifier", column.export.ref, ".")
                take(
                    "identifier",
                    "result_carry_column",
                    column.read.terminal,
                    column.read.name,
                    identifier=True,
                )
                take("syntax", "alias", column.export.ref, " AS ")
                take(
                    "identifier",
                    "label",
                    column.export.ref,
                    column.label,
                    identifier=True,
                )
            if body.ordinal is not None:
                # The private ordinal of a collected terminal: never in a
                # DISTINCT SELECT, where it would make every row distinct.
                if body.distinct is not None or body.ordinal.order is not body.order:
                    raise ValueError("ordinal placement")
                take("syntax", "separator", body.ordinal.order.order.ref, ", ")
                ordinal(body.ordinal)
            take("syntax", "from", scan.body.block.ref, " FROM ")
            if _inline_body(scan.body):
                take("syntax", "inline_open", scan.body.block.ref, "(")
                select(scan.body)
                take("syntax", "inline_close", scan.body.block.ref, ")")
            else:
                take(
                    "identifier",
                    "stage_reference",
                    scan.body.block.ref,
                    scan.body.symbol.name,
                    identifier=True,
                )
            take("syntax", "alias", scan.boundary.ref, " AS ")
            take(
                "identifier", "result_scope", scan.boundary.ref, alias, identifier=True
            )
            if body.order is not None:
                take("syntax", "order_by", body.order.order.ref, " ORDER BY ")
                for item in body.order.items:
                    reference = item.item.ref
                    if item.position:
                        take("syntax", "order_separator", reference, ", ")
                    start = offset
                    # Every key is a quoted carried column of the stage alias:
                    # a bare ordinal or an output label cannot pass here.
                    take(
                        "identifier",
                        "order_scope",
                        item.port.ref,
                        alias,
                        identifier=True,
                    )
                    take("syntax", "order_qualifier", reference, ".")
                    take(
                        "identifier",
                        "order_column",
                        item.read.terminal,
                        item.read.name,
                        identifier=True,
                    )
                    if item.nulls is not None:
                        raise ValueError("NULL posture spelling")
                    take(
                        "syntax",
                        "order_direction",
                        reference,
                        {"asc": " ASC", "desc": " DESC"}[item.direction],
                    )
                    spans.append(("order_item", reference, start, offset))
            if body.limit is not None:
                reference = body.limit.limit.ref
                take("syntax", "limit", reference, " LIMIT ")
                value = body.limit.limit.value
                if type(value) is not int or isinstance(value, bool) or value < 0:
                    raise ValueError("static limit value")
                event = take("literal", "limit_value", reference, str(value))
                token = data[event.start : event.end].decode("utf-8")
                if (
                    re.fullmatch(r"0|[1-9][0-9]*", token) is None
                    or int(token) != value
                    or body.limit.value != value
                ):
                    raise ValueError("static limit spelling")

        def set_operand_select(unit, operand):
            reference = operand.operand.ref
            alias = operand.symbol.name
            take("syntax", "set_operand_open", reference, "(")
            take("syntax", "select", reference, "SELECT ")
            for position, column in enumerate(operand.columns):
                subject = operand.inputs[position].ref
                if position:
                    take("syntax", "separator", subject, ", ")
                take("identifier", "set_input_scope", subject, alias, identifier=True)
                take("syntax", "set_input_qualifier", subject, ".")
                take(
                    "identifier",
                    "set_input_column",
                    column.terminal,
                    column.name,
                    identifier=True,
                )
                take("syntax", "alias", subject, " AS ")
                take(
                    "identifier",
                    "label",
                    unit.columns[position].export.ref,
                    unit.columns[position].label,
                    identifier=True,
                )
            take("syntax", "from", reference, " FROM ")
            producer = operand.producer
            if type(producer) is BoundSource:
                relation = operand.source.ref
                take(
                    "identifier",
                    "set_namespace",
                    relation,
                    producer.namespace,
                    identifier=True,
                )
                take("syntax", "set_qualifier", relation, ".")
                take(
                    "identifier",
                    "set_relation",
                    relation,
                    producer.name,
                    identifier=True,
                )
            else:
                take(
                    "identifier",
                    "set_reference",
                    producer.block.ref,
                    producer.symbol.name,
                    identifier=True,
                )
            take("syntax", "set_alias", reference, " AS ")
            take("identifier", "set_scope", reference, alias, identifier=True)
            take("syntax", "set_operand_close", reference, ")")

        def set_select(unit):
            reference = unit.body.ref
            operator = (
                " "
                + {"union": "UNION", "intersect": "INTERSECT", "except": "EXCEPT"}[
                    unit.kind.value
                ]
                + " "
                + {"all": "ALL", "distinct": "DISTINCT"}[unit.quantifier.value]
                + " "
            )
            count = len(unit.operands)
            if count < 2:
                raise ValueError("set arity")
            for _ in range(count - 2):
                take("syntax", "set_fold_open", reference, "(")
            set_operand_select(unit, unit.operands[0])
            for position, operand in enumerate(unit.operands[1:], start=1):
                take("syntax", "set_operator", reference, operator)
                set_operand_select(unit, operand)
                if position < count - 1:
                    take("syntax", "set_fold_close", reference, ")")

        def function_select(unit):
            reference = unit.body.ref
            (column,) = unit.columns
            subject = column.source.ref
            binding = unit.scope.name
            take("syntax", "select", reference, "SELECT ")
            take("identifier", "function_scope", subject, binding, identifier=True)
            take("syntax", "function_qualifier", subject, ".")
            take("identifier", "function_column", subject, binding, identifier=True)
            take("syntax", "from", reference, " FROM ")
            take("syntax", "function", reference, "pg_catalog.generate_series")
            take("syntax", "function_open", reference, "(")
            if len(unit.arguments) != 3:
                raise ValueError("table function arity")
            for position, value in enumerate(unit.arguments):
                if position:
                    take("syntax", "separator", reference, ", ")
                take("syntax", "anchor_open", reference, "CAST(")
                take("literal", "Int", reference, str(value))
                take("syntax", "anchor_close", reference, " AS pg_catalog.int8)")
            take("syntax", "function_close", reference, ") AS ")
            take("identifier", "function_alias", reference, binding, identifier=True)
            take("syntax", "function_columns_open", reference, "(")
            take(
                "identifier",
                "function_column_alias",
                subject,
                binding,
                identifier=True,
            )
            take("syntax", "function_columns_close", reference, ")")

        def values_select(unit):
            reference = unit.body.ref
            pg = request.family == "postgres"
            if unit.function is not None:
                function_select(unit)
                return
            labelled = not unit.rows or unit.final
            if labelled:
                take("syntax", "select", reference, "SELECT ")
                for position, column in enumerate(unit.columns):
                    subject = column.source.ref
                    if position:
                        take("syntax", "separator", subject, ", ")
                    if unit.rows:
                        take(
                            "identifier",
                            "values_scope",
                            subject,
                            unit.scope.name,
                            identifier=True,
                        )
                        take("syntax", "values_qualifier", subject, ".")
                        take(
                            "identifier",
                            "values_column",
                            subject,
                            f"c{position}",
                            identifier=True,
                        )
                    else:
                        take("syntax", "anchor_open", subject, "CAST(")
                        take("literal", column.realization.tag, subject, "NULL")
                        take(
                            "syntax",
                            "anchor_close",
                            subject,
                            parameters.anchor_suffix(column.physical),
                        )
                    take("syntax", "alias", subject, " AS ")
                    take(
                        "identifier",
                        "label",
                        column.export.ref,
                        column.label,
                        identifier=True,
                    )
                if not unit.rows:
                    take("syntax", "values_empty", reference, " WHERE FALSE")
                    return
                take("syntax", "values_open", reference, " FROM (")
            take("syntax", "values", reference, "VALUES ")
            for index, row in enumerate(unit.rows):
                if index:
                    take("syntax", "values_row_separator", reference, ", ")
                take("syntax", "values_row_open", reference, "(" if pg else "ROW(")
                if len(row) != len(unit.columns):
                    raise ValueError("values row width")
                for position, (column, value) in enumerate(
                    zip(unit.columns, row, strict=True)
                ):
                    subject = column.source.ref
                    tag = column.realization.tag
                    if position:
                        take("syntax", "separator", subject, ", ")
                    take("syntax", "anchor_open", subject, "CAST(")
                    take(
                        "literal",
                        tag,
                        subject,
                        "NULL"
                        if value is None
                        else parameters.scalar_token(tag, value, request.family),
                    )
                    take(
                        "syntax",
                        "anchor_close",
                        subject,
                        parameters.anchor_suffix(column.physical),
                    )
                take("syntax", "values_row_close", reference, ")")
            if unit.final:
                take("syntax", "values_close", reference, ") AS ")
                take(
                    "identifier",
                    "values_alias",
                    reference,
                    unit.scope.name,
                    identifier=True,
                )
                take("syntax", "values_columns_open", reference, " (")
                for position, column in enumerate(unit.columns):
                    if position:
                        take("syntax", "separator", column.source.ref, ", ")
                    take(
                        "identifier",
                        "values_column_alias",
                        column.source.ref,
                        f"c{position}",
                        identifier=True,
                    )
                take("syntax", "values_columns_close", reference, ")")

        def unnest_rows(item):
            # One single-argument schema-qualified call per array, in one
            # LATERAL ROWS FROM, then one column alias per element column.
            reference = item.original.ref
            producer = item.producer
            unnest = producer.unnest
            if (
                request.family != "postgres"
                or not producer.arrays
                or len(producer.arrays) != len(producer.columns)
            ):
                raise ValueError("Unnest rows shape")
            take("syntax", "unnest_rows_open", reference, "LATERAL ROWS FROM (")
            for index, array in enumerate(producer.arrays):
                if index:
                    take("syntax", "separator", unnest.ref, ", ")
                take("syntax", "unnest_function", unnest.ref, "pg_catalog.unnest(")
                take(
                    "identifier",
                    "unnest_scope",
                    unnest.source,
                    producer.scope.name,
                    identifier=True,
                )
                take("syntax", "qualifier", unnest.source, ".")
                take(
                    "identifier", "unnest_array", unnest.source, array, identifier=True
                )
                take("syntax", "unnest_function_close", unnest.ref, ")")
            take("syntax", "unnest_rows_close", reference, ")")
            take("syntax", "join_alias", reference, " AS ")
            take(
                "identifier",
                "join_scope",
                reference,
                item.symbol.name,
                identifier=True,
            )
            take("syntax", "unnest_columns_open", reference, " (")
            for index, column in enumerate(producer.columns):
                if column.position != index or column.column.name != f"c{index}":
                    raise ValueError("Unnest column alias")
                if index:
                    take("syntax", "separator", reference, ", ")
                take(
                    "identifier",
                    "unnest_column",
                    column.column.terminal,
                    column.column.name,
                    identifier=True,
                )
            take("syntax", "unnest_columns_close", reference, ")")

        def join_relation(item):
            reference = item.original.ref
            producer = item.producer
            if type(producer) is unnesting.UnnestRows:
                unnest_rows(item)
                return
            if type(producer) is BoundSource:
                relation = item.source
                take(
                    "identifier",
                    "join_namespace",
                    relation,
                    producer.namespace,
                    identifier=True,
                )
                take("syntax", "join_qualifier", relation, ".")
                take(
                    "identifier",
                    "join_relation",
                    relation,
                    producer.name,
                    identifier=True,
                )
            elif _inline_body(producer):
                take("syntax", "lateral_open", reference, "LATERAL (")
                if type(producer) is resulting.RowResultBody:
                    result_select(producer)
                else:
                    select(producer)
                take("syntax", "lateral_close", reference, ")")
            else:
                take(
                    "identifier",
                    "join_reference",
                    reference,
                    producer.symbol.name,
                    identifier=True,
                )
            take("syntax", "join_alias", reference, " AS ")
            take(
                "identifier",
                "join_scope",
                reference,
                item.symbol.name,
                identifier=True,
            )

        def join_condition(unit):
            written = 0
            for item in unit.equalities:
                reference = item.original.ref
                if written:
                    take("syntax", "equality_separator", reference, " AND ")
                start = offset
                take("syntax", "equality_open", reference, "(")
                take(
                    "identifier",
                    "equality_scope",
                    item.left_port,
                    item.left_scope.name,
                    identifier=True,
                )
                take("syntax", "equality_qualifier", reference, ".")
                take(
                    "identifier",
                    "equality_column",
                    item.left.terminal,
                    item.left.name,
                    identifier=True,
                )
                take("syntax", "equality_operator", reference, " = ")
                take(
                    "identifier",
                    "equality_scope",
                    item.right_port,
                    item.right_scope.name,
                    identifier=True,
                )
                take("syntax", "equality_qualifier", reference, ".")
                take(
                    "identifier",
                    "equality_column",
                    item.right.terminal,
                    item.right.name,
                    identifier=True,
                )
                take("syntax", "equality_close", reference, ")")
                spans.append(("relationship_equality", reference, start, offset))
                written += 1
            if unit.predicate is not None:
                if written:
                    take("syntax", "condition_separator", unit.join.on, " AND ")
                scalar(unit.predicate, "")
                written += 1
            if not written:
                raise ValueError("empty rendered JOIN condition")

        def join_select(unit):
            reference = unit.join.ref
            left, right = unit.inputs
            # An Unnest is only the right input of a CROSS, INNER or LEFT JOIN.
            if type(left.producer) is unnesting.UnnestRows or (
                type(right.producer) is unnesting.UnnestRows
                and (
                    unit.join.kind not in unnesting.KINDS or unit.membership is not None
                )
            ):
                raise ValueError("Unnest JOIN shape")
            take("syntax", "select", reference, "SELECT ")
            written = 0
            for column in unit.columns:
                # A withheld nested port has no SELECT item.
                if type(column) is unnesting.WithheldPort:
                    continue
                if written:
                    take("syntax", "separator", column.port.ref, ", ")
                written += 1
                if type(column) is resulting.ResultGroupColumn:
                    carriers(
                        column,
                        column.scope.name,
                        "join_column_scope",
                        column.projection_port.ref,
                    )
                    continue
                take(
                    "identifier",
                    "join_column_scope",
                    column.match.ref,
                    column.scope.name,
                    identifier=True,
                )
                take("syntax", "join_column_qualifier", column.port.ref, ".")
                take(
                    "identifier",
                    "join_column",
                    column.read.terminal,
                    column.read.name,
                    identifier=True,
                )
                take("syntax", "alias", column.port.ref, " AS ")
                take(
                    "identifier",
                    "label",
                    column.port.ref,
                    column.label,
                    identifier=True,
                )
            take("syntax", "from", reference, " FROM ")
            join_relation(left)
            if unit.membership is None:
                take(
                    "syntax",
                    "join_kind",
                    reference,
                    " " + joining.NATIVE_KINDS[unit.join.kind] + " ",
                )
                join_relation(right)
                if unit.join.kind is not AuthoredJoinKind.CROSS:
                    take("syntax", "join_on", reference, " ON ")
                    join_condition(unit)
                return
            take(
                "syntax",
                "membership_open",
                reference,
                " WHERE EXISTS ("
                if unit.membership == "exists"
                else " WHERE NOT EXISTS (",
            )
            take("syntax", "membership_select", reference, "SELECT ")
            take("literal", "membership_sentinel", reference, joining.SENTINEL)
            take("syntax", "membership_from", reference, " FROM ")
            join_relation(right)
            take("syntax", "correlation", reference, " WHERE ")
            join_condition(unit)
            take("syntax", "membership_close", reference, ")")

        units = getattr(query, "units", query.bodies)
        if len(units) > 1:
            take("syntax", "with", request.plan.scope, "WITH ")
            for index, unit in enumerate(units[:-1]):
                is_join = type(unit) is joining.JoinBody
                reference = unit.join.ref if is_join else unit.block.ref
                if index:
                    take("syntax", "cte_separator", reference, ", ")
                take(
                    "identifier",
                    "cte_name",
                    reference,
                    unit.symbol.name,
                    identifier=True,
                )
                take("syntax", "cte_columns_open", reference, " (")
                published = tuple(
                    column
                    for column in unit.columns
                    if type(column) is not unnesting.WithheldPort
                )
                groups: dict[int, Any] = {
                    position: column
                    for position, column in enumerate(published)
                    if type(column)
                    in (nested.CollectColumn, resulting.ResultGroupColumn)
                }
                if groups and len(published) != len(unit.cte_columns):
                    raise ValueError("nested group header")
                for position, symbol in enumerate(unit.cte_columns):
                    if position:
                        take("syntax", "terminal_separator", symbol.binding, ", ")
                    take(
                        "identifier",
                        "terminal_column",
                        symbol.binding,
                        symbol.name,
                        identifier=True,
                    )
                    # A nested group's array columns follow its count column.
                    group = groups.get(position)
                    extras: tuple[Any, ...] = (
                        () if group is None else group.carriers[1:]
                    )
                    for index, (_, label, subject) in enumerate(extras):
                        if label != f"{symbol.name}_{index}":
                            raise ValueError("nested group header")
                        take("syntax", "terminal_separator", subject, ", ")
                        take(
                            "identifier",
                            "collect_carrier_column",
                            subject,
                            label,
                            identifier=True,
                        )
                value = getattr(unit, "ordinal", None)
                if value is not None:
                    # The ordinal is the one private column after the terminals.
                    if value.symbol.name != f"c{len(unit.cte_columns)}":
                        raise ValueError("ordinal header")
                    take("syntax", "terminal_separator", value.order.order.ref, ", ")
                    take(
                        "identifier",
                        "ordinal_column",
                        value.order.order.ref,
                        value.symbol.name,
                        identifier=True,
                    )
                take("syntax", "cte_body_open", reference, ") AS (")
                if is_join:
                    join_select(unit)
                elif type(unit) is resulting.RowResultBody:
                    result_select(unit)
                elif type(unit) is setting.SetBody:
                    set_select(unit)
                elif type(unit) is valuing.ValuesBody:
                    values_select(unit)
                else:
                    select(unit)
                take("syntax", "cte_body_close", reference, ")")
            take("syntax", "with_body", units[-1].block.ref, " ")
        if type(units[-1]) is resulting.RowResultBody:
            result_select(units[-1])
        elif type(units[-1]) is setting.SetBody:
            set_select(units[-1])
        elif type(units[-1]) is valuing.ValuesBody:
            values_select(units[-1])
        else:
            select(units[-1])
        if (
            next(events, None) is not None
            or offset != len(data)
            or len(rendered.expression_ranges) != len(spans)
        ):
            return False
        for event, (role, subject, start, end) in zip(
            rendered.expression_ranges, spans, strict=True
        ):
            if (
                type(event) is not RenderingEvent
                or event.kind != "expression_range"
                or event.role != role
                or event.subject is not subject
                or (event.start, event.end) != (start, end)
                or not _same(
                    event.origins, getattr(subjects.get(subject), "origins", ())
                )
            ):
                return False
        return True
    except (
        AttributeError,
        TypeError,
        ValueError,
        IndexError,
        KeyError,
        StopIteration,
        UnicodeError,
    ):
        return False


def verify_row_requirements(request, query, original, generated):
    """Rebuild both denominators from the actual bodies, nodes and premise domains."""
    plan = request.plan
    entries = request.report.report.entries
    units = getattr(query, "units", query.bodies)
    generated_scopes = len(units) > 1
    if (
        type(original) is not tuple
        or len(original) != len(plan.demands)
        or len(entries) != len(plan.demands)
    ):
        return False
    for item, entry, demand in zip(original, entries, plan.demands, strict=True):
        rule = (
            rows.demand_rule(plan, entry)
            or joining.demand_rule(plan, entry)
            or grouping.demand_rule(entry)
            or windowing.demand_rule(entry)
            or resulting.demand_rule(entry)
            or setting.demand_rule(entry)
        )
        if rule is None:
            rule = (
                "R27"
                if entry.family.value == "collection"
                else "R04"
                if entry.family.value == "fixed_literal_transport"
                or (
                    entry.family.value == "expression"
                    and type(plan.expressions[entry.subject.position])
                    not in {
                        row.ProjectSQLReference,
                        row.ProjectSQLJoinedReference,
                        row.ProjectSQLMatchReference,
                        row.ProjectSQLAnyReference,
                        row.ProjectSQLCapturedField,
                        row.ProjectSQLElementReference,
                        grouping.ProjectSQLResultReference,
                        plan_windows.ProjectSQLWindowReference,
                    }
                )
                else "R03"
                if generated_scopes and entry.family.value == "scope"
                else "R01"
                if entry.family.value in {"source_realization", "expression", "scope"}
                else "R02"
            )
        if (
            type(item) is not OriginalRequirement
            or item.entry is not entry
            or entry.demand is not demand
            or item.rule != rule
        ):
            return False
    return verify_row_generated_requirements(request, query, generated)


def verify_row_generated_requirements(request, query, generated):
    """Independent actual-unit denominator; does not call the builder."""
    units = getattr(query, "units", query.bodies)
    generated_scopes = len(units) > 1
    if type(generated) is not tuple:
        return False
    naming = tuple(
        p
        for p in request.premises
        if p.key == "identifier_case" and p.scope == "statement"
    )
    expected = []

    def node_expectations(value):
        for node in rows.rendered_value_nodes(value):
            if type(node) is rows.SQLParameterRead:
                expected.append(
                    (
                        "query_parameter",
                        node.original.ref,
                        "R04",
                        node_premises(request, node.realization, (), "parameter"),
                    )
                )
                continue
            if type(node) is rows.SQLBlockRead:
                if node.kind not in ("exists", "scalar", "in", "not_in"):
                    raise ValueError("block read kind")
                kind = rows.requirement_kind(node)
                expected.append(
                    (
                        kind,
                        node.original.ref,
                        "R11",
                        node_premises(
                            request,
                            node.realization,
                            rows.block_read_operands(node, request.family),
                            kind,
                        ),
                    )
                )
                producer = node.target.producer
                if node.target.source is not None:
                    expected.append(
                        (
                            "qualified_scan",
                            node.target,
                            "R01",
                            applicable_premises(request, producer.owner),
                        )
                    )
                    for field in producer.fields:
                        expected.append(
                            (
                                "source_representation",
                                field,
                                "R02",
                                applicable_premises(request, producer.owner, field),
                            )
                        )
                elif _inline_body(producer):
                    inline_expectations(producer)
                continue
            if type(node) is rows.SQLCapturedReference:
                expected.append(
                    (
                        "capture",
                        node.original.ref,
                        "R11",
                        node_premises(request, node.realization, (), "capture"),
                    )
                )
                continue
            if type(node) is rows.SQLListOperation:
                expected.append(
                    (
                        "list_operation",
                        node.original.ref,
                        "R05",
                        node_premises(
                            request,
                            node.realization,
                            tuple(
                                rows.realization_of(o, request.family)
                                for o in node.operands
                            ),
                            "list_operation",
                        ),
                        (TARGET_CHECKED,) if node.operation == "sum" else (),
                    )
                )
                continue
            if type(node) in {rows.SQLStageReference, rows.SQLOperation}:
                kind = rows.requirement_kind(node)
                operands = (
                    ()
                    if type(node) is rows.SQLStageReference
                    else tuple(
                        rows.realization_of(o, request.family) for o in node.operands
                    )
                )
                expected.append(
                    (
                        kind,
                        node.original.ref,
                        rows.REQUIREMENT_RULES[kind],
                        node_premises(request, node.realization, operands, kind),
                        (TARGET_CHECKED,)
                        if _target_checked(request.family, node)
                        else (grouping.TARGET_CHECKED_BINARY64,)
                        if _float_checked(request.family, node)
                        else (),
                    )
                )
                continue
            for leaf in parameters.value_nodes(node):
                kind = (
                    "unary"
                    if type(leaf) is parameters.SQLUnary
                    else "type_anchor"
                    if type(leaf) is parameters.SQLAnchor
                    else "parameter"
                    if type(leaf) is parameters.SQLParameter
                    else "literal"
                )
                expected.append(
                    (
                        kind,
                        leaf.original.ref,
                        "R04",
                        parameters.anchor_premises(
                            request, kind, parameters.tag_of(leaf.original)
                        ),
                    )
                )

    def join_expectations(unit):
        """Independently list what this JOIN occurrence's structure introduces."""
        join = unit.join
        expected.append(("join", join.ref, joining.join_rule(join.kind), naming))
        for item in unit.inputs:
            expected.append(("join_input", item.original.ref, "R07", naming))
            if type(item.producer) is BoundSource:
                expected.append(
                    (
                        "qualified_scan",
                        item,
                        "R01",
                        applicable_premises(request, item.producer.owner),
                    )
                )
                for field in item.producer.fields:
                    expected.append(
                        (
                            "source_representation",
                            field,
                            "R02",
                            applicable_premises(request, item.producer.owner, field),
                        )
                    )
            elif _inline_body(item.producer):
                expected.append(("lateral_input", item.original.ref, "R11", naming))
                inline_expectations(item.producer)
        for item in unit.equalities:
            expected.append(("relationship_equality", item.original.ref, "R07", naming))
        if unit.predicate is not None:
            expected.append(
                (
                    "match_condition",
                    join.on,
                    "R07",
                    node_premises(
                        request,
                        rows.realization_of(unit.predicate, request.family),
                        (),
                        "match_condition",
                    ),
                )
            )
            node_expectations(unit.predicate)
        if join.kind is AuthoredJoinKind.FULL:
            expected.append(("full_condition", join.ref, "R09", naming))
        if unit.membership is not None:
            expected.append(("membership", join.ref, "R11", naming))
            expected.append(("correlation", join.ref, "R11", naming))
            expected.append(("sentinel", unit.sentinel, "R11", naming))
            if type(unit.inputs[1].producer) in {
                resulting.RowResultBody,
                setting.SetBody,
                valuing.ValuesBody,
            }:
                expected.append(
                    (
                        "complete_right_terminal",
                        unit.inputs[1].original.ref,
                        "R11",
                        naming,
                    )
                )
        for column in unit.columns:
            expected.append(("join_output", column.port.ref, "R07", naming))
            if column.port.nulling:
                expected.append(("null_extension", column.port.ref, "R08", naming))

    def body_expectations(body):
        """One stage body's own structures and values, independently."""
        scan = body.scan
        if type(scan) is RowScan:
            expected.append(
                (
                    "qualified_scan",
                    scan,
                    "R01",
                    applicable_premises(request, scan.realization.owner),
                )
            )
            for field in scan.realization.fields:
                expected.append(
                    (
                        "source_representation",
                        field,
                        "R02",
                        applicable_premises(request, scan.realization.owner, field),
                    )
                )
        elif type(scan) is RowNamedUse:
            expected.append(("named_use", scan.use.ref, "R03", naming))
            for link in scan.binding.bindings:
                expected.append(
                    ("immediate_terminal", link.terminal.ref, "R03", naming)
                )
        elif type(scan) is RowJoinUse:
            expected.append(("join_use", scan.tail.ref, "R07", naming))
            for symbol in scan.body.cte_columns:
                expected.append(("join_terminal", symbol.binding, "R07", naming))
        elif _inline_body(scan.body):
            expected.append(("inline_stage_use", scan.block.ref, "R11", naming))
        else:
            expected.append(("stage_use", scan.block.ref, "R03", naming))
            for symbol in scan.body.cte_columns:
                expected.append(("stage_terminal", symbol.binding, "R03", naming))
        operators = tuple(
            p
            for p in request.premises
            if p.scope == "statement" and p.key == "operator_environment"
        )
        if body.aggregation is not None:
            expected.append(
                ("aggregation", body.aggregation.aggregation.ref, "R12", operators)
            )
        for column in body.columns:
            if type(column) in (RowCarryColumn, resulting.ResultGroupColumn):
                expected.append(("carry_projection", column.export.ref, "R05", ()))
                continue
            if type(column) is nested.CollectColumn:
                # The lateral, its count and each child's array; a DISTINCT
                # let's ordinal wrapper; a captured let's own bodies.
                collect = column.collect
                lateral = column.lateral
                expected.append(("collect_lateral", collect.ref, "R27", naming))
                expected.append(("collect_count", collect.export, "R27", ()))
                for child in collect.children:
                    expected.append(("collect_array", child, "R27", ()))
                if lateral.wrapper is not None:
                    # The terminal's own ORDER, as for a terminal's ordinal; a
                    # compiled plan has no live ORDER record (S09).
                    order = lateral.target.producer.order.order
                    expected.append(("collect_ordinal", order.ref, "R27", ()))
                    expected.append(
                        ("read_only_select_bytes", lateral.wrapper, "R23", ())
                    )
                if _inline_body(lateral.target.producer):
                    inline_expectations(lateral.target.producer)
                expected.append(("read_only_select_bytes", lateral, "R23", ()))
                continue
            if type(column) is grouping.AggregateKeyColumn:
                expected.append(("group_key", column.key.ref, "R12", operators))
                continue
            if type(column) is grouping.AggregateValueColumn:
                # Q1: only a PostgreSQL SUM(Int), or a MySQL one in its cell
                # (S02), rests on the target's checked bigint narrowing rather
                # than a static range, and only a PostgreSQL sum, avg, variance
                # or deviation of a Float, or a MySQL variance or deviation of
                # one (S05), on its checked binary64 overflow.
                argument_tag = (
                    None
                    if column.argument is None
                    else rows.realization_of(column.argument, request.family).tag
                )
                expected.append(
                    (
                        "aggregate",
                        column.aggregate.ref,
                        "R13",
                        operators,
                        (grouping.TARGET_CHECKED_BINARY64,)
                        if request.family == "mysql"
                        and column.function in grouping.SPREAD_FUNCTIONS
                        and argument_tag == "Float"
                        else (TARGET_CHECKED,)
                        if request.family == "mysql"
                        and column.function in {"sum", "filtered_sum"}
                        and argument_tag == "Int"
                        else ()
                        if request.family != "postgres"
                        else (grouping.TARGET_CHECKED_BINARY64,)
                        if column.function in {"sum", "avg", *grouping.SPREAD_FUNCTIONS}
                        and argument_tag == "Float"
                        else (rows.TARGET_CHECKED_DECIMAL,)
                        if column.function == "sum" and argument_tag == "Decimal"
                        else (TARGET_CHECKED,)
                        if column.function in {"sum", "filtered_sum"}
                        else (),
                    )
                )
                if column.argument is not None:
                    node_expectations(column.argument)
                if column.delimiter is not None:
                    node_expectations(column.delimiter)
                for extra in column.extra_arguments:
                    node_expectations(extra)
                for order in column.order_by:
                    node_expectations(order.value)
                continue
            if type(column) is grouping.AggregateProjectionColumn:
                expected.append(("result_projection", column.projection.ref, "R12", ()))
                continue
            if type(column) is windowing.WindowColumn:
                # Q1 over a window: a PostgreSQL SUM(Int), as a grouped one.
                expected.append(
                    (
                        "window_computation",
                        column.window.ref,
                        "R14",
                        operators,
                        (TARGET_CHECKED,)
                        if column.function == "sum" and request.family == "postgres"
                        else (),
                    )
                )
                expected.append(
                    ("window_specification", column.window.policy, "R15", ())
                )
                expected.extend(
                    (
                        "query_parameter",
                        argument.parameter.original.ref,
                        "R04",
                        node_premises(
                            request, argument.parameter.realization, (), "parameter"
                        ),
                    )
                    for argument in column.arguments
                    if argument.parameter is not None
                )
                # R15-INT-OFFSET-V1, enumerated from the retained policy's own
                # frame rather than from the candidate's rendered bounds.
                from pietto._project.project_sql_emission_contract import (
                    CompiledPreparedEmission,
                )

                if type(request) is CompiledPreparedEmission:
                    from pietto._project.project_compiled_schema import Address

                    records = request.verification.completed.root.records
                    described = records[
                        Address(column.window.ref.kind, column.window.ref.position)
                    ]
                    specification = records[described.get("specification")]
                    frame = specification.get("frame")
                    offsets = (
                        ()
                        if frame is None
                        else tuple(b for b in frame[1:3] if b[1] is not None)
                    )
                else:
                    try:
                        frame, offsets = _window_frame_expectation(
                            windowing.window_policies(request.plan)[column.window.ref]
                        )
                    except (KeyError, ValueError):
                        frame, offsets = None, ()
                if offsets:
                    expected.append(
                        ("window_frame_offset_domain", column.window.policy, "R15", ())
                    )
                    if frame is not None and frame[0] == "range":
                        expected.append(
                            (
                                "window_range_arithmetic",
                                column.window.policy,
                                "R15",
                                operators,
                            )
                        )
                for _binding, read in column.specification.partitions:
                    expected.append(
                        ("window_partition_comparison", read.terminal, "R14", ())
                    )
                for item in column.specification.orders:
                    expected.append(
                        ("window_order_comparison", item.read.terminal, "R14", ())
                    )
                continue
            if type(column) is windowing.WindowProjectionColumn:
                expected.append(
                    ("window_result_projection", column.projection.ref, "R17", ())
                )
                continue
            expected.append(("computed_projection", column.export.ref, "R05", ()))
            node_expectations(column.value)
        if body.predicate is not None:
            satisfying = body.block.kind.value == "satisfying"
            expected.append(
                (
                    "satisfying_root" if satisfying else "predicate_root",
                    body.predicate.original.ref,
                    "R12" if satisfying else "R06",
                    operators,
                )
            )
            node_expectations(body.predicate.value)
        expected.append(("read_only_select_bytes", body, "R23", ()))

    def inline_expectations(body):
        """An inline let's bodies, innermost first."""
        inner = _inline_reads(body)
        if inner is not None:
            inline_expectations(inner)
        if type(body) is resulting.RowResultBody:
            result_expectations(body)
        else:
            body_expectations(body)

    for unit in units[:-1]:
        is_join = type(unit) is joining.JoinBody
        expected.append(
            (
                "cte_definition",
                unit.join.ref if is_join else unit.block.ref,
                "R03",
                naming,
            )
        )
        for symbol in unit.cte_columns:
            expected.append(("terminal_column", symbol.binding, "R03", naming))
    encoding = tuple(
        p
        for p in request.premises
        if p.scope == "statement" and p.key == "client_encoding"
    )

    def result_expectations(unit):
        """Independently list what one result body's own structures introduce."""
        if _inline_body(unit.scan.body):
            # A capturing let's ORDER BY and LIMIT over its inline projection.
            expected.append(
                ("inline_stage_use", unit.scan.body.block.ref, "R11", naming)
            )
        else:
            expected.append(("stage_use", unit.scan.body.block.ref, "R03", naming))
        for symbol in unit.scan.body.cte_columns:
            expected.append(("stage_terminal", symbol.binding, "R03", naming))
        if unit.distinct is not None:
            expected.append(
                ("distinct_quotient", unit.distinct.distinct.ref, "R18", ())
            )
            for field, column in zip(unit.distinct.fields, unit.columns, strict=True):
                expected.append(
                    (
                        "quotient_field_comparison",
                        field.ref,
                        "R18",
                        encoding if resulting.text_compared(column) else (),
                    )
                )
        if unit.order is not None:
            expected.append(("relation_ordering", unit.order.order.ref, "R19", ()))
            for item in unit.order.items:
                expected.append(
                    (
                        "order_item",
                        item.item.ref,
                        "R19",
                        encoding if item.read.realization.tag == "Text" else (),
                    )
                )
                if item.read.realization.nullable is not False:
                    expected.append(("order_null_posture", item.item.ref, "R19", ()))
        if unit.limit is not None:
            expected.append(("static_limit", unit.limit.limit.ref, "R21", ()))
        if not unit.final and (unit.order is not None or unit.limit is not None):
            expected.append(("inner_result_boundary", unit.block.ref, "R21", naming))
        for column in unit.columns:
            expected.append(
                ("result_terminal_column", column.output.ref, "R03", naming)
            )
        if unit.ordinal is not None:
            expected.append(
                ("collect_ordinal", unit.ordinal.order.order.ref, "R27", ())
            )
        expected.append(("read_only_select_bytes", unit, "R23", ()))

    def set_expectations(unit):
        """Independently list what one SET unit's own structures introduce."""
        expected.append(("set_operation", unit.body.ref, "R22", naming))
        for operand in unit.operands:
            expected.append(("set_operand", operand.operand.ref, "R22", naming))
            if operand.source is not None:
                expected.append(
                    (
                        "qualified_scan",
                        operand.producer,
                        "R01",
                        applicable_premises(request, operand.producer.owner),
                    )
                )
                for field in operand.producer.fields:
                    expected.append(
                        (
                            "source_representation",
                            field,
                            "R02",
                            applicable_premises(request, operand.producer.owner, field),
                        )
                    )
        for column in unit.columns:
            expected.append(
                (
                    "set_column",
                    column.source.ref,
                    "R22",
                    encoding if column.realization.tag == "Text" else (),
                )
            )
        if unit.body.requires_equivalence:
            expected.append(("set_row_equivalence", unit.body.ref, "R22", ()))
        expected.append(("read_only_select_bytes", unit, "R23", ()))

    def values_expectations(unit):
        """Independently list what one VALUES unit's own structures introduce."""
        if unit.function is not None:
            expected.append(("table_function", unit.body.ref, "R04", naming))
            for column in unit.columns:
                expected.append(("values_column", column.source.ref, "R02", ()))
            expected.append(("read_only_select_bytes", unit, "R23", ()))
            return
        expected.append(("values_rows", unit.body.ref, "R04", naming))
        for column in unit.columns:
            expected.append(
                (
                    "values_column",
                    column.source.ref,
                    "R02",
                    encoding if column.realization.tag == "Text" else (),
                )
            )
        expected.append(("read_only_select_bytes", unit, "R23", ()))

    for unit in units:
        if type(unit) is joining.JoinBody:
            join_expectations(unit)
            continue
        if type(unit) is setting.SetBody:
            set_expectations(unit)
            continue
        if type(unit) is valuing.ValuesBody:
            values_expectations(unit)
            continue
        if type(unit) is resulting.RowResultBody:
            result_expectations(unit)
            continue
        body_expectations(unit)
    if generated_scopes:
        expected.append(("nonrecursive_with_bytes", query, "R23", ()))
    if len(expected) != len(generated):
        return False
    for requirement, (kind, subject, rule, premises, *evidence) in zip(
        generated, expected, strict=True
    ):
        if (
            type(requirement) is not GeneratedRequirement
            or requirement.subject is not subject
            or (requirement.kind, requirement.rule) != (kind, rule)
            or not _same(requirement.premises, premises)
            or requirement.evidence != (evidence[0] if evidence else ())
        ):
            return False
    return True


def verify_row_parameters(artifact):
    plan, query = artifact.request.plan, artifact.ast
    if not _same(artifact.fixed_values, plan.fixed_envelope.values):
        return False
    leaves = row_parameter_leaves(query)
    tokens = [event for event in artifact.rendered.events if event.kind == "parameter"]
    if (
        type(artifact.parameter_uses) is not tuple
        or len(artifact.parameter_uses) != len(leaves)
        or len(tokens) != len(leaves)
        or len(leaves) > resource_limits(artifact.request)["parameters"]
    ):
        return False
    seen = {}
    for ordinal, (use, leaf, token) in enumerate(
        zip(artifact.parameter_uses, leaves, tokens, strict=True)
    ):
        named = type(leaf) is rows.SQLParameterRead
        owner = leaf.original.parameter if named else leaf.original.use.slot
        if owner not in seen:
            seen[owner] = (len(seen) + 1, use.physical_type)
        index, physical = seen[owner]
        if (
            type(use) is not parameters.NativeUse
            or use is not leaf.use
            or use.original is not leaf.original
            or (use.slot, use.parameter) != ((None, owner) if named else (owner, None))
            or type(use.ordinal) is not int
            or use.ordinal != ordinal
            or type(use.server_index) is not int
            or use.server_index
            != (ordinal + 1 if artifact.request.family == "mysql" else index)
            or use.physical_type != physical
            or token.subject is not (leaf.original.ref if named else leaf.site.ref)
        ):
            return False
    # Every slot is used; a declared parameter may be unread.
    return all(slot in seen for slot in plan.literal_slots) and all(
        owner in plan.literal_slots or any(owner is p for p in plan.parameters)
        for owner in seen
    )
