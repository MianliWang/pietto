"""Exact retained source ownership, original graph endpoints and query behavior."""

from dataclasses import replace, FrozenInstanceError
from types import MappingProxyType, SimpleNamespace
from typing import cast
from pathlib import Path
import sys
import traceback

import pytest

from pietto import ast_nodes as ast
from pietto.errors import SourceLocation
from pietto._project import project_sql_plan as sql
from pietto._project import project_sql_plan_literals as literals
from pietto._project import project_sql_plan_source_maps as maps
from pietto._project import project_sql_plan_requirements as requirements
from pietto._project.project_sql_plan_verification import (
    ProjectSQLPlanVerification,
    verify_project_sql_plan,
    verify_project_sql_bindings,
)
from _pietto_plan_reports import _cases
from _pietto_plan_joins import _roots

from _pietto_plan_named import _chain

from _pietto_plan_windows import _family_source
from _pietto_plan_row import _source as row_source

from _pietto_plan_selected import _graft

P = literals.ProjectSQLLiteralPolicy
K = maps.ProjectSQLSourceAssociationKind
R = sql.ProjectSQLOriginRole
V = sql.ProjectSQLOriginProvenance


def _mapped(roots, policy=P.BIND_SAFE_LITERALS):
    assert roots[0].ok, roots[0].diagnostics
    plan = sql.build_project_sql_plan(*roots, literal_policy=policy)
    assert isinstance(plan, sql.ProjectSQLPlan), getattr(plan, "blockers", ())
    source = verify_project_sql_plan(plan, *roots, literal_policy=policy)
    assert source.verified, source.issues
    product = maps.build_project_sql_source_map(source)
    checked = maps.verify_project_sql_source_map(product, source)
    assert checked.verified, checked.issues
    view = maps.inspect_project_sql_source_map(checked)
    return roots, plan, source, product, checked, view


def test_unknown_ast_node_source_membership_fails_closed():
    class UnknownNode(ast.Node):
        pass

    script = UnknownNode(
        span=ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    )
    with pytest.raises(ValueError, match="Unknown source AST node"):
        maps.membership(_source_map_membership_plan(script))


def _source_map_membership_plan(script):
    authority = SimpleNamespace(
        catalogs=SimpleNamespace(catalogs=()),
        modules=(
            SimpleNamespace(
                parsed_input=SimpleNamespace(
                    script=script,
                    scalar_callables=(),
                    existence_generators=(),
                    existence_values=(),
                )
            ),
        ),
    )
    return SimpleNamespace(
        scope=SimpleNamespace(
            analysis_bundle=SimpleNamespace(
                root=SimpleNamespace(
                    base_plan=SimpleNamespace(
                        attribution=SimpleNamespace(_authority=authority)
                    )
                )
            )
        )
    )


# Two existence reads: a let and a module query, each an expression block use.
EXISTS = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
source tags: Row = postgres.table("tags")
query flagged:
    from tags
    select:
        id
query result:
    let picked:
        from tags
        where id > 0
        select:
            id
    from rows
    where exists picked
    select:
        id
        f = not exists flagged
"""


# Phase70 S10: a correlated let read by EXISTS keeps its capture record.
CAPTURE = """shape Row:
    id: Int
    key: Int | None
source rows: Row = postgres.table("rows")
source tags: Row = postgres.table("tags")
query result:
    let matched:
        capture rows
        from tags
        where tags.key == rows.key
        select:
            id
    from rows
    where exists matched
    select:
        id
