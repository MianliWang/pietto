"""Pure, explicit source realization over current verified planning authority."""

from __future__ import annotations

from dataclasses import dataclass, field
import json
import math
import re
from typing import Any

from pietto.ast_nodes import DottedNameExpr, NameExpr, SourceDef, TypeDef
from pietto._project import project_sql_plan as plans
from pietto._project import project_sql_plan_target_assessment as targets
from pietto._project.project_sql_plan_verification import ProjectSQLPlanVerification
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from pietto._project.project_sql_emission_scopes import (
    EmissionLayout,
    build_emission_layout,
    reference_source_ports,
)
from pietto._project.model import ProjectResolvedTypeKind
from pietto._project.project_compiled_schema import nests_within
from pietto._project.trusted_source import require_trusted_sources
from pietto._project.project_query_block_ir import ProjectIRReusedEffectiveOutput
from pietto.semantic.analyzer import _decimal_precision_scale_fact
from pietto.semantic.capability_profiles import (
    CapabilityProfileTarget,
    CapabilityProfileTargetKind,
)

__all__: tuple[str, ...] = ()

MAX_INPUT_BYTES = 1024 * 1024
MAX_SOURCES = 4096
MAX_FIELDS = 32768
MAX_DEPTH = 128
MAX_SQL_BYTES = 8 * 1024 * 1024
MAX_ARTIFACT_BYTES = 16 * 1024 * 1024
MAX_NODES = 32768
MAX_PARAMETERS = 65535  # D70.07: the PostgreSQL and MySQL protocol ceiling
RELEASES = {"postgres": "18.6", "mysql": "8.4.12"}
CODES = {
    "PIE-B1001": "SOURCE_REALIZATION",
    "PIE-B1002": "REPRESENTATION",
    "PIE-B1003": "UNSUPPORTED_RULE",
    "PIE-B1004": "MISSING_EVIDENCE",
    "PIE-B1005": "PREMISE_CONFLICT",
    "PIE-B1006": "UNFULFILLED_REQUIREMENT",
    "PIE-B1007": "TARGET_RESOURCE",
    "PIE-B1008": "ARTIFACT_INTEGRITY",
}


def canonical(value: object) -> bytes:
    return json.dumps(
        value,
        ensure_ascii=False,
        sort_keys=True,
        separators=(",", ":"),
        allow_nan=False,
    ).encode("utf-8")


def _nonfinite(_: str) -> float:
    raise ValueError("nonfinite")


def _finite(text: str) -> float:
    """A JSON number with a fraction or an exponent, which must be finite:
    `1e400` overflows to infinity, as `Infinity` reads."""

    value = float(text)
    if not math.isfinite(value):
        raise ValueError("nonfinite")
    return value


def unique_pairs(items):
    result = {}
    for key, value in items:
        if key in result:
            raise ValueError("duplicate key")
        result[key] = value
    return result


@dataclass(frozen=True, slots=True)
class InputError:
    kind: str
    message: str
    path: str | None = None


@dataclass(frozen=True, slots=True, eq=False)
class Blocker:
    code: str
    detail: str
    subject: object = None
    location: object = None
    related: tuple[object, ...] = ()


@dataclass(frozen=True, slots=True, eq=False)
class BoundField:
    ordinal: int
    name: str
    column: str
    representation: bytes
    field: Any
    resolution: Any
    decimal_expression: Any
    decimal: Any
    scalar_meaning: Any = None


@dataclass(frozen=True, slots=True, eq=False)
class BoundSource:
    owner: Any
    selector: bytes
    namespace: str
    name: str
    fields: tuple[BoundField, ...]
    position: int


@dataclass(frozen=True, slots=True, eq=False)
class Premise:
    position: int
    key: str
    scope: object
    value: bytes