"""


@pytest.fixture(scope="module")
def corpus(tmp_path_factory):
    cases = {
        name: value
        for name, value in _cases().items()
        if name
        in (
            "minimal",
            "literal_tags",
            "hidden_order",
            "set_membership",
            "path",
            "aggregate",
            "hidden_group",
            "hidden_window",
            "values",
            "collect",
            "unnest",
        )
    }
    cases["renamed"] = (_chain(), None)
    shared = _family_source(
        "first_value(value)",
        "rows between 2 preceding and current row",
        True,
        "query",
        "postgres",
    )
    shared = shared.replace(
        "        w = first_value(value) window composed\n",
        "        w = first_value(value) window composed\n        again = last_value(value) window composed\n",
    )
    cases["shared_window"] = (shared, None)
    cases["exists"] = (EXISTS, None)
    cases["capture"] = (CAPTURE, None)
    result = {}
    for name, (source, requests) in cases.items():
        roots = _roots(tmp_path_factory.mktemp("source-maps"), source, requests)
        for policy in P:
            result[name, policy] = _mapped(roots, policy)
    return result


def _imported(tmp_path: Path):
    (tmp_path / "a.pietto").write_text(
        'type Money = Decimal(12, 2)\nshape Row:\n    amount: Money | None\nsource rows: Row = mysql.table("rows")\ntable first:\n    from rows\n    select:\n        amount\nexport table first\n'
    )
    (tmp_path / "b.pietto").write_text(
        'from "a.pietto" import (table first as Public)\nexport table Public\n'
    )
    text = 'from "b.pietto" import (table Public as Alias)\nquery result:\n    from Alias\n    select:\n        renamed = amount\n'
    return _mapped(_roots(tmp_path, text))


@pytest.mark.parametrize("change", ("missing", "hop", "path_order", "foreign_ast"))
def test_import_hops_are_exact_ordered_source_correspondences(tmp_path, change):
    product = _imported(tmp_path)
    value = product[3]
    original = next(
        a
        for a in value.associations
        if a.kind is K.IMPORT and a.path is not None and len(a.path.hops) == 2
    )
    if change == "missing":
        associations = tuple(a for a in value.associations if a is not original)
    else:
        assert original.path is not None
        changes = {
            "hop": {"hop": original.path.hops[1]},
            "path_order": {
                "path": _graft(original.path, hops=tuple(reversed(original.path.hops)))
            },
            "foreign_ast": {
                "site": _graft(
                    original.site, occurrence=replace(original.site.occurrence)
                )
            },
        }
        bad = _graft(original, **changes[change])
        associations = _changed(value.associations, original, bad)
    _reject(product, _graft(value, associations=associations))


def test_real_legacy_absence_is_distinct_from_malformed_or_missing_authored_sites(
    corpus,
):
    _, _, _, product, _, _ = corpus["renamed", P.PRESERVE_LITERALS]
    missing = [
        record
        for record in product.legacy_positions
        if record.location.availability
        is maps.ProjectSQLPositionAvailability.UNAVAILABLE
    ]
    assert missing and all(
        record.location.original is None and record.location.line is None
        for record in missing
    )
    assert all(
        any(a.entry is record.entry and a.kind is K.CAUSE for a in product.associations)
        for record in missing
    )
    partial = SourceLocation(path=None, line=2, column=3, end_line=4)
    observed = maps.allocate_position(partial)
    assert observed.original is partial and observed.end_column is None
    assert observed.availability is maps.ProjectSQLPositionAvailability.PARTIAL
    # The compatibility utility does not certify an authored site or AST membership.
    with pytest.raises(ValueError):
        maps.allocate_position(
            _graft(
                ast.Span(path=None, line=2, column=3, end_line=2, end_column=4),
                end_line=None,
                end_column=None,
            )
        )


def test_partial_legacy_position_cannot_reverse_a_known_end_line():
    with pytest.raises(ValueError):
        maps.allocate_position(SourceLocation(path=None, line=4, column=2, end_line=3))


def _changed(values, original, replacement):
    return tuple(replacement if value is original else value for value in values)


def _reject(product, candidate):
    _, _, source, _, checked, _ = product
    assert not maps.verify_project_sql_source_map(candidate, source).verified
    with pytest.raises(ValueError, match="VERIFIED"):
        maps.inspect_project_sql_source_map(_graft(checked, source_map=candidate))


@pytest.mark.parametrize(
    "section",
    ("entries", "sites", "subjects", "associations", "links", "legacy_positions"),
)
@pytest.mark.parametrize("change", ("empty", "missing", "extra", "reorder", "mutable"))
def test_every_original_mapping_inventory_is_complete(corpus, section, change):
    product = corpus["literal_tags", P.BIND_SAFE_LITERALS]
    value = product[3]
    original = getattr(value, section)
    assert len(original) > 1
    mutated = {
        "empty": (),
        "missing": original[:-1],
        "extra": (*original, original[0]),
        "reorder": tuple(reversed(original)),
        "mutable": list(original),
    }[change]
    _reject(product, _graft(value, **{section: mutated}))


@pytest.mark.parametrize(
    "change", ("ordinal", "role", "provenance", "cause", "nature", "reason", "consumer")
)
def test_origin_identity_and_generated_authored_distinction(corpus, change):
    product = corpus["minimal", P.PRESERVE_LITERALS]
    value = product[3]
    original = next(e for e in value.entries if e.original.role is R.SYMBOL)
    changes = {
        "ordinal": {"position": True},
        "role": {"original": _graft(original.original, role=R.EXPRESSION)},
        "provenance": {"original": _graft(original.original, provenance=V.VALUE)},
        "cause": {
            "original": _graft(
                original.original, cause=replace(original.original.cause)
            )
        },
        "nature": {"nature": maps.ProjectSQLSourceNature.SYNTAX_CORRESPONDENCE},
        "reason": {"generated_reason": None},
        "consumer": {"consuming_definition": value.plan.exports[0].ref},
    }
    bad = _graft(original, **changes[change])
    _reject(product, _graft(value, entries=_changed(value.entries, original, bad)))


@pytest.mark.parametrize(
    "change",
    (
        "source",
        "ast",
        "container",
        "owner",
        "span",
        "coordinate",
        "bool_coordinate",
        "path",
    ),
)
def test_source_site_membership_and_position_snapshots_are_exact(corpus, change):
    product = corpus["literal_tags", P.BIND_SAFE_LITERALS]
    value = product[3]
    site = value.sites[0]
    foreign = corpus["minimal", P.PRESERVE_LITERALS][3]
    changes = {
        "source": {"source": foreign.sources[0]},
        "ast": {"occurrence": replace(site.occurrence)},
        "container": {"container": replace(site.container)},
        "owner": {"declaration": None},
        "span": {
            "location": _graft(site.location, original=replace(site.occurrence.span))
        },
        "coordinate": {"location": _graft(site.location, line=999)},
        "bool_coordinate": {"location": _graft(site.location, line=True)},
        "path": {"location": _graft(site.location, path="elsewhere.pietto")},
    }
    bad = _graft(site, **changes[change])
    _reject(product, _graft(value, sites=_changed(value.sites, site, bad)))


@pytest.mark.parametrize(
    "change",
    ("kind", "observed", "effective_as_authored", "evidence", "entry", "ordinal"),
)
def test_effective_window_correspondence_cannot_use_copied_spans(corpus, change):
    product = corpus["shared_window", P.BIND_SAFE_LITERALS]
    value = product[3]
    original = next(a for a in value.associations if a.kind is K.EFFECTIVE_WINDOW)
    changes = {
        "kind": {"kind": K.CAUSE},
        "observed": {"observed": replace(original.observed)},
        "effective_as_authored": {
            "site": _graft(original.site, occurrence=original.observed)
        },
        "evidence": {"evidence": None},
        "entry": {"entry": value.entries[0]},
        "ordinal": {"position": False},
    }
    bad = _graft(original, **changes[change])
    _reject(
        product, _graft(value, associations=_changed(value.associations, original, bad))
    )


@pytest.mark.parametrize("change", ("kind", "target", "ordinal", "position", "source"))
def test_origin_and_subject_endpoint_roles_cannot_be_interchanged(corpus, change):
    product = corpus["hidden_order", P.PRESERVE_LITERALS]
    value = product[3]
    origin = next(
        link
        for link in value.links
        if link.kind is maps.ProjectSQLSourceEndpointKind.ORIGIN
    )
    subject = next(
        link
        for link in value.links
        if link.kind is maps.ProjectSQLSourceEndpointKind.SUBJECT
    )
    changes = {
        "kind": {"kind": maps.ProjectSQLSourceEndpointKind.SUBJECT},
        "target": {"target": subject.target},
        "ordinal": {"ordinal": True},
        "position": {"position": False},
        "source": {"origin": origin.target},
    }
    bad = _graft(origin, **changes[change])
    _reject(product, _graft(value, links=_changed(value.links, origin, bad)))


@pytest.mark.parametrize(
    "name", tuple(maps.ProjectSQLSourceMapIndexes.__dataclass_fields__)
)
@pytest.mark.parametrize("change", ("empty", "mutable", "wrong_member"))
def test_forward_reverse_indexes_are_exact_immutable_relations(corpus, name, change):
    product = corpus["renamed", P.PRESERVE_LITERALS]
    value = product[3]
    original = getattr(value.indexes, name)
    mutated = {} if change == "empty" else dict(original)
    if change == "wrong_member":
        key = next(key for key, members in mutated.items() if members)
        mutated[key] = None if name in ("origins", "subjects") else ()
    replacement = mutated if change == "mutable" else MappingProxyType(mutated)
    _reject(
        product, _graft(value, indexes=_graft(value.indexes, **{name: replacement}))
    )


def test_missing_all_origins_fails_layer1_and_empty_map_fails_layer2(corpus):
    product = corpus["minimal", P.PRESERVE_LITERALS]
    _, plan, source, value, _, _ = product
    with pytest.raises(ValueError):
        maps.build_project_sql_source_map(_graft(source, plan=_graft(plan, origins=())))
    _reject(
        product,
        _graft(
            value,
            entries=(),
            associations=(),
            sites=(),
            subjects=(),
            links=(),
            legacy_positions=(),
        ),
    )


@pytest.mark.parametrize(
    "field",
    ("source_verification", "plan", "literal_policy", "envelope", "diagnostics"),
)
def test_exact_root_and_captured_request_invalidation(corpus, field):
    product = corpus["literal_tags", P.BIND_SAFE_LITERALS]
    value = product[3]
    foreign = corpus["set_membership", P.PRESERVE_LITERALS][3]
    replacement = getattr(foreign, field)
    assert replacement is not getattr(value, field)
    _reject(product, _graft(value, **{field: replacement}))


def test_same_content_envelope_wrapper_requires_fresh_map(corpus):
    roots, plan, source, value, checked, _ = corpus[
        "literal_tags", P.BIND_SAFE_LITERALS
    ]
    changed = _graft(plan, fixed_envelope=replace(plan.fixed_envelope))
    stale = _graft(source, plan=changed)
    with pytest.raises(ValueError):
        maps.build_project_sql_source_map(stale)
    fresh = verify_project_sql_plan(
        changed, *roots, literal_policy=P.BIND_SAFE_LITERALS
    )
    assert fresh.verified
    assert not maps.verify_project_sql_source_map(value, fresh).verified
    new = maps.build_project_sql_source_map(fresh)
    assert maps.verify_project_sql_source_map(new, fresh).verified
    with pytest.raises(ValueError):
        maps.inspect_project_sql_source_map(_graft(checked, source_verification=fresh))


def test_closed_query_domains_and_immutable_records(corpus):
    _, plan, _, value, _, view = corpus["literal_tags", P.BIND_SAFE_LITERALS]
    source = value.sources[0]
    foreign = corpus["minimal", P.PRESERVE_LITERALS][3]
    with pytest.raises(ValueError):
        view.at(foreign.sources[0], 1, 1)
    with pytest.raises(ValueError):
        view.reverse(source, replace(value.sites[0].occurrence))
    with pytest.raises(ValueError):
        view.origin(plan.exports[0].ref)
    for point in ((True, 1), (1, False), (0, 1), (-1, 2), (1, 1.5)):
        with pytest.raises(ValueError):
            view.at(source, *point)
    for start, end in (((2, 1), (1, 1)), ((True, 1), (2, 1)), ((1, 1), (2, False))):
        with pytest.raises(ValueError):
            view.overlapping(source, start, end)
    with pytest.raises(ValueError):
        view.explain(plan.scope, transitive=1)
    with pytest.raises(ValueError):
        view.explain(plan.scope, provenance="value")
    for name in maps.ProjectSQLSourceMapIndexes.__dataclass_fields__:
        with pytest.raises(TypeError):
            getattr(value.indexes, name)[None] = ()
    for item in (
        value,
        *value.entries,
        *value.sites,
        *value.associations,
        *value.links,
    ):
        with pytest.raises((FrozenInstanceError, AttributeError, TypeError)):
            setattr(item, "position", 0)


def test_no_reconstruction_source_reads_or_map_builders_in_independent_checks(
    corpus, monkeypatch
):
    products = [
        corpus[name, P.BIND_SAFE_LITERALS]
        for name in (
            "literal_tags",
            "shared_window",
            "path",
            "hidden_order",
            "set_membership",
        )
    ]

    def forbidden(*args, **kwargs):
        pytest.fail("Source-map consumer crossed a reconstruction or I/O boundary")

    names = (
        "infer_row_expression",
        "build_project_sql_target_assessment",
        "prepare_project_sql_target_request",
        "canonical_capability_provider_inputs",
        "resolve_named_window_namespace",
        "build_project_completed_semantic_result",
        "build_project_query_block_ir",
        "build_project_sql_plan",
        "build_project_sql_bindings",
        "lookup_capability",
        "parse_source",
        "resolve_project_joined_namespace_reference",
    )
    for name, module in tuple(sys.modules.items()):
        if name.startswith("pietto.") and module is not None:
            for member in names:
                if hasattr(module, member):
                    monkeypatch.setattr(module, member, forbidden)
    monkeypatch.setattr(Path, "read_text", forbidden)
    monkeypatch.setattr(Path, "read_bytes", forbidden)
    for _, _, source, _, _, _ in products:
        current = maps.build_project_sql_source_map(source)
        assert maps.verify_project_sql_source_map(current, source).verified
    for member in (
        "build_project_sql_source_map",
        "_build_map",
        "classify_origin",
        "allocate_position",
    ):
        monkeypatch.setattr(maps, member, forbidden)
    for _, plan, source, value, checked, _ in products:
        assert maps.verify_project_sql_source_map(value, source).verified
        assert (
            maps.inspect_project_sql_source_map(checked)
            .explain(plan.exports[0].ref, transitive=True)
            .origins
        )


def test_plan_and_report_remain_independent_optional_consumers(corpus, monkeypatch):
    roots, plan, source, _, _, _ = corpus["literal_tags", P.BIND_SAFE_LITERALS]

    def forbidden(*args, **kwargs):
        pytest.fail("Optional products became recursive prerequisites")

    for name in (
        "build_project_sql_source_map",
        "verify_project_sql_source_map",
        "membership",
        "classify_origin",
    ):
        monkeypatch.setattr(maps, name, forbidden)
    assert verify_project_sql_plan(
        plan, *roots, literal_policy=P.BIND_SAFE_LITERALS
    ).verified
    value = requirements.build_project_sql_requirement_report(source)
    assert requirements.verify_project_sql_requirement_report(value, source).verified


def test_unavailable_bindings_only_and_uninitialized_inputs_are_controlled(
    corpus, tmp_path
):
    roots = corpus["minimal", P.PRESERVE_LITERALS][0]
    bindings = sql.build_project_sql_bindings(*roots)
    assert isinstance(bindings, sql.ProjectSQLBindings)
    binding_verification = verify_project_sql_bindings(bindings, *roots)
    with pytest.raises(ValueError):
        maps.build_project_sql_source_map(
            cast(ProjectSQLPlanVerification, binding_verification)
        )
    invalid = _roots(tmp_path, row_source("    select:\n        value = None\n"))
    failed = verify_project_sql_plan(sql.build_project_sql_plan(*invalid), *invalid)
    with pytest.raises(ValueError):
        maps.build_project_sql_source_map(failed)
    with pytest.raises(ValueError):
        maps.inspect_project_sql_source_map(
            object.__new__(maps.ProjectSQLSourceMapVerification)
        )


@pytest.mark.parametrize("failure", (ValueError, KeyError))
def test_rejections_do_not_dump_payload_or_chained_exception_repr(
    corpus, monkeypatch, failure
):
    source = corpus["minimal", P.PRESERVE_LITERALS][2]
    marker = "private-source-map-payload"

    def fail(*args, **kwargs):
        raise failure(marker)

    monkeypatch.setattr(maps, "_build_map", fail)
    with pytest.raises(ValueError) as raised:
        maps.build_project_sql_source_map(source)
    assert marker not in "".join(traceback.format_exception(raised.value))


class _Exploding:
    def __repr__(self):
        raise AssertionError("A debug repr formatted a shared plan-graph child.")


def test_plan_and_source_map_debug_reprs_never_format_the_shared_graph(tmp_path):
    # No graph-holding fixture: pytest reports a failing test's arguments too.
    text = row_source("    select:\n        value = id + 1\n")
    _, plan, source, product, checked, view = _mapped(_roots(tmp_path, text))
    for value, first in (
        (plan, "literal_policy"),
        (source, "plan"),
        (product, "source_verification"),
    ):
        repr(_graft(value, **{first: _Exploding()}))
    for value in (plan, source, product, checked, view):
        shown = repr(value)
        assert len(shown) < 1024 and shown == repr(value)


def test_predicate_expansions_map_to_exact_calls_bodies_and_arguments(tmp_path: Path):
    source = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
relationship FloatSame(a: Row, b: Row):
    Float(a.id) == Float(b.id)
query result:
    from rows
    where FloatSame(rows, rows) or not FloatSame(rows, rows)
    select:
        accepted = FloatSame(rows, rows)
        id
"""
    roots, plan, checked, product, verified, _ = _mapped(_roots(tmp_path, source))
    assert verified.verified
    records = tuple(
        record
        for site in plan.expression_sites
        if (record := sql.predicate_expression(site)) is not None
    )
    calls = tuple(call for record in records for call in record.calls)
    assert len(calls) == 3
    call_associations = tuple(
        item for item in product.associations if item.kind is K.PREDICATE_CALL
    )
    assert {id(item.evidence) for item in call_associations} == {
        id(call) for call in calls
    }
    for call in calls:
        root_associations = tuple(
            item for item in call_associations if item.observed is call.expanded
        )
        assert root_associations
        assert all(
            item.site.occurrence is call.call and item.evidence is call
            for item in root_associations
        )
        assert not any(site.occurrence is call.expanded for site in product.sites)
    bodies = tuple(
        item for item in product.associations if item.kind is K.PREDICATE_BODY
    )
    assert bodies and all(
        isinstance(item.site.container, ast.RelationshipTemplate) for item in bodies
    )
    arguments = tuple(
        item for item in product.associations if item.kind is K.PREDICATE_ARGUMENT
    )
    assert arguments
    assert all(
        any(
            item.site.occurrence is argument.argument
            for call in calls
            for argument in call.arguments
        )
        for item in arguments
    )
    damaged = _graft(
        product,
        associations=tuple(
            item for item in product.associations if item is not arguments[0]
        ),
    )
    assert not maps.verify_project_sql_source_map(damaged, checked).verified


def test_duplicated_scalar_any_sources_keep_value_roles_through_predicate_expansion(
    tmp_path: Path,
) -> None:
    from pietto._project import project_sql_plan_portable as portable
    from pietto._project import project_sql_plan_portable_schema as schema
    from pietto._project import project_sql_plan_pure_boundary as pure

    mapped = _mapped(
        _roots(
            tmp_path,
            """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
source others: Row = postgres.table("others")
relationship Same(a: Row, b: Row):
    a.id == b.id
def Twice(value: Bool) -> Bool | None:
    return value and value
query result:
    from rows
    select:
        accepted = Twice(any(Same(rows, item) for item in others))
""",
        )
    )
    _, plan, checked, product, verified, _ = mapped
    origins = plan.scalar_existence_generators
    assert len(origins) == 2
    assert origins[0].expression is not origins[1].expression
    authored = origins[0].authored_expression
    assert origins[1].authored_expression is authored
    assert all(origin.expression is not authored for origin in origins)
    operations = tuple(
        value for value in plan.expressions if isinstance(value, sql.row.ProjectSQLAny)
    )
    assert len(operations) == 2
    assert operations[0].expression is not operations[1].expression
    assert all(
        operation.evidence.input.binding.origin is origin
        for operation, origin in zip(operations, origins, strict=True)
    )
    observation = portable.build_project_sql_plan_portable(checked, source_map=verified)
    assert portable.verify_project_sql_plan_portable(observation, checked).verified
    document = observation.document
    assert pure.evaluate_project_sql_plan_document(document).status is pure.Status.OK
    assert any(site.occurrence is authored for site in product.sites)
    assert not any(item.kind is K.ANY_EXPANSION for item in product.associations)
    for operation, origin in zip(operations, origins, strict=True):
        associations = tuple(
            item
            for item in product.associations
            if item.observed is operation.expression
            and item.kind is K.ANY_VALUE_EXPANSION
        )
        assert associations
        assert all(
            item.site.occurrence is authored and item.evidence is origin
            for item in associations
        )
    original = next(
        item for item in product.associations if item.kind is K.ANY_VALUE_EXPANSION
    )
    damaged = _graft(
        product,
        associations=_changed(
            product.associations, original, _graft(original, kind=K.ANY_EXPANSION)
        ),
    )
    _reject(mapped, damaged)
    record = next(
        record
        for record in document.records
        if record.kind == "project_sql_source_association"
        and any(
            field.name == "kind" and field.value.data == K.ANY_VALUE_EXPANSION.value
            for field in record.fields
        )
    )
    changed = replace(
        record,
        fields=tuple(
            replace(field, value=schema.Value(schema.Tag.ENUM, K.ANY_EXPANSION.value))
            if field.name == "kind"
            else field
            for field in record.fields
        ),
    )
    damaged_document = replace(
        document, records=_changed(document.records, record, changed)
    )
    assert (
        pure.evaluate_project_sql_plan_document(damaged_document).status
        is not pure.Status.OK
    )