@dataclass(frozen=True, slots=True, eq=False, init=False)
class PreparedEmission:
    verification: ProjectSQLPlanVerification
    accepted_bytes: bytes
    normalized_bytes: bytes
    family: str
    release: str
    sources: tuple[BoundSource, ...]
    premises: tuple[Premise, ...]
    target_request: targets.ProjectSQLTargetRequest
    report: Any
    source_map: Any
    assessment: Any
    layout: EmissionLayout
    input_blockers: tuple[Blocker, ...]
    _accepted: tuple[object, ...]
    scalar_meaning: Any

    def __init__(self) -> None:
        raise TypeError("Emission inputs require explicit preparation.")

    @property
    def plan(self) -> plans.ProjectSQLPlan:
        value = self.verification.plan
        if type(value) is not plans.ProjectSQLPlan:
            raise ValueError("Prepared emission requires a concrete plan.")
        return value


@dataclass(frozen=True, slots=True, eq=False)
class PreparationFailure:
    errors: tuple[InputError, ...] = ()
    blockers: tuple[Blocker, ...] = ()
    diagnostics: tuple[Any, ...] = ()

    family: str | None = None


def _error(
    errors, path, message="Invalid emission contract structure.", *, selector=False
):
    errors.append(
        InputError(
            "emission_selector" if selector else "emission_contract_schema",
            message,
            path,
        )
    )


def bounded_listing(names) -> str:
    """At most ten sorted names, then how many more there are."""
    ordered = sorted(set(names))
    shown = ", ".join(ordered[:10]) or "none"
    return shown if len(ordered) <= 10 else f"{shown}, and {len(ordered) - 10} more"


def _object(value, keys, path, errors):
    """The object with exactly `keys`; an error names only expected keys, never
    a key the contract added."""
    expected = ", ".join(keys)
    if type(value) is not dict:
        _error(errors, path, f"Expected an object with the keys: {expected}.")
        return None
    if set(value) != set(keys):
        missing = [key for key in keys if key not in value]
        unexpected = len(set(value) - set(keys))
        problems = [f"missing key {key}" for key in missing]
        if unexpected:
            problems.append(f"{unexpected} unexpected key{'s' * (unexpected > 1)}")
        _error(
            errors,
            path
            if not missing
            else "/".join((*(() if path is None else (path,)), missing[0])),
            f"Invalid emission contract object: {', '.join(problems)}; expected"
            f" exactly the keys: {expected}.",
        )
        return None
    return value


def _text(value):
    return (
        type(value) is str
        and bool(value)
        and not any(0xD800 <= ord(c) <= 0xDFFF for c in value)
    )


def _integer(value, minimum=0):
    return type(value) is int and value >= minimum


def _selector(value, path, errors, owners):
    value = _object(value, ("module", "kind", "name"), path, errors)
    if value is None:
        return None
    modules = {module for module, _name in owners}
    for key, valid, message in (
        (
            "module",
            _text(value["module"]),
            "Source selector module must be a non-empty string; modules with"
            f" sources: {bounded_listing(modules)}.",
        ),
        ("kind", value["kind"] == "source", 'Source selector kind must be "source".'),
        (
            "name",
            _text(value["name"]),
            "Source selector name must be a non-empty string.",
        ),
    ):
        if not valid:
            _error(errors, f"{path}/{key}", message, selector=True)
            return None
    matches = owners.get((value["module"], value["name"]), ())
    if not matches:
        if value["module"] not in modules:
            message = (
                "Source selector module declares no source; modules with sources:"
                f" {bounded_listing(modules)}."
            )
            if "\\" in value["module"]:
                message += " Module paths use / as the separator."
        else:
            names = (name for module, name in owners if module == value["module"])
            message = (
                f"{value['module']} declares no source of the selector's name;"
                f" its sources: {bounded_listing(names)}."
            )
        _error(errors, path, message, selector=True)
        return None
    if len(matches) != 1:
        _error(errors, path, "Source selector is absent or ambiguous.", selector=True)
        return None
    return matches[0]


STORAGE_KEYS = {
    key: ("kind",)
    for key in (
        "pg_int2",
        "pg_int4",
        "pg_int8",
        "pg_bool",
        "pg_text",
        "pg_uuid",
        "pg_float8",
        "my_smallint",
        "my_int",
        "my_bigint",
        "my_bool01",
        "my_uuid_bytes",
        "my_double",
    )
} | {
    "pg_numeric": ("kind", "precision", "scale"),
    "my_decimal": ("kind", "precision", "scale"),
    "my_varchar": ("kind", "length"),
    "pg_timestamp": ("kind", "fractional_seconds"),
    "my_datetime": ("kind", "fractional_seconds"),
    "pg_date": ("kind",),
    "my_date": ("kind",),
}
DOMAIN_KEYS = {
    "int_range": ("kind", "min", "max"),
    "bool01": ("kind",),
    "text": ("kind", "max_characters", "encoding", "collation", "padding"),
    "decimal": ("kind", "precision", "scale"),
    "timestamp": ("kind",),
    "uuid": ("kind", "encoding"),
    "finite_float": ("kind", "format"),
    "date": ("kind",),
}


def _domain(value, path, errors):
    kind = value.get("kind") if type(value) is dict else None
    if type(kind) is not str or kind not in DOMAIN_KEYS:
        _error(errors, path, f"Domain kind must be one of: {', '.join(DOMAIN_KEYS)}.")
        return False
    if _object(value, DOMAIN_KEYS[kind], path, errors) is None:
        return False
    valid = True
    if kind == "int_range":
        valid = all(
            type(value[k]) is str
            and re.fullmatch(r"-?(0|[1-9][0-9]*)", value[k])
            and len(value[k]) <= 128
            for k in ("min", "max")
        )
        if valid:
            valid = int(value["min"]) <= int(value["max"])
    elif kind == "text":
        valid = _integer(value["max_characters"]) and all(
            _text(value[k]) for k in ("encoding", "collation", "padding")
        )
    elif kind == "decimal":
        valid = (
            _integer(value["precision"], 1)
            and _integer(value["scale"])
            and value["scale"] <= value["precision"]
        )
    elif kind == "uuid":
        valid = value["encoding"] == "standard_bytes"
    elif kind == "finite_float":
        valid = value["format"] == "binary64"
    if not valid:
        _error(errors, path)
    return bool(valid)


def _representation(value, path, errors):
    value = _object(value, ("storage", "nullable", "domain"), path, errors)
    if value is None:
        return False
    count = len(errors)
    storage = value["storage"]
    kind = storage.get("kind") if type(storage) is dict else None
    if type(kind) is not str or kind not in STORAGE_KEYS:
        _error(
            errors,
            path + "/storage",
            f"Storage kind must be one of: {', '.join(STORAGE_KEYS)}.",
        )
    elif _object(storage, STORAGE_KEYS[kind], path + "/storage", errors) is not None:
        if "precision" in storage and not (
            _integer(storage["precision"], 1)
            and _integer(storage["scale"])
            and storage["scale"] <= storage["precision"]
        ):
            _error(errors, path + "/storage")
        if "length" in storage and not _integer(storage["length"], 1):
            _error(errors, path + "/storage")
        if "fractional_seconds" in storage and (
            type(storage["fractional_seconds"]) is not int
            or storage["fractional_seconds"] != 6
        ):
            _error(errors, path + "/storage")
    if type(value["nullable"]) is not bool and value["nullable"] != "unknown":
        _error(errors, path + "/nullable")
    _domain(value["domain"], path + "/domain", errors)
    return len(errors) == count


def _logical_evidence(field, types):
    """Read retained resolution; reuse the existing Decimal rule at preparation only."""
    definition = field.evidence.field_def
    if definition is None or types is None:
        return None, None, None
    expression = definition.type_expr
    resolution = None
    seen = set()
    while expression is not None:
        if id(expression) in seen:
            return resolution, None, None
        seen.add(id(expression))
        matches = tuple(
            r
            for env in types.environments
            for r in env.find_type_expr(expression)
            if r.reference.type_expr is expression
        )
        if len(matches) != 1:
            return resolution, None, None
        current = matches[0]
        if resolution is None:
            resolution = current
        if current.direct_kind is ProjectResolvedTypeKind.BUILTIN:
            if current.canonical_name != "Decimal":
                return resolution, None, None
            fact, diagnostic = _decimal_precision_scale_fact(expression)
            return resolution, expression, fact if diagnostic is None else None
        if (
            current.direct_symbol is None
            or type(current.direct_symbol.target_occurrence.definition) is not TypeDef
        ):
            return resolution, None, None
        expression = current.direct_symbol.target_occurrence.definition.base
    return resolution, None, None