@pytest.mark.parametrize("joined", (False, True))
@pytest.mark.parametrize("policy", tuple(P))
def test_having_composition_bridge_keeps_actual_alias_uses_and_scope(
    tmp_path, joined, policy
):
    from _pietto_plan_aggregate import _ordinary, _group_source
    from pietto._project import project_sql_plan_aggregation as aggregation
    from pietto._project import project_sql_plan_expressions as row
    from pietto._project import project_sql_plan_portable as portable
    from pietto._project import project_sql_plan_portable_schema as schema
    from pietto._project import project_sql_plan_pure_boundary as pure

    if joined:
        source = (
            _group_source(visible=(("total", "sum(r.key) + 1"),))
            .replace("        total = count()", "        n = count()")
            .replace(
                "    key: Int | None\n",
                "    key: Int | None\n    row_key = unique(id)\n",
            )
        )
    else:
        source = _ordinary(
            "    group by:\n        id\n    select:\n        total = sum(value) + 1\n        n = count()\n"
        )
    source += "    having total > 0 and total < 10\n    order by total\n"
    _, plan, checked, product, verified, _ = _mapped(_roots(tmp_path, source), policy)
    assert verified.verified
    having = next(
        site for site in plan.expression_sites if site.role.value == "satisfying"
    )
    assert isinstance(having, aggregation.ProjectSQLAggregateSite)
    assert len(having.references) == 2
    owner = having.owner.definition
    assert isinstance(owner, (ast.QueryDef, ast.TableDef))
    fact = aggregation.reference_composition(having.references[0])
    assert fact is not None
    expanded = next(
        value
        for value in plan.expressions
        if value.site is having and value.expression is fact.expression
    )
    entries = tuple(
        entry for entry in product.entries if entry.original.subject is expanded.ref
    )
    assert entries
    bridges = []
    for entry in entries:
        local = tuple(value for value in product.associations if value.entry is entry)
        assert any(
            value.kind is K.CAUSE and value.observed is expanded.expression
            for value in local
        )
        uses = tuple(value for value in local if value.kind is K.NORMALIZED_EXPRESSION)
        assert len(uses) == 2
        for association, reference in zip(uses, having.references, strict=True):
            assert association.observed is expanded.expression
            assert association.evidence is reference
            assert association.site.occurrence is row.reference_expression(reference)
            assert association.site.container is owner
            assert association.site.declaration is having.owner
            assert having.occurrence is owner.satisfying_clause
            assert any(
                node is association.site.occurrence
                for node in row.scalar_nodes(having.expression)
            )
        bridges.extend(uses)
    selected = {
        value.ref for value in plan.expressions if value.site.role.value == "select"
    }
    assert not any(
        value.kind is K.NORMALIZED_EXPRESSION
        and value.entry.original.subject in selected
        and any(value.evidence is reference for reference in having.references)
        for value in product.associations
    )
    original = bridges[0]
    damaged = _graft(
        product,
        associations=tuple(
            value for value in product.associations if value is not original
        ),
    )
    assert not maps.verify_project_sql_source_map(damaged, checked).verified
    damaged = _graft(
        product,
        associations=_changed(
            product.associations,
            original,
            _graft(original, evidence=having.references[1]),
        ),
    )
    assert not maps.verify_project_sql_source_map(damaged, checked).verified
    body_nodes = row.scalar_nodes(
        fact.expression, aggregation.composition_references(fact)
    )
    other_observed = next(
        node for node in body_nodes if node is not expanded.expression
    )
    damaged = _graft(
        product,
        associations=_changed(
            product.associations, original, _graft(original, observed=other_observed)
        ),
    )
    assert not maps.verify_project_sql_source_map(damaged, checked).verified
    encoded = portable.build_project_sql_plan_portable(checked, source_map=verified)
    assert (
        pure.parse_project_sql_plan_document(encoded.canonical_bytes).status
        is pure.Status.OK
    )
    identities = {id(value): ref for ref, value in encoded.bindings}
    target = identities[id(original)]
    other = identities[id(having.references[1])]
    forged = replace(
        encoded.document,
        records=tuple(
            replace(
                record,
                fields=tuple(
                    replace(field, value=schema.Value(schema.Tag.REF, other))
                    if field.name == "evidence"
                    else field
                    for field in record.fields
                ),
            )
            if record.ref == target
            else record
            for record in encoded.document.records
        ),
    )
    assert pure.evaluate_project_sql_plan_document(forged).status is not pure.Status.OK
    observed_ref = identities[id(other_observed)]
    forged_observed = replace(
        encoded.document,
        records=tuple(
            replace(
                record,
                fields=tuple(
                    replace(field, value=schema.Value(schema.Tag.REF, observed_ref))
                    if field.name == "observed"
                    else field
                    for field in record.fields
                ),
            )
            if record.ref == target
            else record
            for record in encoded.document.records
        ),
    )
    assert (
        pure.evaluate_project_sql_plan_document(forged_observed).status
        is not pure.Status.OK
    )