LOCAL_KEYS = {
    "row_domain_matches",
    "read_only_object",
    "value_domain",
    "encoding",
    "collation",
    "padding",
    "comparison_prefix_bytes",
}
STATEMENT_KEYS = {
    "session_sql_mode",
    "session_time_zone",
    "client_encoding",
    "identifier_case",
    "parameter_protocol",
    "operator_environment",
    "resource_limits",
}
RESOURCE_KEYS = {"sql_bytes", "artifact_bytes", "nodes", "parameters", "columns"}


def validate_resolved_premise(key, scope_kind, value, path, errors):
    if type(key) is not str or key not in LOCAL_KEYS | STATEMENT_KEYS:
        _error(errors, path + "/key")
    elif (key in STATEMENT_KEYS) != (scope_kind == "statement") or (
        key in {"row_domain_matches", "read_only_object"} and scope_kind == "expression"
    ):
        _error(errors, path + "/scope")
    elif key in {"row_domain_matches", "read_only_object"}:
        if type(value) is not bool:
            _error(errors, path + "/value")
    elif key == "value_domain":
        _domain(value, path + "/value", errors)
    elif key == "comparison_prefix_bytes":
        if not _integer(value, 1):
            _error(errors, path + "/value")
    elif key == "resource_limits":
        if (
            type(value) is not dict
            or not value
            or set(value) - RESOURCE_KEYS
            or any(not _integer(v) for v in value.values())
        ):
            _error(errors, path + "/value")
    elif not _text(value):
        _error(errors, path + "/value")


def _structure_limit_blocker(plan, premises, family):
    """PIE-B1007 for a plan whose stages carry more columns than realizing it
    may generate: each stage column is at least two generated nodes, so
    realization would refuse it (`emission_blockers`). The plan is refused
    before it is assessed and realized, which `let:` chains make quadratic,
    so that cost stays bounded."""

    from pietto._project.project_sql_emission_ast import (
        admitted_row_shape,
        projection_chain_shape,
    )
    from pietto._project.project_sql_emission_joins import admitted_join_shape
    from pietto._project.project_sql_plan_expressions import ProjectSQLStagePortKind

    limit = MAX_NODES
    for premise in premises:
        if premise.scope == "statement" and premise.key == "resource_limits":
            limit = min(limit, json.loads(premise.value).get("nodes", limit))
    columns = sum(
        port.kind is ProjectSQLStagePortKind.EXPORT for port in plan.stage_ports
    )
    if (
        2 * columns <= limit
        or projection_chain_shape(plan)
        or not (admitted_row_shape(plan) or admitted_join_shape(plan, family))
    ):
        return None
    return Blocker("PIE-B1007", "generated_structure_limit", plan.scope)


def prepare_project_sql_emission(
    verification,
    data,
    *,
    target_request=None,
    scalar_meaning=None,
    read_sources_only=False,
):
    """`read_sources_only` (compile_query): once the whole contract is valid
    and its premises agree, prepare instead its canonical bytes that keep, in
    contract order, only the sources the plan reads and, wherever declared,
    the premises scoped to them, their expressions or the statement."""
    errors: list[InputError] = []
    if type(verification) is not ProjectSQLPlanVerification:
        return PreparationFailure(
            errors=(InputError("emission_selector", "Invalid current planning roots."),)
        )
    diagnostics = getattr(getattr(verification, "completed", None), "diagnostics", ())
    unavailable = None
    view = None
    try:
        require_trusted_sources(
            verification.completed.semantic_result.trusted_source_snapshots
        )
        plans._require_roots(
            verification.completed,
            verification.analysis_bundle,
            verification.selected_owner,
        )
        if type(verification.plan) is plans.ProjectSQLPlanUnavailable:
            unavailable = verification.plan
            unavailable.__post_init__()
            if (
                unavailable.completed is not verification.completed
                or unavailable.analysis_bundle is not verification.analysis_bundle
                or unavailable.selected_owner is not verification.selected_owner
            ):
                raise ValueError("foreign unavailable root")
        else:
            view = inspect_project_sql_plan(verification)
    except (AttributeError, TypeError, ValueError):
        return PreparationFailure(
            errors=(
                InputError("emission_selector", "Invalid current planning roots."),
            ),
            diagnostics=diagnostics,
        )
    if scalar_meaning is None:
        if view is not None:
            from pietto._project.project_scalar_meaning import intrinsic_scalar_meaning

            scalar_meaning = intrinsic_scalar_meaning(verification)
    else:
        from pietto._project.project_scalar_meaning import (
            verify_scalar_meaning,
            ScalarMeaningError,
        )

        try:
            verify_scalar_meaning(scalar_meaning, verification)
        except (ScalarMeaningError, AttributeError, TypeError, ValueError) as exc:
            return PreparationFailure(
                errors=(
                    InputError(
                        "emission_selector",
                        "Invalid upstream scalar meaning: " + str(exc),
                    ),
                ),
                diagnostics=diagnostics,
            )
    if type(data) is not bytes or len(data) > MAX_INPUT_BYTES:
        return PreparationFailure(
            errors=(
                InputError(
                    "emission_contract_schema",
                    "Emission input byte limit or type is invalid.",
                ),
            ),
            diagnostics=diagnostics,
        )

    def rejected(message):
        return PreparationFailure(
            errors=(InputError("emission_contract_schema", message),),
            diagnostics=diagnostics,
        )

    if data.startswith(b"\xef\xbb\xbf"):
        return rejected(
            "Emission contract starts with a UTF-8 byte-order mark; save it as"
            " UTF-8 without BOM."
        )
    try:
        text = data.decode("utf-8")
        # The bound, not json's interpreter-dependent recursion limit, refuses
        # deeper bytes, so the same bytes get the same reason on every Python.
        if not nests_within(data, MAX_DEPTH):
            raise ValueError("nesting limit")
        document = json.loads(
            text,
            object_pairs_hook=unique_pairs,
            parse_float=_finite,
            parse_constant=_nonfinite,
        )
        pending = [(document, 1)]
        while pending:
            value, depth = pending.pop()
            if depth > MAX_DEPTH:
                raise ValueError("nesting limit")
            if type(value) is dict:
                pending.extend((v, depth + 1) for v in value.values())
            elif type(value) is list:
                pending.extend((v, depth + 1) for v in value)
        normalized = canonical(document)
    except UnicodeDecodeError:
        return rejected("Emission contract must be valid UTF-8.")
    except UnicodeEncodeError:
        # canonical()'s: valid UTF-8 JSON with an unpaired `\uD800` escape.
        return rejected(
            "Emission contract strings must not hold a lone surrogate escape"
            " (\\uD800-\\uDFFF)."
        )
    except json.JSONDecodeError as error:
        return rejected(
            f"Invalid JSON emission input: {error.msg} (line {error.lineno},"
            f" column {error.colno})."
        )
    except RecursionError:
        return rejected(f"Emission contract nests deeper than {MAX_DEPTH} levels.")
    except ValueError as error:
        # Any other refusal is int()'s, of an integer longer than
        # sys.get_int_max_str_digits() digits, whose advice to call a Python
        # function is cut.
        return rejected(
            {
                "duplicate key": "Emission contract repeats a key in one object.",
                "nonfinite": "Emission contract numbers must be finite.",
                "nesting limit": f"Emission contract nests deeper than {MAX_DEPTH}"
                " levels.",
            }.get(
                str(error),
                f"Invalid JSON emission input: {str(error).partition(';')[0]}.",
            )
        )
    if (
        _object(document, ("format", "target", "sources", "environment"), None, errors)
        is None
    ):
        return PreparationFailure(errors=tuple(errors), diagnostics=diagnostics)
    if document["format"] != "pietto.emission-contract.v1":
        _error(errors, "format")
    target = _object(document["target"], ("family", "release"), "target", errors)
    if target is not None and (
        target["family"] not in RELEASES if type(target["family"]) is str else True
    ):
        _error(errors, "target/family")
    if target is not None and (
        not _text(target["release"]) or target["release"].strip() != target["release"]
    ):
        _error(errors, "target/release")
    raw_sources = document["sources"]
    environment = document["environment"]
    if type(raw_sources) is not list or len(raw_sources) > MAX_SOURCES:
        _error(errors, "sources")
        raw_sources = []
    if type(environment) is not list:
        _error(errors, "environment")
        environment = []
    owners: dict[tuple[str, str], list[Any]] = {}
    semantic = verification.completed.semantic_result
    for owner in verification.analysis_bundle.root.owners:
        if type(owner.definition) is SourceDef:
            owners.setdefault(
                (semantic.modules[owner.module_position].path, owner.definition.name),
                [],
            ).append(owner)
    sources = []
    premise_inputs = [
        (p, "environment/" + str(i), None) for i, p in enumerate(environment)
    ]
    seen_sources = set()
    field_total = 0
    for position, raw in enumerate(raw_sources):
        path = f"sources/{position}"
        raw = _object(
            raw, ("selector", "relation", "scan", "fields", "premises"), path, errors
        )
        if raw is None:
            continue
        owner = _selector(raw["selector"], path + "/selector", errors, owners)
        if owner is not None:
            if id(owner) in seen_sources:
                _error(
                    errors,
                    path + "/selector",
                    "Duplicate source description.",
                    selector=True,
                )
            seen_sources.add(id(owner))
        relation = _object(
            raw["relation"], ("namespace", "name"), path + "/relation", errors
        )
        if relation is not None and not all(_text(relation[k]) for k in relation):
            _error(errors, path + "/relation")
        if raw["scan"] != "relation_rows":
            _error(errors, path + "/scan")
        if type(raw["fields"]) is not list:
            _error(errors, path + "/fields")
            continue
        field_total += len(raw["fields"])
        entries = (
            () if owner is None else verification.analysis_bundle.root.find_owner(owner)
        )
        original: tuple[Any, ...] = (
            entries[0].active_properties.relational.fields
            if len(entries) == 1 and type(entries[0]) is ProjectIRReusedEffectiveOutput
            else ()
        )
        bound_fields, ordinals, columns = [], set(), set()
        for j, raw_field in enumerate(raw["fields"]):
            fp = path + f"/fields/{j}"
            raw_field = _object(
                raw_field, ("ordinal", "name", "column", "representation"), fp, errors
            )
            if raw_field is None:
                continue
            start = len(errors)
            ordinal = raw_field["ordinal"]
            if (
                not _integer(ordinal)
                or ordinal in ordinals
                or (owner is not None and ordinal >= len(original))
            ):
                _error(
                    errors,
                    fp + "/ordinal",
                    "Field ordinal must be a unique integer"
                    + (
                        f" from 0 to {len(original) - 1}."
                        if owner is not None and original
                        else " of at least 0."
                    ),
                    selector=True,
                )
            else:
                ordinals.add(ordinal)
                if (
                    owner is not None
                    and raw_field["name"] != original[ordinal].evidence.name
                ):
                    _error(
                        errors,
                        fp + "/name",
                        f"Field ordinal {ordinal} must be named"
                        f" {original[ordinal].evidence.name}.",
                        selector=True,
                    )
            if not _text(raw_field["name"]):
                _error(errors, fp + "/name")
            column = raw_field["column"]
            if not _text(column) or column in columns:
                _error(errors, fp + "/column")
            elif type(column) is str:
                columns.add(column)
            _representation(raw_field["representation"], fp + "/representation", errors)
            if len(errors) == start and owner is not None:
                field = original[ordinal]
                resolution, expression, decimal = _logical_evidence(
                    field, semantic.module_type_source_resolutions
                )
                bound_fields.append(
                    BoundField(
                        ordinal,
                        raw_field["name"],
                        column,
                        canonical(raw_field["representation"]),
                        field,
                        resolution,
                        expression,
                        decimal,
                        scalar_meaning,
                    )
                )
        if type(raw["premises"]) is not list:
            _error(errors, path + "/premises")
        else:
            premise_inputs.extend(
                (p, path + f"/premises/{i}", owner)
                for i, p in enumerate(raw["premises"])
            )
        if owner is not None and relation is not None:
            sources.append(
                BoundSource(
                    owner,
                    canonical(raw["selector"]),
                    relation["namespace"],
                    relation["name"],
                    tuple(bound_fields),
                    position,
                )
            )
    if field_total > MAX_FIELDS:
        _error(errors, "sources", "Emission field mapping limit exceeded.")
    site_sources: dict[int, list[object]] = {}
    if view is not None:
        source_owners = {s.ref: s.source.owner for s in view.plan.sources}
        for expression, source_port in reference_source_ports(view.plan).values():
            site_sources.setdefault(id(expression.site), []).append(
                source_owners[source_port.owner]
            )
    premises = []
    for raw, path, enclosing in premise_inputs:
        raw = _object(raw, ("key", "scope", "value"), path, errors)
        if raw is None:
            continue
        start = len(errors)
        key, scope, value = raw["key"], raw["scope"], raw["value"]
        unbound_enclosing = (
            scope == "source" and enclosing is None and path.startswith("sources/")
        )
        bound_scope: object = None
        if scope == "statement":
            bound_scope = "statement"
        elif scope == "source" and enclosing is not None:
            bound_scope = enclosing
        elif type(scope) is dict and scope.get("kind") == "source":
            if (
                _object(scope, ("kind", "selector"), path + "/scope", errors)
                is not None
            ):
                bound_scope = _selector(
                    scope["selector"], path + "/scope/selector", errors, owners
                )
        elif type(scope) is dict and scope.get("kind") == "expression":
            if (
                _object(
                    scope,
                    ("kind", "source", "site", "context"),
                    path + "/scope",
                    errors,
                )
                is not None
            ):
                source_owner = _selector(
                    scope["source"], path + "/scope/source", errors, owners
                )
                refs = []
                for key_ref in ("site", "context"):
                    ref = _object(
                        scope[key_ref],
                        ("kind", "position"),
                        path + "/scope/" + key_ref,
                        errors,
                    )
                    refs.append(ref)
                    if ref is not None and (
                        not _text(ref["kind"]) or not _integer(ref["position"])
                    ):
                        _error(errors, path + "/scope/" + key_ref, selector=True)
                if len(errors) == start:
                    matches = tuple(
                        site
                        for site in (() if view is None else view.plan.expression_sites)
                        if site.ref.kind.value == refs[0]["kind"]
                        and site.ref.position == refs[0]["position"]
                        and site.block.kind.value == refs[1]["kind"]
                        and site.block.position == refs[1]["position"]
                    )
                    if len(matches) == 1 and any(
                        owner is source_owner
                        for owner in site_sources.get(id(matches[0]), ())
                    ):
                        bound_scope = (source_owner, matches[0])
        if bound_scope is None and len(errors) == start and not unbound_enclosing:
            _error(errors, path + "/scope", selector=True)
        validate_resolved_premise(
            key,
            "statement"
            if bound_scope == "statement"
            else "expression"
            if type(bound_scope) is tuple
            else "source",
            value,
            path,
            errors,
        )
        if len(errors) == start and not unbound_enclosing:
            premises.append(Premise(len(premises), key, bound_scope, canonical(value)))
    if errors:
        return PreparationFailure(errors=tuple(errors), diagnostics=diagnostics)
    assert target is not None
    family, release = target["family"], target["release"]
    conflicts = []
    prior: dict[tuple[object, str], list[Premise]] = {}
    for premise in premises:
        scope_key = (
            ("statement",)
            if premise.scope == "statement"
            else tuple(id(v) for v in premise.scope)
            if type(premise.scope) is tuple
            else (id(premise.scope),)
        )
        bucket = prior.setdefault((scope_key, premise.key), [])
        if any(p.value != premise.value for p in bucket):
            conflicts.append(
                Blocker("PIE-B1005", "inconsistent_declared_scope", premise)
            )
        bucket.append(premise)
    if unavailable is not None:
        return PreparationFailure(
            blockers=tuple(conflicts)
            + tuple(
                Blocker(
                    "PIE-B1003",
                    b.kind.value,
                    b.owner,
                    # The refused clause or item where there is one.
                    getattr(b.site, "span", None) or b.owner.definition.span,
                )
                for b in unavailable.blockers
            ),
            diagnostics=diagnostics,
            family=family,
        )
    assert view is not None
    assert target is not None
    if read_sources_only and not conflicts:
        read = {id(binding.source.owner) for binding in view.plan.sources}
        bound = iter(premises)  # one per raw premise, in input order

        def kept(raws):
            return [
                raw
                for raw in raws
                if (scope := next(bound).scope) == "statement"
                or id(scope[0] if type(scope) is tuple else scope) in read
            ]

        # A kept premise declared in an unread entry is statement or
        # dict-scoped, so it moves to `environment` unchanged.
        trimmed = document | {"sources": [], "environment": kept(environment)}
        for raw, source in zip(raw_sources, sources, strict=True):
            premises_kept = kept(raw["premises"])
            if id(source.owner) in read:
                trimmed["sources"].append(raw | {"premises": premises_kept})
            else:
                trimmed["environment"] += premises_kept
        assert next(bound, None) is None
        return prepare_project_sql_emission(
            verification,
            canonical(trimmed),
            target_request=target_request,
            scalar_meaning=scalar_meaning,
        )
    structure = _structure_limit_blocker(verification.plan, premises, family)
    if structure is not None:
        return PreparationFailure(
            blockers=(*conflicts, structure), diagnostics=diagnostics, family=family
        )
    try:
        if target_request is None:
            target_request = targets.prepare_project_sql_target_request(
                CapabilityProfileTarget(
                    CapabilityProfileTargetKind.DATABASE,
                    "postgresql" if family == "postgres" else family,
                    release,
                )
            )
        t = target_request.target
        if t is None or (t.family, t.release) != (
            "postgresql" if family == "postgres" else family,
            release,
        ):
            raise ValueError("target mismatch")
        report = view.requirements().verification
        source_map = view.source_map().verification
        assessment = view.target_assessment(
            target_request, report_verification=report
        ).verification
        layout = build_emission_layout(verification)
    except (AttributeError, TypeError, ValueError):
        return PreparationFailure(
            errors=(
                InputError(
                    "emission_selector", "Target evidence is foreign or inconsistent."
                ),
            ),
            diagnostics=diagnostics,
        )
    result = object.__new__(PreparedEmission)
    values = (
        verification,
        data,
        normalized,
        family,
        release,
        tuple(sources),
        tuple(premises),
        target_request,
        report,
        source_map,
        assessment,
        layout,
        tuple(conflicts),
    )
    for name, value in zip(
        (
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
        ),
        values,
        strict=True,
    ):
        object.__setattr__(result, name, value)
    object.__setattr__(result, "_accepted", values)
    object.__setattr__(result, "scalar_meaning", scalar_meaning)
    return result


def source_family(source):
    callee = source.connector.callee
    if type(callee) is NameExpr:
        return {"postgres.table": "postgres", "mysql.table": "mysql"}.get(callee.name)
    if type(callee) is DottedNameExpr:
        families: dict[tuple[str, ...], str] = {
            ("postgres", "table"): "postgres",
            ("mysql", "table"): "mysql",
        }
        return families.get(callee.parts)
    return None


@dataclass(frozen=True, slots=True, eq=False)
class CompiledPreparedEmission:
    """Prepared resolved-input branch; it has no source-map or source authority."""

    verification: Any = field(repr=False)
    accepted_bytes: bytes = field(repr=False)
    normalized_bytes: bytes = field(repr=False)
    family: str
    release: str
    sources: tuple[BoundSource, ...] = field(repr=False)
    premises: tuple[Premise, ...] = field(repr=False)
    bindings: tuple = field(repr=False)
    origin_subjects: Any = field(repr=False)
    scalar_meaning: Any = field(default=None, repr=False)
    report: Any = field(default=None, repr=False)

    @property
    def plan(self):
        return self.verification.plan


def emission_origin_subjects(request):
    if type(request) is CompiledPreparedEmission:
        return request.origin_subjects
    if type(request) is not PreparedEmission:
        raise ValueError("unknown prepared emission owner")
    return request.source_map.source_map.indexes.subjects
