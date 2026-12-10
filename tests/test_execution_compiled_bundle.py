"""Compiled data boundaries stay separate from source and live authority."""

import json
import re
from types import SimpleNamespace

import pytest

from pietto._project import project_compiled_schema as wire
from pietto._project.project_compiled_verification import verify_description
from pietto._project.project_compiled_build import _Export
from pietto.ast_nodes import (
    CastExpr,
    ConditionalExpr,
    LiteralExpr,
    MembershipExpr,
    Nullability,
    Span,
    TypeExpr,
)

from typing import Any
import _pietto_sql_emission
from _pietto_sql_query_parameters import (
    MYSQL_TYPED_OPEN,
    MYSQL_TYPED_REFUSED,
    typed_case,
)
from _pietto_sql_emission import LPAD_NOW_PAIRS, LPAD_NOW_REFUSALS, lpad_now_world
from pietto._project.project_sql_emission import serialize_project_sql_emission


def data_only():
    # A decoder fixture, deliberately not a valid executable graph or trusted
    # build. An internally consistent envelope must not confer authority.
    return wire.Description(
        (*wire.VERSIONS, "a" * 64),
        "a" * 64,
        wire.Address("entry", 0),
        tuple((name, ()) for name in wire.MEMBERS),
    )


def test_decoder_is_not_an_authority_constructor():
    description = data_only()
    raw = wire.encode(description)
    assert wire.decode(raw) == description
    with pytest.raises(wire.CompiledError, match="COMPILED_QUERY"):
        verify_description(wire.decode(raw))
    assert wire.content_pin(raw) != wire.content_pin(raw + b" ")


@pytest.mark.parametrize(
    "change,category",
    [
        (lambda v: v.update(format="pietto.sql-emission-observation.v1"), "FORMAT"),
        (lambda v: v.update(extra="unrecognized"), "HEADER"),
        (lambda v: v["members"].reverse(), "MEMBERS"),
        (lambda v: v["members"].pop(), "MEMBERS"),
        (lambda v: v["members"].append(v["members"][0]), "MEMBERS"),
        (lambda v: v.update(query=["entry", True]), "ADDRESS"),
    ],
)
def test_closed_envelope_corruption(change, category):
    value = json.loads(wire.encode(data_only()))
    change(value)
    raw = json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()
    with pytest.raises(wire.CompiledError, match="COMPILED_" + category):
        wire.decode(raw)


def test_duplicate_trailing_unicode_and_depth_refuse():
    raw = wire.encode(data_only())
    with pytest.raises(wire.CompiledError, match="DUPLICATE_KEY"):
        wire.decode(raw.replace(b'{"format":', b'{"format":"wrong","format":', 1))
    for invalid in (raw + b"{}", b'"\xff"', raw + b"\n"):
        with pytest.raises(wire.CompiledError):
            wire.decode(invalid)
    with pytest.raises(wire.CompiledError, match="DEPTH_LIMIT"):
        wire.decode(b"[" * (wire.MAX_DEPTH + 1) + b"0" + b"]" * (wire.MAX_DEPTH + 1))


def test_compiled_literal_ancestry_retains_new_expression_parent_kinds():
    span = Span(path="compiled.pietto", line=1, column=1, end_line=1, end_column=2)
    conditional = ConditionalExpr(
        span=span,
        when_true=LiteralExpr(span=span, value=1),
        condition=LiteralExpr(span=span, value=True),
        when_false=LiteralExpr(span=span, value=2),
    )
    membership = MembershipExpr(
        span=span,
        value=LiteralExpr(span=span, value=1),
        options=(LiteralExpr(span=span, value=1),),
        negated=True,
    )
    cast = CastExpr(
        span=span,
        value=LiteralExpr(span=span, value=1),
        target=TypeExpr(
            span=span,
            name="Float",
            arguments=(),
            nullability=Nullability.IMPLICIT,
        ),
    )
    owner = object()
    sites = tuple(
        SimpleNamespace(
            position=SimpleNamespace(
                ancestry=((parent, position),),
                literal=literal,
                owner=owner,
                role=SimpleNamespace(value="select"),
            ),
            disposition=SimpleNamespace(value="bound"),
            reason=None,
        )
        for parent, position, literal in (
            (conditional, 1, conditional.condition),
            (membership, 1, membership.options[0]),
            (cast, 0, cast.value),
        )
    )
    exporter = object.__new__(_Export)
    exporter.request = SimpleNamespace(
        plan=SimpleNamespace(literal_sites=sites, literal_slots=(), parameters=())
    )
    exporter.artifact = SimpleNamespace(parameter_uses=())
    exporter.sites = {}
    exporter.literals = {}
    exporter.slots = {}
    records = []

    def declaration(owner):
        return owner

    def add(kind, *values):
        records.append((kind, *values))
        return wire.Address(kind, len(records) - 1)

    exporter.declaration = declaration
    exporter.add = add

    exporter.literal_records()

    assert [record[4] for record in records if record[0] == "site"] == [
        (("conditional", 1),),
        (("membership", 1),),
        (("cast", 0),),
    ]


def _header(record, field, value):
    values = list(record.values)
    values[wire.FIELDS["parameter"].index(field)] = value
    return type(record)(record.address, tuple(values))


def _parameterized(directory, target, variant, case="Q_query_parameters"):
    """The compiled root of a published conformance query (by default the v2
    query that declares parameters)."""
    import _pietto_sql_emission as probe
    from pietto._project.project_compiled_build import build_compiled

    item = probe.fixture(target, case, variant)
    _, outcome = probe.build_case(
        directory, item["source"], item["contract"], item["policy"]
    )
    return build_compiled(outcome.artifact)


def _relabelled(payload, marker):
    """The same canonical payload under another format marker."""
    document = json.loads(payload)
    return json.dumps(
        {**document, "format": marker}, ensure_ascii=False, separators=(",", ":")
    ).encode()


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_parameterized_root_travels_as_a_v2_payload(tmp_path, target):
    from pietto._project.model import CompiledProjectInput
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    built = _parameterized(tmp_path / "v2", target, "bind")
    assert json.loads(built.payload)["format"] == wire.PARAMETERIZED_FORMAT
    assert wire.PARAMETERIZED_FORMAT != wire.FORMAT
    assert built.compatibility[: len(wire.VERSIONS)] == wire.VERSIONS
    # The unbound template decodes byte for byte and loads under its records.
    assert wire.encode(wire.decode(built.payload)) == built.payload
    loaded = prepare_compiled_template(
        load_compiled(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
    )
    assert [(p.name, p.tag, p.nullable) for p in loaded.parameters] == [
        ("low", "Int", False),
        ("label", "Text", True),
    ]
    # The marker names the records: a v1 marker on it, a v2 marker on a root
    # without parameters and an unknown marker are all refused.
    plain = _parameterized(tmp_path / "v1", target, "bag", "G_emission_table_bag")
    assert json.loads(plain.payload)["format"] == wire.FORMAT
    for payload, marker, word in (
        (built.payload, wire.FORMAT, "COMPILED_CANONICAL"),
        (plain.payload, wire.PARAMETERIZED_FORMAT, "COMPILED_CANONICAL"),
        (built.payload, "pietto.compiled-execution.v3", "COMPILED_FORMAT"),
    ):
        with pytest.raises(wire.CompiledError, match=f"^{word}$"):
            wire.decode(_relabelled(payload, marker))
    description = built.root.description
    header = [r for r in description.records if r.address.kind == "parameter"]
    assert [(r.get("label"), r.get("tag")) for r in header] == [
        ("low", "Int"),
        ("label", "Text"),
    ]

    def forged(change):
        return type(description)(
            description.compatibility,
            description.producer,
            description.query,
            tuple(
                (name, tuple(change(r) for r in records))
                for name, records in description.members
            ),
        )

    reordered = forged(lambda r: _header(r, "ordinal", 0) if r is header[1] else r)
    # One caller entry must never bind two parameters.
    renamed = forged(lambda r: _header(r, "label", "low") if r is header[1] else r)
    unnamed = forged(lambda r: _header(r, "label", "a b;--") if r is header[1] else r)
    for damaged in (reordered, renamed, unnamed):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PARAMETER$"):
            verify_description(damaged)

    def declared(count):
        # Well-formed header records after the two the query declares.
        extra = tuple(
            type(header[0])(
                wire.Address("parameter", i),
                _header(_header(header[0], "ordinal", i), "label", "p%d" % i).values,
            )
            for i in range(len(header), count)
        )
        return type(description)(
            description.compatibility,
            description.producer,
            description.query,
            tuple(
                (name, records + extra if name == "parameters" else records)
                for name, records in description.members
            ),
        )

    verify_description(declared(64))
    with pytest.raises(wire.CompiledError, match="^COMPILED_PARAMETER$"):
        verify_description(declared(65))
    retyped = forged(lambda r: _header(r, "tag", "Text") if r is header[0] else r)
    root = CompiledProjectInput(
        retyped,
        wire.content_pin(wire.encode(retyped)),
        retyped.producer,
        retyped.compatibility,
    )
    with pytest.raises(wire.CompiledError, match="^COMPILED_OPERATOR_TYPE$"):
        prepare_compiled_template(root)


WINDOW_COUNTS = """query result(k: Int, b: Int):
    from rows
    select:
        id
        a = lag(id, k) window(order by id)
        n = ntile(b) window(order by id)
"""


def _forged(description, change):
    return type(description)(
        description.compatibility,
        description.producer,
        description.query,
        tuple(
            (name, tuple(change(r) for r in records))
            for name, records in description.members
        ),
    )


def test_a_window_parameter_argument_is_tied_to_its_own_read(tmp_path, monkeypatch):
    """Export, structure and semantics each re-derive a window count read: a
    swapped read, a nullable count and a widened interval are all refused."""
    from dataclasses import replace
    import _pietto_sql_emission as probe
    from pietto._project import project_sql_emission_windows as windowing
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_verification import verify_export
    from pietto._project.project_completed_semantics import (
        derive_compiled_semantics,
        verify_compiled_semantics,
    )

    item = probe.parameterized_fixture("postgres", WINDOW_COUNTS)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    built = build_compiled(outcome.artifact)
    description = built.root.description
    values = [r for r in description.records if r.address.kind == "window_value"]
    (value, offset), (bucket,) = (v.get("arguments") for v in values)
    assert (offset[0], bucket[0]) == ("offset", "bucket")
    assert offset[1].kind == bucket[1].kind == "parameter_read"
    position = wire.FIELDS["window_value"].index("arguments")

    def arguments(record, replaced):
        changed = list(record.values)
        changed[position] = replaced
        return type(record)(record.address, tuple(changed))

    def one_sided(record):
        if record is not values[0]:
            return record
        return arguments(record, (value, ("offset", bucket[1])))

    def swapped(record):
        if record is values[1]:
            return arguments(record, (("bucket", offset[1]),))
        return one_sided(record)

    # A valid-looking read of the other count parameter: the two reads trade
    # places, so each keeps one reader and only the export sees the swap.
    with pytest.raises(wire.CompiledError, match="^COMPILED_EXPORT_WINDOW_PARAMETER$"):
        verify_export(_forged(description, swapped), outcome.artifact)
    # A one-sided swap leaves a header read outside every expression.
    with pytest.raises(wire.CompiledError, match="^COMPILED_PARAMETER_OWNER$"):
        verify_description(_forged(description, one_sided))
    header = [r for r in description.records if r.address.kind == "parameter"]
    nullable = _forged(
        description, lambda r: _header(r, "nullable", True) if r is header[0] else r
    )
    with pytest.raises(wire.CompiledError, match="^COMPILED_WINDOW_PARAMETER$"):
        verify_description(nullable)
    root = built.root
    verify_compiled_semantics(derive_compiled_semantics(root, (), (1, 1)))
    with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        derive_compiled_semantics(root, (), (0, 0))
    exact = windowing.count_realization

    def widened(*arguments, **keywords):
        found = exact(*arguments, **keywords)
        if keywords.get("bound") or found is None:
            return found
        return replace(
            found,
            domain={**found.domain, "min": "0"},
            proven_int_range=(0, (1 << 31) - 1),
        )

    # The template's bucket interval claims 0: only the verifier refuses it.
    with monkeypatch.context() as patch:
        patch.setattr(windowing, "count_realization", widened)
        forged = derive_compiled_semantics(root, (), None)
    with pytest.raises(wire.CompiledError, match="^COMPILED_SEMANTIC_REALIZATION$"):
        verify_compiled_semantics(forged)


def test_a_parameter_read_fact_keeps_its_proven_int_range(tmp_path, monkeypatch):
    from dataclasses import replace
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_completed_semantics import (
        derive_compiled_semantics,
        verify_compiled_semantics,
    )

    root = _parameterized(tmp_path, "postgres", "preserve").root
    verify_compiled_semantics(derive_compiled_semantics(root, (), (1, "x")))
    # `above = low + 1` leaves the Int carrier for the largest value.
    with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        derive_compiled_semantics(root, (), (2**63 - 1, "x"))
    exact = physical.parameter_realization

    def narrowed(*arguments, **keywords):
        found = exact(*arguments, **keywords)
        return replace(found, proven_int_range=(0, 0)) if found.tag == "Int" else found

    # A derivation whose Int read claims a narrower proof than its value
    # passes its own arithmetic check, so only the verifier can refuse it.
    with monkeypatch.context() as patch:
        patch.setattr(physical, "parameter_realization", narrowed)
        forged = derive_compiled_semantics(root, (), (2**63 - 1, "x"))
    with pytest.raises(wire.CompiledError, match="^COMPILED_SEMANTIC_REALIZATION$"):
        verify_compiled_semantics(forged)


def _set(record, field, value):
    values = list(record.values)
    values[wire.FIELDS[record.address.kind].index(field)] = value
    return type(record)(record.address, tuple(values))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_repinned_v2_payload_with_valid_looking_swaps_never_loads(tmp_path, target):
    """Each forgery keeps every value well formed and is re-pinned, so only
    the loader's own derivation can refuse it."""
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    built = _parameterized(tmp_path, target, "bind")
    description = built.root.description
    low, label = (r for r in description.records if r.address.kind == "parameter")
    first_read = next(
        r for r in description.records if r.address.kind == "parameter_read"
    )
    first, second = [r for r in description.records if r.address.kind == "native_use"][
        :2
    ]
    forgeries = {
        # label NULL becomes illegal, which its own port type still reads.
        "not_null_label": (lambda r: _set(r, "nullable", False) if r is label else r),
        "float_low": (lambda r: _set(r, "tag", "Float") if r is low else r),
        "read_of_label": (
            lambda r: _set(r, "parameter", label.address) if r is first_read else r
        ),
        "server_index": (
            lambda r: _set(r, "index", r.get("index") + 1) if r is first else r
        ),
        "swapped_occurrences": (
            lambda r: (
                _set(r, "slot", second.get("slot"))
                if r is first
                else _set(r, "slot", first.get("slot"))
                if r is second
                else r
            )
        ),
        "swapped_ordinals": (
            lambda r: (
                _set(r, "ordinal", 1)
                if r is low
                else _set(r, "ordinal", 0)
                if r is label
                else r
            )
        ),
    }
    words = {
        "not_null_label": "COMPILED_PORT_TYPE",
        "float_low": "COMPILED_PHYSICAL_DOMAIN",
        "read_of_label": "COMPILED_OPERATOR_TYPE",
        "server_index": "COMPILED_PLAN_USES",
        "swapped_occurrences": "COMPILED_PLAN_USES"
        if target == "postgres"
        else "COMPILED_EMISSION_PARAMETER_INVENTORY",
        "swapped_ordinals": "COMPILED_PARAMETER",
    }
    for name, change in forgeries.items():
        forged = wire.Description(
            description.compatibility,
            description.producer,
            description.query,
            tuple(
                (member, tuple(change(r) for r in records))
                for member, records in description.members
            ),
        )
        raw = wire.encode(forged)
        assert json.loads(raw)["format"] == wire.PARAMETERIZED_FORMAT
        with pytest.raises(wire.CompiledError) as refused:
            prepare_compiled_template(
                load_compiled(
                    raw,
                    expected_pin=wire.content_pin(raw),
                    accepted_producer=forged.producer,
                    accepted_compatibility=forged.compatibility,
                )
            )
        assert (name, str(refused.value)) == (name, words[name])
        # The caller's own pin names the original bytes only.
        with pytest.raises(wire.CompiledError, match="^COMPILED_CONTENT_PIN$"):
            load_compiled(
                raw,
                expected_pin=built.pin,
                accepted_producer=built.producer,
                accepted_compatibility=built.compatibility,
            )


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_only_the_entry_query_and_its_lets_read_the_header(tmp_path, target):
    """A let's read travels in the v2 root and binds; a re-pinned root that
    moves a read into another declaration is not one compile_query makes."""
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import (
        bind_values,
        prepare_compiled_template,
    )

    built = _parameterized(tmp_path / "let", target, "let_bind")
    template = prepare_compiled_template(
        load_compiled(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
    )
    literals = tuple(
        (s, s.original.site.position.literal.value) for s in template.slots
    )
    bound = bind_values(
        template, literals, tuple(zip(template.parameters, (4, "x"), strict=True))
    )
    assert bound.artifact.rendered.sql == template.artifact.rendered.sql
    assert bound.arguments == (
        (4, 3, "x", 1) if target == "postgres" else (4, 3, "x", 4, 1, 4)
    )

    import _pietto_sql_emission as probe
    from pietto._project.project_compiled_build import build_compiled

    item = probe.fixture(target, "Q_query_parameters", "preserve")
    source = (
        item["source"]
        .replace(
            "query result(",
            "table t:\n    from rows\n    where plain > 5\n    select:\n        id\n"
            "        plain\nquery result(",
        )
        .replace("    from rows\n    where id > low", "    from t\n    where id > low")
    )
    _, outcome = probe.build_case(
        tmp_path / "two", source, item["contract"], item["policy"]
    )
    description = build_compiled(outcome.artifact).root.description
    records = {r.address: r for r in description.records}
    (table,) = (
        r
        for r in description.records
        if r.address.kind == "declaration" and r.get("label") == "t"
    )
    (outer,) = (
        r
        for r in description.records
        if r.address.kind == "operation"
        and r.get("operator") == ("comparison", ">")
        and any(o.kind == "parameter_read" for o in r.get("operands"))
    )
    (inner,) = (
        r
        for r in description.records
        if r.address.kind == "operation"
        and r.get("operator") == ("comparison", ">")
        and any(
            records[u].get("owner") == table.address
            for u in records
            if u.kind == "row" and records[u].get("predicate") == r.address
        )
    )
    # Swap the leaves: `t` now reads `low`, the entry reads the literal.
    read = next(o for o in outer.get("operands") if o.kind == "parameter_read")
    leaf = inner.get("operands")[1]

    def change(record):
        if record is outer:
            return _set(record, "operands", (outer.get("operands")[0], leaf))
        if record is inner:
            return _set(record, "operands", (inner.get("operands")[0], read))
        return record

    swapped = wire.Description(
        description.compatibility,
        description.producer,
        description.query,
        tuple(
            (member, tuple(change(r) for r in records_))
            for member, records_ in description.members
        ),
    )

    # `t` aggregates the entry's `low + 1`. Records of two kinds may come in
    # either order, so moving the aggregate last lets the entry's row walk
    # the shared operation first; `t` must still be refused.
    _, outcome = probe.build_case(
        tmp_path / "order",
        item["source"].split("query result(", 1)[0]
        + "table t:\n    from rows\n    group by plain\n    select:\n        plain\n"
        "        n = max(id)\nquery result(low: Int):\n    from t\n"
        "    where n > low + 1\n    select:\n        plain\n",
        item["contract"],
        item["policy"],
    )
    ordered = build_compiled(outcome.artifact).root.description
    (shared,) = (
        r
        for r in ordered.records
        if r.address.kind == "operation"
        and any(o.kind == "parameter_read" for o in r.get("operands"))
    )
    (value,) = (r for r in ordered.records if r.address.kind == "aggregate_value")
    (aggregate,) = (r for r in ordered.records if r.address.kind == "aggregate")
    moved = wire.Description(
        ordered.compatibility,
        ordered.producer,
        ordered.query,
        tuple(
            (
                member,
                tuple(
                    _set(r, "arguments", (shared.address,)) if r is value else r
                    for r in records_
                    if r is not aggregate
                )
                + ((aggregate,) if member == "structure" else ()),
            )
            for member, records_ in ordered.members
        ),
    )
    for forged in (swapped, moved):
        raw = wire.encode(forged)
        with pytest.raises(wire.CompiledError, match="^COMPILED_PARAMETER_OWNER$"):
            load_compiled(
                raw,
                expected_pin=wire.content_pin(raw),
                accepted_producer=forged.producer,
                accepted_compatibility=forged.compatibility,
            )


# Phase70 S11 x S10/S12/S14: header reads inside lets with capture lines.
HEADER_IN_CAPTURES = """query result(cut: Int, hi: Int | None):
    let later:
        capture lhs
        from rhs
        where rhs.id > lhs.id and rhs.id < hi and rhs.id != 100
        select:
            later_id = id
        order by:
            id desc
        limit 2
    let matched:
        capture lhs
        from rhs
        where rhs.key == lhs.key and rhs.id > cut
        select:
            id
    from lhs
    let l = later
    left join l on l.later_id > cut
    where exists matched and lhs.id < hi
    select:
        id = lhs.id
        later_id = l.later_id
"""


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_header_reads_inside_capturing_lets_round_trip_and_bind_in_order(
    tmp_path, target
):
    """A LATERAL top-k let and an EXISTS-read let read the header; the v2
    root carries their reads, decodes byte for byte and binds them in the
    template's placeholder order, the slot between them included."""
    import _pietto_sql_emission as probe
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import (
        bind_values,
        prepare_compiled_template,
    )

    item = probe.join_witness(target, HEADER_IN_CAPTURES, policy="bind_safe_literals")
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED", outcome.blockers
    assert outcome.artifact is not None
    built = build_compiled(outcome.artifact)
    assert json.loads(built.payload)["format"] == wire.PARAMETERIZED_FORMAT
    assert wire.encode(wire.decode(built.payload)) == built.payload
    template = prepare_compiled_template(
        load_compiled(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
    )
    assert template.artifact.rendered.sql == outcome.artifact.rendered.sql
    assert [(p.name, p.nullable) for p in template.parameters] == [
        ("cut", False),
        ("hi", True),
    ]
    literals = tuple(
        (s, s.original.site.position.literal.value) for s in template.slots
    )
    for values, arguments in (
        # PostgreSQL: hi=$1 (let later), 100=$2, cut=$3 (ON, let matched),
        # hi again; MySQL: one marker per read in rendering order.
        ((3, 7), (7, 100, 3) if target == "postgres" else (7, 100, 3, 3, 7)),
        (
            (3, None),
            (None, 100, 3) if target == "postgres" else (None, 100, 3, 3, None),
        ),
    ):
        bound = bind_values(
            template, literals, tuple(zip(template.parameters, values, strict=True))
        )
        assert bound.artifact.rendered.sql == template.artifact.rendered.sql
        assert bound.arguments == arguments
    # A re-pinned root whose first two native uses trade slots is refused.
    description = built.root.description
    first, second = [r for r in description.records if r.address.kind == "native_use"][
        :2
    ]

    def change(record):
        if record is first:
            return _set(record, "slot", second.get("slot"))
        if record is second:
            return _set(record, "slot", first.get("slot"))
        return record

    forged = wire.Description(
        description.compatibility,
        description.producer,
        description.query,
        tuple(
            (member, tuple(change(r) for r in records))
            for member, records in description.members
        ),
    )
    raw = wire.encode(forged)
    with pytest.raises(wire.CompiledError):
        prepare_compiled_template(
            load_compiled(
                raw,
                expected_pin=wire.content_pin(raw),
                accepted_producer=forged.producer,
                accepted_compatibility=forged.compatibility,
            )
        )


@pytest.fixture(scope="module", params=("postgres", "mysql"))
def modern_predicate_bundle(tmp_path_factory, request):
    """One immutable source/compiled acquisition per target for call-boundary checks."""
    import _pietto_sql_emission as probe
    from pietto._project.project_compiled_build import build_compiled

    target = request.param
    item = probe.join_witness(target, "")
    source = f"""shape Row:
    id: Int
    key: Int | None
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
relationship Active(l: Row, r: Row):
    l.id == r.id and r.id > 0
relationship Either(l: Row, r: Row):
    l.id == r.id or l.key == r.key
query result:
    from lhs
    inner join rhs on Active(lhs, rhs) and (Either(lhs, rhs) or not Active(lhs, rhs))
    where Active(lhs, rhs)
    select:
        id = lhs.id
        flag = Active(lhs, rhs)
        coalesced = coalesce(rhs.key, lhs.id)
        conditional = lhs.id if rhs.key is None else rhs.key
        membership = lhs.id in (1, 2)
        floating = Float(lhs.id)
"""
    _, outcome = probe.build_case(
        tmp_path_factory.mktemp("modern-compiled-" + target),
        source,
        item["contract"],
        item["policy"],
    )
    assert outcome.status == "VERIFIED", outcome.blockers
    assert outcome.artifact is not None
    return build_compiled(outcome.artifact), outcome.artifact


@pytest.mark.parametrize(
    "mutation", ("drop_equality", "or_equality", "argument_ports", "argument_ordinal")
)
def test_compiled_modern_call_forgery_is_refused(modern_predicate_bundle, mutation):
    built, _ = modern_predicate_bundle
    description = built.root.description
    records = built.root.records
    calls = tuple(r for r in records.values() if r.address.kind == "predicate_call")
    original = calls[0]
    field, replacement = "equalities", ()
    category = "PREDICATE_EQUALITIES"
    if mutation == "or_equality":
        original = calls[1]
        replacement = calls[0].get("equalities")
    elif mutation in ("argument_ports", "argument_ordinal"):
        original = records[calls[0].get("arguments")[0]]
        if mutation == "argument_ports":
            field = "ports"
            replacement = records[calls[0].get("arguments")[1]].get("ports")
            category = "PREDICATE_BINDING"
        else:
            field, replacement, category = "binding", 1, "PREDICATE_BINDING"
    forged = wire.Description(
        description.compatibility,
        description.producer,
        description.query,
        tuple(
            (
                name,
                tuple(
                    _set(record, field, replacement) if record is original else record
                    for record in members
                ),
            )
            for name, members in description.members
        ),
    )
    with pytest.raises(wire.CompiledError, match="^COMPILED_" + category + "$"):
        verify_description(forged)


def test_a_description_of_an_earlier_version_is_refused(modern_predicate_bundle):
    description = modern_predicate_bundle[0].root.description
    assert description.compatibility[:4] == wire.VERSIONS
    schema, semantic, occurrence, profile = wire.VERSIONS
    earlier = (schema - 1, semantic, occurrence - 1, profile)
    for labels in (
        earlier,
        (*wire.VERSIONS[:2], *earlier[2:]),
        (*earlier[:2], *wire.VERSIONS[2:]),
    ):
        forged = wire.Description(
            (*labels, description.compatibility[4]),
            description.producer,
            description.query,
            description.members,
        )
        with pytest.raises(wire.CompiledError, match="^COMPILED_COMPATIBILITY$"):
            verify_description(forged)


@pytest.mark.parametrize(
    "field,value",
    (
        ("logical", ("collection", "non_null")),
        ("logical", ("Float", "nullable")),
        ("meaning", "UUID"),
    ),
)
def test_an_output_record_repeats_its_port_exactly(
    modern_predicate_bundle, field, value
):
    """No reader reads an output record's own type; a bundle whose output
    record disagrees with its port is refused at load."""
    from pietto._project.project_compiled_loading import load_compiled

    built, _ = modern_predicate_bundle
    records = built.root.records
    first = records[wire.Address("output", 0)]
    assert (first.get("logical"), first.get("meaning")) == (
        records[first.get("port")].get("logical"),
        None,
    )
    raw = wire.encode(
        _forged(
            built.root.description,
            lambda r: _set(r, field, value) if r.address == first.address else r,
        )
    )
    with pytest.raises(wire.CompiledError, match="^COMPILED_OUTPUT_PORT$"):
        load_compiled(
            raw,
            expected_pin=wire.content_pin(raw),
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )


@pytest.fixture(scope="module", params=("postgres", "mysql"))
def any_retained_bundle(tmp_path_factory, request):
    """Share the immutable selected/retained acquisition; mutations stay local."""
    body = """    from lhs
    where any(Same(lhs, candidate) for candidate in rhs)
    let candidate = rhs
    inner join candidate on Same(lhs, candidate)
    let bounded = ranked
    inner join bounded on candidate.id == bounded.id
    where not any(Same(candidate, candidate) for candidate in rhs)
    select:
        id = lhs.id
        matched = candidate.id
"""
    return _retained_any_bundle(
        tmp_path_factory.mktemp("any-retained-" + request.param), request.param, body
    )


@pytest.fixture(scope="module", params=("postgres", "mysql"))
def any_value_retained_bundle(tmp_path_factory, request):
    body = """    from lhs
    let candidate = rhs
    inner join candidate on Same(lhs, candidate) and any(Same(lhs, local_row) and local_row.id == candidate.id for local_row in rhs)
    let bounded = ranked
    inner join bounded on candidate.id == bounded.id
    let found = any(Same(candidate, local_row) for local_row in rhs)
    where lhs.key is None or any(Same(lhs, local_row) for local_row in rhs) or found
    select:
        id = lhs.id
        found
        again = not found
        nested = any(any(Same(parent_row, child_row) and child_row.id == lhs.id for child_row in rhs) for parent_row in rhs)
        nullable_flag = any(local_row.key == lhs.key for local_row in ranked)
        null_flag = any(None for local_row in ranked)
"""
    return _retained_any_bundle(
        tmp_path_factory.mktemp("any-value-retained-" + request.param),
        request.param,
        body,
    )


def _retained_any_bundle(directory, target, body):
    from dataclasses import replace
    import _pietto_sql_emission as probe
    from pietto.ast_nodes import AuthoredJoinKind
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_completed_semantics import (
        with_project_single_match_requests,
    )
    from pietto._project.project_single_match import (
        ProjectSingleMatchRequest,
        ProjectSingleMatchAssessment,
    )
    from pietto._project.project_query_block_ir import build_project_query_block_ir
    from pietto._project.project_query_block_ir_verification import (
        verify_project_query_block_ir,
        build_project_query_block_ir_analysis_bundle,
    )
    from pietto._project.project_sql_plan import build_project_sql_plan
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan
    from pietto._project.project_sql_emission import emit_project_sql

    item = probe.join_witness(target, "")
    header = f"""shape Row:
    id: Int
    key: Int | None
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
relationship Same(left: Row, right: Row):
    left.id == right.id
table ranked:
    from rhs
    where any(Same(local_row, local_row) for local_row in rhs)
    select:
        id = rhs.id
        key = rhs.key
    limit 1
"""
    source = header + "".join(
        f"query {name}:\n" + body for name in ("result", "unused_a", "unused_b")
    )
    checked, _ = probe.build_case(
        directory,
        source,
        item["contract"],
        item["policy"],
    )
    completed = checked.completed
    requests = []
    for condition in completed.roots.join_conditions.entries:
        if (
            condition.use.clause.kind is not AuthoredJoinKind.INNER
            or condition.use.target_binding.name != "bounded"
        ):
            continue
        request = ProjectSingleMatchRequest(
            owner=condition.use.owner, use=condition.use, condition=condition
        )
        assessment = ProjectSingleMatchAssessment(
            root=completed.effective_outputs, request=request
        )
        requests.append(replace(request, input_pairs=assessment.input_pairs))
    assert len(requests) == 3
    completed = with_project_single_match_requests(completed, tuple(requests))
    ir = build_project_query_block_ir(completed)
    bundle = build_project_query_block_ir_analysis_bundle(
        verify_project_query_block_ir(ir)
    )
    (selected,) = tuple(o for o in ir.owners if o.definition.name == "result")
    plan = build_project_sql_plan(
        completed, bundle, selected, literal_policy=checked.literal_policy
    )
    verified = verify_project_sql_plan(
        plan, completed, bundle, selected, literal_policy=checked.literal_policy
    )
    emitted = emit_project_sql(verified, item["contract"].encode())
    assert emitted.status == "VERIFIED", {
        "plan_issues": verified.issues,
        "cli_errors": emitted.cli_errors,
        "diagnostics": emitted.diagnostics,
        "blockers": emitted.blockers,
    }
    assert emitted.artifact is not None
    return build_compiled(emitted.artifact), emitted.artifact


def test_compiled_any_retains_siblings_calls_and_hidden_binding_gaps(
    any_retained_bundle,
):
    from pietto._project.project_execution_template import prepare_compiled_template
    from pietto._project.project_sql_emission import CompiledEmissionArtifact

    built, original = any_retained_bundle
    records = built.root.records
    entry = records[built.root.description.query]
    assert len(entry.get("retained")) == 2
    assert len(entry.get("requests")) == 3
    filters = tuple(r for r in records.values() if r.address.kind == "any_filter")
    by_owner = {}
    for record in filters:
        join = records[record.get("join")]
        owner = records[join.get("owner")].get("label")
        by_owner.setdefault(owner, []).append(record)
    assert tuple(by_owner) == ("result", "unused_a", "unused_b")
    for owner_filters in by_owner.values():
        (record,) = owner_filters
        assert record.get("prefix") == 0
        assert record.get("context") == "join_filter"
        join = records[record.get("join")]
        assert join.get("kind") == "semi"
        (call,) = wire.predicate_calls(records, join)
        arguments = tuple(records[a] for a in call.get("arguments"))
        assert arguments[-1].get("binding") == 1
        assert len(call.get("equalities")) == 1
        assert join.get("equalities") == ()
    values = tuple(r for r in records.values() if r.address.kind == "any_value")
    (ranked,) = tuple(
        r.address
        for r in records.values()
        if r.address.kind == "declaration" and r.get("label") == "ranked"
    )
    (shared,) = tuple(
        r
        for r in values
        if records[records[r.get("read")].get("consumer")].get("owner") == ranked
    )
    assert shared.get("context") == "where" and shared.get("prefix") == 0
    assert len(values) == 4
    inner = tuple(
        r
        for r in records.values()
        if r.address.kind == "join"
        and r.get("kind") == "inner"
        and wire.predicate_calls(records, r)
    )
    assert len(inner) == 3
    for join in inner:
        (call,) = wire.predicate_calls(records, join)
        assert tuple(records[a].get("binding") for a in call.get("arguments")) == (0, 2)
        owner_filters = by_owner[records[join.get("owner")].get("label")]
        (tail,) = tuple(
            records[r.get("read")]
            for r in values
            if records[records[r.get("read")].get("consumer")].get("owner")
            == join.get("owner")
        )
        (tail_call,) = wire.predicate_calls(records, records[tail.get("consumer")])
        arguments = tuple(records[a] for a in tail_call.get("arguments"))
        assert tuple(argument.get("binding") for argument in arguments) == (0, 0)
        assert arguments[0].get("use") == arguments[1].get("use") == tail.address
        assert arguments[0].get("ports") == arguments[1].get("ports")
        assert tail_call.get("equalities") == ()
        right_uses = (
            *tuple(
                records[stage.get("inputs")[1]]
                for stage in (
                    records[owner_filters[0].get("join")],
                    join,
                )
            ),
            tail,
        )
        assert len({use.address for use in right_uses}) == 3
        assert len({use.get("producer") for use in right_uses}) == 1
    assert len({r.get("location") for r in filters}) == 3
    assert len({r.get("location") for r in values if r is not shared}) == 3
    loaded = prepare_compiled_template(built.root)
    assert isinstance(loaded.artifact, CompiledEmissionArtifact)
    assert loaded.artifact.rendered.sql == original.rendered.sql
    assert len(loaded.artifact.request.plan.all_single_matches) == 3
    assert len(loaded.artifact.request.plan.single_matches) == 1


@pytest.mark.parametrize(
    "mutation", ("stage", "prefix", "context", "location", "sibling")
)
def test_compiled_any_mapping_forgery_is_refused(any_retained_bundle, mutation):
    from dataclasses import replace

    built, _ = any_retained_bundle
    records = built.root.records
    filters = tuple(r for r in records.values() if r.address.kind == "any_filter")
    original = filters[0]
    field, replacement, category = "prefix", 1, "ANY_PREFIX"
    if mutation == "stage":
        field, category = "join", "ANY_STAGE"
        replacement = next(
            r.address
            for r in records.values()
            if r.address.kind == "join" and r.get("kind") == "inner"
        )
    elif mutation == "context":
        field, replacement, category = "context", "where", "ANY_CONTEXT"
    elif mutation == "location":
        field, replacement, category = (
            "location",
            filters[-1].get("location"),
            "ANY_LOCATION",
        )
    elif mutation == "sibling":
        field, replacement, category = "join", filters[2].get("join"), "ANY_STAGE"
    forged = replace(
        built.root.description,
        members=tuple(
            (
                name,
                tuple(
                    _set(record, field, replacement) if record is original else record
                    for record in members
                ),
            )
            for name, members in built.root.description.members
        ),
    )
    with pytest.raises(wire.CompiledError, match="^COMPILED_" + category + "$"):
        verify_description(forged)


def test_compiled_any_export_refuses_omitted_authored_inventory(any_retained_bundle):
    from pietto._project.project_compiled_verification import verify_any_export

    built, original = any_retained_bundle
    omitted = {
        address: record
        for address, record in built.root.records.items()
        if address.kind != "any_filter"
    }
    with pytest.raises(wire.CompiledError, match="^COMPILED_EXPORT_ANY_INVENTORY$"):
        verify_any_export(omitted, original.request.plan)


def test_compiled_any_values_preserve_selected_and_retained_lexical_occurrences(
    any_value_retained_bundle,
):
    from pietto._project.project_execution_template import prepare_compiled_template
    from pietto._project.project_sql_emission import CompiledEmissionArtifact
    from pietto._project.project_sql_plan_expressions import ProjectSQLAny

    built, original = any_value_retained_bundle
    records = built.root.records
    values = tuple(r for r in records.values() if r.address.kind == "any_value")
    per_owner = {}
    for value in values:
        read = records[value.get("read")]
        consumer = records[read.get("consumer")]
        owner = records[consumer.get("owner")].get("label")
        per_owner.setdefault(owner, []).append(value)
        operation = records[read.get("operation")]
        assert operation.get("operator") == ("exists", "exists")
        assert len(operation.get("operands")) == 1
        assert operation.get("logical") == ("Bool", "non_null")
    assert tuple(per_owner) == ("ranked", "result", "unused_a", "unused_b")
    (shared,) = per_owner.pop("ranked")
    assert shared.get("context") == "where" and shared.get("prefix") == 0
    selected = tuple(
        e for e in original.request.plan.expressions if type(e) is ProjectSQLAny
    )
    assert len(per_owner["result"]) + 1 == len(selected)
    for items in per_owner.values():
        assert {value.get("context") for value in items} == {
            "on",
            "let",
            "where",
            "select",
            "any",
        }
        assert len({value.get("read") for value in items}) == len(items)
        assert len({value.get("location") for value in items}) == len(items)
        assert all(
            value.get("prefix") == (1 if value.get("context") == "on" else 2)
            for value in items
        )
    for join in (r for r in records.values() if r.address.kind == "join"):
        calls = wire.predicate_calls(records, join)
        if not calls:
            # `candidate.id == bounded.id`, written by hand.
            assert len(wire.predicate_equalities(records, join)) == 1
            continue
        assert len(calls) == 2
        assert tuple(len(call.get("equalities")) for call in calls) == (1, 0)
        assert len(wire.predicate_equalities(records, join)) == 1
    template = prepare_compiled_template(built.root)
    assert isinstance(template.artifact, CompiledEmissionArtifact)
    assert template.artifact.rendered.sql == original.rendered.sql
    assert len(template.artifact.request.plan.all_single_matches) == 3
    assert len(template.artifact.request.plan.single_matches) == 1


@pytest.mark.parametrize(
    "mutation", ("sibling_input", "missing_values", "lost_predicate")
)
def test_compiled_any_value_scope_forgery_is_refused(
    any_value_retained_bundle, mutation
):
    from dataclasses import replace

    built, _ = any_value_retained_bundle
    records = built.root.records
    changed = None
    category = "ANY_SCOPE"
    if mutation == "sibling_input":
        original = next(
            r
            for r in records.values()
            if r.address.kind == "read" and r.get("role") == "any"
        )
        use = records[original.get("use")]
        consumer_owner = records[use.get("consumer")].get("owner")
        sibling = next(
            r
            for r in records.values()
            if r.address.kind == "expression_block_use"
            and r.get("producer") == use.get("producer")
            and records[r.get("consumer")].get("owner") != consumer_owner
        )
        changed = _set(original, "use", sibling.address)
    elif mutation == "lost_predicate":
        original = next(
            r
            for r in records.values()
            if r.address.kind == "operation"
            and r.get("operator") == ("exists", "exists")
            and r.get("operands")
        )
        changed = _set(original, "operands", ())
        category = "ANY_READ_INVENTORY"
    else:
        category = "ANY_VALUE_INVENTORY"
    forged = replace(
        built.root.description,
        members=tuple(
            (
                name,
                tuple(
                    changed
                    if changed is not None and r.address == changed.address
                    else r
                    for r in members
                    if mutation != "missing_values" or r.address.kind != "any_value"
                ),
            )
            for name, members in built.root.description.members
        ),
    )
    with pytest.raises(wire.CompiledError, match="^COMPILED_" + category + "$"):
        verify_description(forged)


# Phase77 S01/S02: MySQL checked Int and sum(Int) cells.
# Refused bodies whose forged artifact the emission's own verification
# already refuses (PIE-B1008) or another rule stops first.
_NUMERIC_UNFORGEABLE = {
    "nonnull_operand": "PIE-B1008",
    "literal_operand": "PIE-B1008",
    "narrow_operand": "PIE-B1008",
    "chained": "PIE-B1008",
    "negated_sum": "PIE-B1008",
    "sum_argument": "PIE-B1004",
    "sum_composed": "PIE-B1003",
    "sum_coalesced": "PIE-B1003",
    "beside_literal_operand": "PIE-B1008",
    "beside_two_refusals": "PIE-B1008",
    "beside_division": "PIE-B1003",
    "sum_beside_sum_argument": "PIE-B1004",
    # MC G1's neighbours: a label too long, a sum outside every cell and a
    # SMALLINT argument, which the guarded SUM's result law takes not.
    "R1": "PIE-B1002",
    "R2": "PIE-B1004",
    "X1": "PIE-B1002",
    # MC G2's: a label too long, a sum outside every cell, and aggregates
    # MySQL refuses on their own.
    "G2_R1": "PIE-B1002",
    "G2_R2": "PIE-B1004",
    "G2_X1": "PIE-B1003",
    "G2_X2": "PIE-B1003",
    "G2_X3": "PIE-B1003",
    "G2_X4": "PIE-B1003",
    "G2_variance": "PIE-B1003",
    "G2_pvariance": "PIE-B1003",
    "G2_pstdev": "PIE-B1003",
    "G2_median": "PIE-B1003",
    "G2_quantile": "PIE-B1003",
    "G2_any": "PIE-B1003",
    "G2_all": "PIE-B1003",
    # MC G3's: a label too long, a sum outside every cell, and DISTINCT over
    # an `avg`'s DOUBLE, which MySQL refuses on its own.
    "G3_R1": "PIE-B1002",
    "G3_R2": "PIE-B1004",
    "G3_X8": "PIE-B1003",
    # MC G4's: a label too long, over one level and two, an upstream item
    # outside S01's cell, a sum of an `avg`'s DOUBLE, an upstream `avg` as
    # a key or under `avg` or `count_distinct`, which main's Float key,
    # Float `avg` and `count_distinct` laws refuse first, and an upstream
    # set operation, which project semantics refuses first.
    "G4_R1": "PIE-B1002",
    "G4_R2": "PIE-B1008",
    "G4_R9": "PIE-B1004",
    "G4_R16": "PIE-B1002",
    "G4_avg_key": "PIE-B1003",
    "G4_avg_avg": "PIE-B1004",
    "G4_avg_count_distinct": "PIE-B1003",
    "G4_upstream_union": "PIE-B1003",
    # MC G5's: a label too long and a Date, Decimal, UUID or Timestamp
    # parameter. G5's R9, a bind-safe literal beside a conditional sum, is
    # forgeable since MC G7 counts a conditional sum as a sum of the cell
    # (rows.mysql_filtered_sum_cell): with every cell law open its artifact
    # exists,
    # and each reader must refuse it by G7's guard (no bind-safe `?` beside
    # a conditional sum). Its stand-in here is a conditional sum whose test
    # G7's law refuses (`>=`, G7's X1), which no opened cell law admits.
    "G5_R1": "PIE-B1002",
    "G5_R2": "PIE-B1003",
    "G5_R3": "PIE-B1003",
    "G5_R4": "PIE-B1003",
    "G5_timestamp": "PIE-B1003",
    "G5_R9_ge": "PIE-B1004",
    # MC G6's: a label too long, a sum outside every cell, a FULL JOIN, and
    # sums that project semantics refuses first.
    "G6_R1": "PIE-B1002",
    "G6_R2": "PIE-B1004",
    "G6_R3": "PIE-B1003",
    "G6_X1": "PIE-B1003",
    "G6_X2": "PIE-B1003",
    # MC G8's: a label too long, a sum of an operation, a `Float` sum, an
    # `avg` column as a key, which main's Float key law refuses first, and a
    # conditional sum at the top whose test reads a column of the level
    # below, which no opened cell law admits (G7's test reads a source
    # field).
    "G8_R1": "PIE-B1002",
    "G8_R8": "PIE-B1004",
    "G8_X1": "PIE-B1004",
    "G8_avg_key": "PIE-B1003",
    "G8_cond_top": "PIE-B1004",
    "G8_cond_top_sum_test": "PIE-B1004",
}


def _numeric_cells_opened(patch):
    """The emission law with every MySQL Int sign, arithmetic, `abs` and
    sum counted as in a cell over any Int operand."""
    from pietto._project import project_sql_emission_rows as rows

    patch.setattr(rows, "mysql_checked_cell", lambda plan, expression, values: True)
    patch.setattr(
        rows,
        "mysql_checked_operands",
        lambda values: bool(values) and all(value.tag == "Int" for value in values),
    )
    patch.setattr(rows, "mysql_sum_operand", lambda value: value.tag == "Int")
    patch.setattr(rows, "mysql_sum_query", lambda plan, stage, keys, columns: True)
    patch.setattr(rows, "mysql_sum_cell", lambda aggregate, argument: True)


# Forged-only controls outside the stage tables, each (world, body): G5's R9
# with its conditional sum's test `o.c > 1` written `o.c >= 1`, an operator
# MC G7's test law (rows.mysql_sum_test) refuses, so that body keeps the
# conditional-sum refusal even while every cell law is open.
_NUMERIC_FORGED_CONTROLS = {
    "G5_R9_ge": (
        _pietto_sql_emission.grouping_world,
        _pietto_sql_emission.G5_REFUSALS["R9"].replace("o.c > 1", "o.c >= 1"),
    ),
}
assert _NUMERIC_FORGED_CONTROLS["G5_R9_ge"][1] != _pietto_sql_emission.G5_REFUSALS["R9"]


# Each refused S01/S02 body, the S01 WHERE cell whose literal a bind-safe
# `?` replaces, each MC G1 to G6 and G8 (`G2_` to `G6_` and `G8_` before
# its name) neighbour under a policy that refuses it, each SMALLINT read
# that G1, G2, G4 and G5 leave in S02's cell (`G1S_`, `G2K_`, `G4S_` and
# `G5S_` before its name), and the forged-only controls under bind-safe
# literals.
_NUMERIC_FORGED = [
    *(
        (shape, "preserve_literals")
        for shape in sorted(_pietto_sql_emission.NUMERIC_REFUSALS)
    ),
    ("s01_where", "bind_safe_literals"),
    *((shape, "bind_safe_literals") for shape in sorted(_NUMERIC_FORGED_CONTROLS)),
    *(
        (
            shape,
            _pietto_sql_emission.G1_REFUSAL_POLICIES.get(shape, ("preserve_literals",))[
                0
            ],
        )
        for shape in sorted(_pietto_sql_emission.G1_REFUSALS)
    ),
    *(
        (
            "G2_" + shape,
            _pietto_sql_emission.G2_REFUSAL_POLICIES.get(shape, ("preserve_literals",))[
                0
            ],
        )
        for shape in sorted(_pietto_sql_emission.G2_REFUSALS)
    ),
    *(
        (
            "G3_" + shape,
            _pietto_sql_emission.G3_REFUSAL_POLICIES.get(shape, ("preserve_literals",))[
                0
            ],
        )
        for shape in sorted(_pietto_sql_emission.G3_REFUSALS)
    ),
    *(
        ("G1S_" + shape, "preserve_literals")
        for shape in sorted(_pietto_sql_emission.G1_SMALLINT_REFUSALS)
    ),
    *(
        ("G2K_" + shape, "preserve_literals")
        for shape in sorted(_pietto_sql_emission.G2_S02_KEY_REFUSALS)
    ),
    *(
        ("G4S_" + shape, "preserve_literals")
        for shape in sorted(_pietto_sql_emission.G4_SMALLINT_REFUSALS)
    ),
    *(
        (
            "G5S_" + shape,
            _pietto_sql_emission.G5_SMALLINT_POLICIES.get(
                shape, ("preserve_literals",)
            )[0],
        )
        for shape in sorted(_pietto_sql_emission.G5_SMALLINT_REFUSALS)
    ),
    *(
        (
            "G4_" + shape,
            _pietto_sql_emission.G4_REFUSAL_POLICIES.get(shape, ("preserve_literals",))[
                0
            ],
        )
        for shape in sorted(_pietto_sql_emission.G4_REFUSALS)
    ),
    *(
        (
            "G5_" + shape,
            _pietto_sql_emission.G5_REFUSAL_POLICIES.get(shape, ("preserve_literals",))[
                0
            ],
        )
        for shape in sorted(_pietto_sql_emission.G5_REFUSALS)
    ),
    *(
        (
            "G6_" + shape,
            _pietto_sql_emission.G6_REFUSAL_POLICIES.get(shape, ("preserve_literals",))[
                0
            ],
        )
        for shape in sorted(_pietto_sql_emission.G6_REFUSALS)
    ),
    *(
        (
            "G8_" + shape,
            _pietto_sql_emission.G8_REFUSAL_POLICIES.get(shape, ("preserve_literals",))[
                0
            ],
        )
        for shape in sorted(_pietto_sql_emission.G8_REFUSALS)
    ),
]
# An alias of an alias, an unread alias of another relation or of a second
# import name of the upstream and an upstream declared as a relation `let`
# block leave G4's R6, R13, X10 and X9, and an alias or an unread window its
# SMALLINT reads (G4S_), the records and document of the same body read
# directly; a relation alias over JOIN rows leaves G6's R9 those of the same
# body read directly, and a `def` or relationship call or a JOIN with no
# `let` leaves G6's neighbours those of the form it inlines to or binds, as
# an unread window or relation alias and an imported source leave them
# K1's. A relation alias leaves G8's R12, Q1 and Q2 those of D2 and its Q3
# those of D1; G8's imports I1 and I2 and its unread window leave D2's.
# (G1's X6 and G2's R6, relation aliases that G4 opens, are no longer
# neighbours.)
_NUMERIC_ALIASES = {
    **_pietto_sql_emission.NUMERIC_ALIASES,
    **{"G4_" + shape: body for shape, body in _pietto_sql_emission.G4_ALIASES.items()},
    **{
        "G4S_" + shape: body
        for shape, body in _pietto_sql_emission.G4_SMALLINT_ALIASES.items()
    },
    "G6_R9": _pietto_sql_emission.G6_REFUSALS["R9"]
    .replace("    let r = orders\n    from r\n", "    from orders\n")
    .replace("r.id", "orders.id"),
    "G6_on_def_literal": _pietto_sql_emission.G6_FORMS["O2"],
    "G6_on_relationship_literal": _pietto_sql_emission.G6_FORMS["O2"],
    "G6_on_def_call": _pietto_sql_emission.G6_FORMS["K1"],
    "G6_join_unbound": _pietto_sql_emission.G6_FORMS["K1"],
    "G6_window": _pietto_sql_emission.G6_FORMS["K1"],
    "G6_unread_alias": _pietto_sql_emission.G6_FORMS["K1"],
    "G6_imported": _pietto_sql_emission.G6_FORMS["K1"],
    "G8_R12": _pietto_sql_emission.G8_FORMS["D2"],
    "G8_Q1": _pietto_sql_emission.G8_FORMS["D2"],
    "G8_Q2": _pietto_sql_emission.G8_FORMS["D2"],
    "G8_Q3": _pietto_sql_emission.G8_FORMS["D1"],
    "G8_I1": _pietto_sql_emission.G8_FORMS["D2"],
    "G8_I2": _pietto_sql_emission.G8_FORMS["D2"],
    "G8_window": _pietto_sql_emission.G8_FORMS["D2"],
}


def _numeric_forged_world(shape):
    """The world, keywords and body of a forged numeric shape: a G2 to G5
    neighbour (`G2_` to `G5_` before its name) over grouping_world, a G6 one
    (`G6_`) over join_world (with G6_REFUSAL_WORLDS' keywords), a G8 one
    (`G8_`) over levels_world (with G8_REFUSAL_WORLDS' keywords), a SMALLINT
    read beside G1, G2 or G3 (`G1S_`, `G2K_`) or under G4's organization or
    G5's placeholders (`G4S_`, `G5S_`) over division_world (or
    G4_SMALLINT_WORLDS' world); a forged-only control
    (_NUMERIC_FORGED_CONTROLS) over its own world."""
    if shape in _NUMERIC_FORGED_CONTROLS:
        world, body = _NUMERIC_FORGED_CONTROLS[shape]
        return world, {}, body
    if shape.startswith("G8_"):
        return (
            _pietto_sql_emission.levels_world,
            _pietto_sql_emission.G8_REFUSAL_WORLDS.get(shape[3:], {}),
            _pietto_sql_emission.G8_REFUSALS[shape[3:]],
        )
    if shape.startswith("G6_"):
        return (
            _pietto_sql_emission.join_world,
            _pietto_sql_emission.G6_REFUSAL_WORLDS.get(shape[3:], {}),
            _pietto_sql_emission.G6_REFUSALS[shape[3:]],
        )
    if shape.startswith(("G4_", "G5_")):
        return (
            _pietto_sql_emission.grouping_world,
            _pietto_sql_emission.G4_REFUSAL_WORLDS.get(shape[3:], {})
            if shape.startswith("G4_")
            else {},
            getattr(_pietto_sql_emission, shape[:2] + "_REFUSALS")[shape[3:]],
        )
    if shape.startswith("G2_"):
        return (
            _pietto_sql_emission.grouping_world,
            _pietto_sql_emission.G2_REFUSAL_WORLDS.get(shape[3:], {}),
            _pietto_sql_emission.G2_REFUSALS[shape[3:]],
        )
    if shape.startswith("G3_"):
        return (
            _pietto_sql_emission.grouping_world,
            {},
            _pietto_sql_emission.G3_REFUSALS[shape[3:]],
        )
    if shape.startswith(("G1S_", "G2K_", "G4S_", "G5S_")):
        table = {
            "G1S_": _pietto_sql_emission.G1_SMALLINT_REFUSALS,
            "G2K_": _pietto_sql_emission.G2_S02_KEY_REFUSALS,
            "G4S_": _pietto_sql_emission.G4_SMALLINT_REFUSALS,
            "G5S_": _pietto_sql_emission.G5_SMALLINT_REFUSALS,
        }[shape[:4]]
        name, keywords = _pietto_sql_emission.G4_SMALLINT_WORLDS.get(
            shape[4:] if shape.startswith("G4S_") else "", ("division_world", {})
        )
        return getattr(_pietto_sql_emission, name), keywords, table[shape[4:]][0]
    return (
        _pietto_sql_emission.numeric_world,
        _pietto_sql_emission.G1_REFUSAL_WORLDS.get(shape, {}),
        _pietto_sql_emission.NUMERIC_REFUSALS.get(shape)
        or _pietto_sql_emission.G1_REFUSALS.get(shape)
        or _pietto_sql_emission.NUMERIC_CELLS[shape],
    )


@pytest.mark.parametrize(("shape", "policy"), _NUMERIC_FORGED)
def test_forged_mysql_numeric_cells_fail_every_reader(
    tmp_path, monkeypatch, shape, policy
):
    """An artifact of each refused S01/S02 body, emitted while every MySQL
    Int operation and sum counts as in a cell, with its observation and
    compiled bundle exported under that law, fails plain verification and
    the live template (plan), the pure boundary (document; its _Check, while
    the re-rendering alone takes the records) and compiled replay and its
    template (records) once the law is back; a body whose
    emission verifies itself or that another rule refuses has no artifact.
    A relation alias or a window, read or not, an imported source, an
    upstream declared as a relation `let` block that no cell takes (MC
    G4's R6, R13, X9 and X10 among them), a `def` or relationship call
    or a JOIN with no `let` (MC G6's neighbours), or an imported definition
    or a read qualified by a definition's name in a chain of levels (MC
    G8's R12, Q1 to Q3, I1 and I2) fails the plan's readers
    only: its document and records are the direct read's apart from source
    positions and the source digest, so the pure boundary and compiled
    replay accept them (NUMERIC_ALIASES)."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    world, keywords, body = _numeric_forged_world(shape)
    with monkeypatch.context() as patch:
        _numeric_cells_opened(patch)
        _, outcome = world(tmp_path / "forged", "mysql", body, policy, **keywords)
        artifact = outcome.artifact
        if shape in _NUMERIC_UNFORGEABLE:
            assert artifact is None
            assert {
                blocker["code"]
                for blocker in json.loads(serialize_project_sql_emission(outcome))[
                    "blockers"
                ]
            } == {_NUMERIC_UNFORGEABLE[shape]}
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    summed = shape.startswith(
        (
            "sum_",
            "s02",
            "G1S_",
            "G2_",
            "G2K_",
            "G3_",
            "G4_",
            "G4S_",
            "G5_",
            "G5S_",
            "G6_",
            "G8_",
        )
    ) or (shape in _pietto_sql_emission.G1_REFUSALS)
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    values = tuple(value.value for value in artifact.fixed_values)
    if shape in _NUMERIC_ALIASES:
        _, direct = world(
            tmp_path / "direct",
            "mysql",
            _NUMERIC_ALIASES[shape],
            "preserve_literals",
            **keywords,
        )
        assert direct.artifact is not None
        assert artifact.rendered.sql == direct.artifact.rendered.sql
        assert observed.canonical_bytes is not None
        assert (
            pure.parse_emission_observation(observed.canonical_bytes).status
            is pure.Status.OK
        )
        assert emit_compiled(loaded, values).rendered.sql == artifact.rendered.sql
        return
    if artifact.request.plan.parameters:
        # The pure boundary's closed schema has no header parameter.
        assert observed.status is portable.ObservationStatus.OUTSIDE_SCHEMA
    else:
        assert observed.canonical_bytes is not None
        refused = pure.parse_emission_observation(observed.canonical_bytes)
        assert (refused.status, refused.detail) == (
            pure.Status.INVALID_RELATION,
            # A conditional sum in a chain's lowest sum level fails first.
            "conditional aggregate shape"
            if shape == "G8_cond_bottom"
            else "sum result"
            if summed
            else "target checked evidence",
        )
        # The cell laws are _Check's alone: the re-rendering takes the records.
        assert pure.rendering_refusal(observed.canonical_bytes) is None
    code = "COMPILED_AGGREGATE_ARGUMENT" if summed else "COMPILED_PHYSICAL_DOMAIN"
    for replay in (
        lambda: emit_compiled(loaded, values),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match=f"^{code}$"):
            replay()


def _numeric_loaded(artifact, payload=None):
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled

    built = build_compiled(artifact)
    payload = built.payload if payload is None else payload(built.payload)
    return load_compiled(
        payload,
        expected_pin=wire.content_pin(payload),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )


def _numeric_rewritten(change):
    """A payload rewriter: ``change`` applied to every record, encoded
    again canonically (a forger's bundle, under its own pin)."""

    def rewrite(payload):
        description = wire.decode(payload)
        return wire.encode(
            wire.Description(
                description.compatibility,
                description.producer,
                description.query,
                tuple(
                    (name, tuple(map(change, records)))
                    for name, records in description.members
                ),
            )
        )

    return rewrite


def _numeric_document(doc):
    """An observation document edited by hand, in the canonical first-visit
    preorder from its root: unreached records dropped and every local
    reference renumbered."""
    kinds = {record["ref"][0] for record in doc["records"]}
    fields = {tuple(record["ref"]): record["fields"] for record in doc["records"]}

    def local(value):
        return (
            type(value) is list
            and len(value) == 2
            and type(value[0]) is str
            and value[0] in kinds
            and type(value[1]) is int
        )

    def children(value):
        if local(value):
            return [tuple(value)]
        if type(value) is dict:
            value = list(value.values())
        return (
            [ref for item in value for ref in children(item)]
            if type(value) is list
            else []
        )

    new, counts, order, pending = {}, {}, [], [tuple(doc["root"])]
    while pending:
        ref = pending.pop()
        if ref not in new:
            new[ref] = [ref[0], counts.get(ref[0], 0)]
            counts[ref[0]] = new[ref][1] + 1
            order.append(ref)
            pending.extend(reversed(children(fields[ref])))

    def renamed(value):
        if local(value):
            return new[tuple(value)]
        if type(value) is list:
            return [renamed(item) for item in value]
        if type(value) is dict:
            return {key: renamed(item) for key, item in value.items()}
        return value

    return json.dumps(
        {
            "format": doc["format"],
            "root": new[tuple(doc["root"])],
            "records": [
                {"ref": new[ref], "fields": renamed(fields[ref])} for ref in order
            ],
        },
        ensure_ascii=False,
        separators=(",", ":"),
    ).encode()


@pytest.mark.parametrize("shape", ("shared_operation", "nonnull_operand"))
def test_tampered_mysql_checked_int_cells_fail_compiled_and_pure_readers(
    tmp_path, shape
):
    """A forger who rewrites a native S01 bundle or observation so that the
    `+` of one SELECT item is also the left operand of the comparison of
    another, `(a + b) > b` (records may share an operation; a cell's never
    is: the comparison itself would be admitted), or so that the `+` reads
    the non-null BIGINT field `n` beside a nullable one, gets compiled
    replay, its template and the pure boundary to refuse it; the untouched
    bytes pass."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    second = "t = a > b" if shape == "shared_operation" else "n"
    body = f"query result:\n    from rows\n    select:\n        s = a + b\n        {second}\n"
    _, outcome = _pietto_sql_emission.numeric_world(tmp_path, "mysql", body)
    artifact = outcome.artifact
    assert artifact is not None, outcome.blockers
    assert emit_compiled(_numeric_loaded(artifact), ()).rendered.sql == (
        artifact.rendered.sql
    )
    # The comparison reads the `+` first, or the `+` reads `n` first.
    reader, operand = (
        (wire.Address("operation", 1), wire.Address("operation", 0))
        if shape == "shared_operation"
        else (wire.Address("operation", 0), wire.Address("read", 2))
    )

    def change(record):
        if record.address != reader:
            return record
        values = list(record.values)
        index = wire.FIELDS["operation"].index("operands")
        values[index] = (operand, values[index][1])
        return wire.Record(record.address, tuple(values))

    loaded = _numeric_loaded(artifact, _numeric_rewritten(change))
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
            replay()

    exported = portable.export_emission_observation(artifact, artifact.request)
    assert exported.canonical_bytes is not None
    doc = json.loads(exported.canonical_bytes)
    assert (
        pure.parse_emission_observation(_numeric_document(doc)).status is pure.Status.OK
    )
    fields = {tuple(record["ref"]): record["fields"] for record in doc["records"]}
    if shape == "shared_operation":
        fields["sql_operation", 1]["operands"][0] = ["sql_operation", 0]
    else:
        fields["sql_operation", 0]["operands"][0] = fields["row_value_column", 1][
            "value"
        ]
    # The document's own structure stops it before its cell law: the shared
    # operation's overlay carrier, or the reference's column name.
    refused = pure.parse_emission_observation(_numeric_document(doc))
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "overlay carrier" if shape == "shared_operation" else "column name",
    )


def test_tampered_mysql_sum_cell_argument_fails_compiled_replay(tmp_path):
    """A forger who points a native S02 sum at the SMALLINT field that its
    `min` reads, which no cell sums (MC G1: a BIGINT or INT), gets compiled
    replay and its template to refuse it; the untouched bytes pass."""
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    _, outcome = _pietto_sql_emission.numeric_world(
        tmp_path,
        "mysql",
        "query result:\n    from rows\n    group by k\n    select:\n        k\n"
        "        total = sum(a)\n        lo = min(c)\n",
        smallint=True,
    )
    artifact = outcome.artifact
    assert artifact is not None, outcome.blockers
    assert emit_compiled(_numeric_loaded(artifact), ()).rendered.sql == (
        artifact.rendered.sql
    )
    arguments = wire.FIELDS["aggregate_value"].index("arguments")
    (smallint,) = (
        record.values[arguments]
        for _, records in wire.decode(build_compiled(artifact).payload).members
        for record in records
        if record.address.kind == "aggregate_value" and record.values[0] == "min"
    )

    def change(record):
        if record.address.kind != "aggregate_value" or record.values[0] != "sum":
            return record
        values = list(record.values)
        values[arguments] = smallint
        return wire.Record(record.address, tuple(values))

    loaded = _numeric_loaded(artifact, _numeric_rewritten(change))
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
            replay()


@pytest.mark.parametrize("forgery", ("natural", "renumbered", "shared"))
@pytest.mark.parametrize("other", ("min", "count"))
def test_forged_mysql_let_reads_fail_compiled_replay(
    tmp_path, monkeypatch, forgery, other
):
    """MC G1's `let` law holds in compiled replay whatever the records'
    numbering or sharing: the bundle of a `let` read through a WHERE by a
    sum and by a `min` or `count` (emitted while every MySQL sum counts as
    in a cell) is refused by replay and its template as it stands, with its
    reads renumbered so that the other aggregate's read comes before the
    WHERE row's carry and the sum's after it, and with the other aggregate
    sharing the sum's read while its own reads another port."""
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    def rewrite(payload):
        description = wire.decode(payload)
        found = {record.address: record for record in description.records}
        (let,) = (
            r
            for r in found.values()
            if r.address.kind == "row" and r.get("stage") == "let"
        )
        (where,) = (
            r
            for r in found.values()
            if r.address.kind == "row" and r.get("stage") == "where"
        )
        (carry,) = (
            a
            for a, r in found.items()
            if a.kind == "read" and r.get("port") == let.get("outputs")[-1]
        )
        aggregates = [r for r in found.values() if r.address.kind == "aggregate_value"]
        (summed,) = (r for r in aggregates if r.get("function") == "sum")
        (counted,) = (r for r in aggregates if r.get("function") != "sum")
        (summed_read,), (counted_read,) = (
            summed.get("arguments"),
            counted.get("arguments"),
        )
        swap, edits = {}, {}
        if forgery == "renumbered":
            assert carry.position < summed_read.position < counted_read.position
            slots = (carry, summed_read, counted_read)
            swap = dict(zip((counted_read, carry, summed_read), slots))
        elif forgery == "shared":
            edits = {
                counted.address: {"arguments": (summed_read,)},
                counted_read: {"port": where.get("outputs")[3]},
            }

        def renamed(item):
            if type(item) is tuple:
                return tuple(map(renamed, item))
            return swap.get(item, item) if type(item) is wire.Address else item

        members = []
        for name, records in description.members:
            changed = []
            for record in records:
                values = [renamed(value) for value in record.values]
                for key, value in edits.get(record.address, {}).items():
                    values[wire.FIELDS[record.address.kind].index(key)] = value
                changed.append(
                    wire.Record(swap.get(record.address, record.address), tuple(values))
                )
            reads = [
                index
                for index, record in enumerate(changed)
                if record.address.kind == "read"
            ]
            for index, record in zip(
                reads,
                sorted((changed[i] for i in reads), key=lambda r: r.address.position),
            ):
                changed[index] = record
            members.append((name, tuple(changed)))
        return wire.encode(
            wire.Description(
                description.compatibility,
                description.producer,
                description.query,
                tuple(members),
            )
        )

    with monkeypatch.context() as patch:
        _numeric_cells_opened(patch)
        _, outcome = _pietto_sql_emission.numeric_world(
            tmp_path,
            "mysql",
            "query result:\n    from rows\n    let t = n\n    where id > 3\n"
            "    group by k\n    select:\n        k\n        s = sum(t)\n"
            "        m = %s(t)\n" % other,
        )
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        loaded = _numeric_loaded(artifact, rewrite)
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
            replay()


# The compiled readers that derive MySQL cells from the records, in replay
# order: semantics, its independent verifier, the lowering's S02 argument
# law and the compiled emission verifier's.
_COMPILED_CELL_LAYERS = (
    "derive_compiled_semantics",
    "verify_compiled_semantics",
    "build_compiled_stage",
    "_verify_compiled_emission",
)


@pytest.mark.parametrize(
    ("shape", "layer", "error", "message"),
    (
        (
            "in_where",
            "verify_compiled_semantics",
            ValueError,
            "integer result outside its physical range",
        ),
        (
            "abs_in_where",
            "verify_compiled_semantics",
            wire.CompiledError,
            "COMPILED_SEMANTIC_DOMAIN",
        ),
        (
            "sum_having_outputs",
            "verify_compiled_semantics",
            wire.CompiledError,
            "COMPILED_SEMANTIC_AGGREGATE_ARGUMENT",
        ),
        (
            "sum_having_outputs",
            "build_compiled_stage",
            wire.CompiledError,
            "COMPILED_AGGREGATE_ARGUMENT",
        ),
        (
            "sum_having_outputs",
            "_verify_compiled_emission",
            wire.CompiledError,
            "COMPILED_EMISSION_AGGREGATE_ARGUMENT",
        ),
    ),
)
def test_each_compiled_layer_refuses_cells_its_predecessors_forged(
    tmp_path, monkeypatch, shape, layer, error, message
):
    """A forged bundle of a refused body replays while the layers before
    ``layer`` count every operation and aggregate value as in a cell: the
    layer itself, deriving the cells from the records again, refuses it."""
    import sys

    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_lowering import emit_compiled

    with monkeypatch.context() as patch:
        _numeric_cells_opened(patch)
        _, outcome = _pietto_sql_emission.numeric_world(
            tmp_path, "mysql", _pietto_sql_emission.NUMERIC_REFUSALS[shape]
        )
        assert outcome.artifact is not None, outcome.blockers
        loaded = _numeric_loaded(outcome.artifact)
    exact = rows.mysql_compiled_cells
    opened = _COMPILED_CELL_LAYERS[: _COMPILED_CELL_LAYERS.index(layer)]

    def cells(records, entry):
        if sys._getframe(1).f_code.co_name not in opened:
            return exact(records, entry)
        return (
            frozenset(a for a in records if a.kind == "operation"),
            frozenset(a for a in records if a.kind == "aggregate_value"),
            frozenset(),
            frozenset(),
            frozenset(),
        )

    monkeypatch.setattr(rows, "mysql_compiled_cells", cells)
    with pytest.raises(error, match=f"^{message}$"):
        emit_compiled(loaded, ())


def test_mysql_sum_cells_are_derived_once_per_compiled_replay(tmp_path, monkeypatch):
    """Compiled replay derives the S02 cells from the records a fixed number
    of times, however many sums the cell's aggregate holds (P76-PERF-2)."""
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_lowering import emit_compiled

    counts = []
    for count in (1, 40):
        sums = "".join(f"        x{index} = sum(a)\n" for index in range(count))
        body = "query result:\n    from rows\n    group by k\n    select:\n        k\n"
        _, outcome = _pietto_sql_emission.numeric_world(
            tmp_path / str(count), "mysql", body + sums
        )
        assert outcome.artifact is not None, outcome.blockers
        loaded = _numeric_loaded(outcome.artifact)
        calls = []
        with monkeypatch.context() as patch:
            original = rows.mysql_compiled_cells
            patch.setattr(
                rows,
                "mysql_compiled_cells",
                lambda records, entry: calls.append(entry) or original(records, entry),
            )
            emit_compiled(loaded, ())
        counts.append(len(calls))
    assert counts[0] == counts[1] > 0


def _loaded(artifact):
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled

    built = build_compiled(artifact)
    return load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )


class _CountedRecords:
    """Compiled records that count each lookup and each item they yield."""

    def __init__(self, records):
        self.records, self.count = records, 0

    def __getitem__(self, address):
        self.count += 1
        return self.records[address]

    def items(self):
        for item in self.records.items():
            self.count += 1
            yield item

    def get(self, address, default=None):
        self.count += 1
        return self.records.get(address, default)


class _CountedExpressions(tuple):
    """Plan expressions that count each item an iteration of them yields."""

    yielded = 0

    def __iter__(self):
        for item in super().__iter__():
            self.yielded += 1
            yield item


class _CountedPlan:
    """A plan whose expressions are _CountedExpressions; every other
    attribute is the plan's."""

    def __init__(self, plan):
        self.plan, self.expressions = plan, _CountedExpressions(plan.expressions)

    def __getattr__(self, name):
        return getattr(self.plan, name)


class _CountedDocument:
    """A pure observation document that counts each lookup, each reference
    ``all`` returns and each record of a pass over ``records``."""

    def __init__(self, doc):
        self.doc, self.count = doc, 0

    @property
    def records(self):
        self.count += len(self.doc.records)
        return self.doc.records

    def __getitem__(self, ref):
        self.count += 1
        return self.doc[ref]

    def all(self, kind):
        found = self.doc.all(kind)
        self.count += len(found)
        return found


def _chained_lets(m):
    """m chained row lets renaming `text`, and m * m cells reading the last."""
    lets = "".join(
        f"    let a{i} = {'text' if i == 0 else f'a{i - 1}'}\n" for i in range(m)
    )
    items = "".join(f'        p{i} = lpad(a{m - 1}, 5, "0")\n' for i in range(m * m))
    return "table result:\n    from words\n" + lets + "    select:\n" + items


def _beside_a_capture(m):
    """One capture read and m * m cells beside it."""
    items = "".join(f'        a{i} = lpad(label, 5, "0")\n' for i in range(m * m))
    return (
        "table result:\n    let matched:\n        capture lhs\n        from rhs\n"
        '        where rhs.id == lhs.id and rhs.label == "x"\n'
        "        select:\n            id\n            label\n    from lhs\n"
        "    select:\n        m = scalar matched.label\n" + items
    )


@pytest.mark.parametrize(
    "world,family", (("words", _chained_lets), ("pair", _beside_a_capture))
)
def test_mysql_lpad_and_now_cells_are_derived_in_linear_work(
    tmp_path, monkeypatch, world, family
):
    """Compiled replay derives the cells with one pass over the records and
    the pure boundary with one pass over the document: the lookups per record
    and per node do not grow with the program, chained lets and m * m cells
    beside them or beside a capture read alike. Emission and its verification
    scan a plan's expressions once at most, however many calls ask."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows

    compiled, observed = {}, {}
    derive, place = pure._mysql_scalar_cells, rows.mysql_scalar_place
    plans: dict[int, _CountedPlan] = {}

    def counted_place(plan, expression):
        if id(plan) not in plans:
            plans[id(plan)] = _CountedPlan(plan)
        return place(plans[id(plan)], expression)

    for m in (4, 8, 16):
        plans.clear()
        with monkeypatch.context() as patch:
            patch.setattr(rows, "mysql_scalar_place", counted_place)
            _, outcome = lpad_now_world(tmp_path / f"m{m}", world, "mysql", family(m))
        assert plans
        assert sum(plan.expressions.yielded for plan in plans.values()) <= sum(
            len(plan.expressions) for plan in plans.values()
        )
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        loaded = _loaded(artifact)
        records = _CountedRecords(loaded.records)
        cells = rows.mysql_compiled_scalar_cells(
            records, loaded.records[loaded.description.query]
        )
        assert len(cells) == m * m
        compiled[m] = records.count / len(loaded.records)
        seen = []

        def counted(doc):
            document = _CountedDocument(doc)
            found = derive(document)
            seen.append((document.count / len(doc.records), len(found)))
            return found

        monkeypatch.setattr(pure, "_mysql_scalar_cells", counted)
        export = portable.export_emission_observation(artifact, artifact.request)
        assert export.canonical_bytes is not None
        assert pure.parse_emission_observation(export.canonical_bytes).status is (
            pure.Status.OK
        )
        monkeypatch.setattr(pure, "_mysql_scalar_cells", derive)
        ((observed[m], derived),) = seen
        assert derived == m * m
    for m in (8, 16):
        assert compiled[m] <= min(compiled[4] + 0.1, 1.3)
        assert observed[m] <= min(observed[4] + 0.1, 1.3)


# The refused bodies that another rule still refuses when every MySQL lpad
# and now() counts as in a cell: a width above 256, negative or without a
# bound, grouped and aggregate queries, an ORDER BY that names the item, a
# capturing let body with ORDER BY or LIMIT, and concat.
_LPAD_NOW_UNFORGEABLE = frozenset(
    {
        "width_257",
        "width_16384",
        "width_negative",
        "width_field",
        "width_def_300",
        "grouped_lpad",
        "grouped_now",
        "grouped_having",
        "grouped_without_aggregate",
        "order_names_the_item",
        "capture_body_order_limit",
        "capture_body_limit_only",
        "concat_of_lpad",
        "cells_beside_concat",
        "mixed_multi",
        "having_ungrouped",
        "global_aggregate",
        "global_aggregate_window",
        "grouped_window",
    }
)


def _in_a_cell(law):
    """``law`` with every MySQL lpad and now() it places counted as in a cell."""

    def opened(plan, expression, values):
        cell = law(plan, expression, values)
        if cell is None:
            return None
        if cell[0] == "lpad":
            return ("lpad", "select", ("field", "literal", "literal"))
        return ("now", "select", ())

    return opened


def _assert_every_reader_refuses(artifact, observed, loaded, detail):
    """Plain verification and the live template (plan), the pure boundary
    (document) and compiled replay and template (records) refuse a forged
    artifact, its observation and its loaded bundle."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    if artifact.request.plan.parameters:
        # The pure boundary's closed schema has no header parameter.
        assert observed.status is portable.ObservationStatus.OUTSIDE_SCHEMA
    else:
        assert observed.canonical_bytes is not None
        refused = pure.parse_emission_observation(observed.canonical_bytes)
        assert (refused.status, refused.detail) == (
            pure.Status.INVALID_RELATION,
            detail,
        )
    values = tuple(value.value for value in artifact.fixed_values)
    for replay in (
        lambda: emit_compiled(loaded, values),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
            replay()


@pytest.mark.parametrize("shape", LPAD_NOW_REFUSALS)
def test_forged_mysql_lpad_and_now_outside_their_cells_fail_every_reader(
    tmp_path, monkeypatch, shape
):
    """An artifact of each refused body, emitted while every MySQL lpad and
    now() counts as in a cell, with its observation and compiled bundle
    exported under that law, fails each reader that derives the cells from
    its own record once the law is back; a body that another rule refuses
    has no artifact to forge. The pure boundary refuses the observation from
    its SQL alone too: with every call in a cell by its records, the
    rendered SQL is outside the cells, or another rule refuses it first."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows

    world, policy, body = LPAD_NOW_REFUSALS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_scalar_cell", _in_a_cell(rows.mysql_scalar_cell))
        _, outcome = lpad_now_world(tmp_path, world, "mysql", body, policy)
        artifact = outcome.artifact
        if shape in _LPAD_NOW_UNFORGEABLE:
            assert artifact is None and outcome.blockers
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _loaded(artifact)
    _assert_every_reader_refuses(artifact, observed, loaded, "mysql scalar cell")
    if observed.canonical_bytes is None:
        return
    monkeypatch.setattr(
        pure,
        "_mysql_scalar_cells",
        lambda doc: dict.fromkeys(
            (
                ref
                for ref in doc.all("sql_operation")
                if doc[ref]["operator"] in ("lpad", "now")
            ),
            ("now", "select", ()),
        ),
    )
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        _REFUSED_BEFORE_THE_SQL.get(shape, "mysql scalar cell"),
    )


# The refused bodies whose observation another rule refuses before the
# rendered cells when every call is in a cell by its records.
_REFUSED_BEFORE_THE_SQL = {
    "nested_lpad": "C5 scalar token sequence",
    "text_capture_read": "inline unit",
    "width_conditional": "lpad realization",
}


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize(
    "item",
    (
        'p = lpad(text, 257, "0")',
        'p = lpad(text, 300, "𝄞")',
        'p = lpad(text, 16383, "0")',
        'p = lpad(ntext, 1000, "雪")',
        'p = lpad("ab", 300, "雪")',
    ),
)
def test_forged_mysql_lpad_widths_above_256_fail_every_reader(
    tmp_path, monkeypatch, item, policy
):
    """An artifact emitted in a cell while the MySQL lpad width bound is
    raised, with its observation and compiled bundle exported under that
    bound, fails each reader once the bound is back, the pure boundary
    included: every reader keeps a MySQL width at 256 or below."""
    import _pietto_sql_emission_portable as portable
    from pietto._project import project_sql_emission_rows as rows

    body = f"table result:\n    from words\n    select:\n        id\n        {item}\n"
    with monkeypatch.context() as patch:
        patch.setattr(rows, "MYSQL_PACKET_FLOOR_CHARACTERS", 1 << 20)
        _, outcome = lpad_now_world(tmp_path, "words", "mysql", body, policy)
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _loaded(artifact)
    _assert_every_reader_refuses(artifact, observed, loaded, "lpad realization")


def _reencoded(payload, change):
    """``payload`` with ``change`` applied to every record, canonically
    encoded again: a forger's bundle, which needs its own pin."""
    description = wire.decode(payload)
    members = tuple(
        (name, tuple(map(change, records))) for name, records in description.members
    )
    return wire.encode(
        wire.Description(
            description.compatibility, description.producer, description.query, members
        )
    )


def _with_field(record, name, value):
    values = list(record.values)
    values[wire.FIELDS[record.address.kind].index(name)] = value
    return wire.Record(record.address, tuple(values))


def _renumbered(doc):
    """An observation document edited by hand, put back in the canonical
    first-visit preorder from its root: unreached records dropped and every
    local reference renumbered."""
    kinds = {record["ref"][0] for record in doc["records"]}
    fields = {tuple(record["ref"]): record["fields"] for record in doc["records"]}

    def local(value):
        return (
            type(value) is list
            and len(value) == 2
            and type(value[0]) is str
            and value[0] in kinds
            and type(value[1]) is int
        )

    def children(value):
        if local(value):
            return [tuple(value)]
        if type(value) is dict:
            value = list(value.values())
        if type(value) is not list:
            return []
        return [ref for item in value for ref in children(item)]

    new, counts, order, pending = {}, {}, [], [tuple(doc["root"])]
    while pending:
        ref = pending.pop()
        if ref not in new:
            new[ref] = [ref[0], counts.get(ref[0], 0)]
            counts[ref[0]] = new[ref][1] + 1
            order.append(ref)
            pending.extend(reversed(children(fields[ref])))

    def renamed(value):
        if local(value):
            return new[tuple(value)]
        if type(value) is list:
            return [renamed(item) for item in value]
        if type(value) is dict:
            return {key: renamed(item) for key, item in value.items()}
        return value

    records = [{"ref": new[ref], "fields": renamed(fields[ref])} for ref in order]
    return json.dumps(
        {"format": doc["format"], "root": new[tuple(doc["root"])], "records": records},
        ensure_ascii=False,
        separators=(",", ":"),
    ).encode()


def _assert_bundle_loads_or_refused(built, payload, refused):
    """Compiled replay, its template and the public loader under ``payload``'s
    own pin: all accept it, or all refuse it as outside the physical domain
    (load_bundle as PIE-R1004)."""
    import pietto.execution as execution
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    pin = wire.content_pin(payload)
    loaded = load_compiled(
        payload,
        expected_pin=pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )

    def public():
        return execution.load_bundle(
            payload,
            expected_pin=pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility[-1],
        )

    if not refused:
        emit_compiled(loaded, ())
        prepare_compiled_template(loaded)
        public()
        return
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
            replay()
    with pytest.raises(execution.RequestRejected) as rejected:
        public()
    assert (rejected.value.code, rejected.value.detail) == (
        "PIE-R1004",
        "COMPILED_PHYSICAL_DOMAIN",
    )


def _observation(artifact):
    """The parsed canonical observation document of a native artifact."""
    import _pietto_sql_emission_portable as portable

    assert artifact is not None
    export = portable.export_emission_observation(artifact, artifact.request)
    assert export.canonical_bytes is not None
    return json.loads(export.canonical_bytes)


def _selected(*items):
    return "table result:\n    from rows\n    select:\n        id\n" + "".join(
        f"        {item}\n" for item in items
    )


# A native in-cell body, the operator of a second value of the same row and
# the operator of the cell's operation (or capture read) that the forgery
# makes that value read as its first operand; with one operator twice, the
# forgery makes every reference to the row's last such operation name its
# first instead.
_REUSED = {
    "lpad_twice_in_its_row": (
        "rows",
        _selected('p = lpad(text, 5, "0")', 'q = lpad(text, 5, "0")'),
        ("scalar_call", "lpad"),
        ("scalar_call", "lpad"),
    ),
    "lpad_in_a_comparison": (
        "rows",
        _selected('p = lpad(text, 5, "0")', 'b = text == "x"'),
        ("comparison", "=="),
        ("scalar_call", "lpad"),
    ),
    "lpad_in_lower": (
        "rows",
        _selected('p = lpad(text, 5, "0")', "q = lower(text)"),
        ("scalar_call", "lower"),
        ("scalar_call", "lpad"),
    ),
    "lpad_in_len": (
        "rows",
        _selected('p = lpad(text, 5, "0")', "n = len(text)"),
        ("scalar_call", "len"),
        ("scalar_call", "lpad"),
    ),
    "now_in_a_comparison": (
        "temporal",
        _selected("t = now()", "b = ts > ts"),
        ("comparison", ">"),
        ("scalar_call", "now"),
    ),
    "now_in_hour": (
        "temporal",
        _selected("t = now()", "h = hour(ts)"),
        ("scalar_call", "hour"),
        ("scalar_call", "now"),
    ),
    "now_of_date_of_in_hour": (
        "temporal",
        _selected("d = date_of(now())", "h = hour(ts)"),
        ("scalar_call", "hour"),
        ("scalar_call", "now"),
    ),
    "date_of_in_a_comparison": (
        "temporal",
        _selected("x = date_of(now())", "b = d == d"),
        ("comparison", "=="),
        ("scalar_call", "date_of"),
    ),
    "capture_read_in_a_comparison": (
        "pair",
        LPAD_NOW_PAIRS["s12_capture_context"] + '        b = label == "x"\n',
        ("comparison", "=="),
        ("scalar", "scalar"),
    ),
}


@pytest.mark.parametrize("shape", sorted(_REUSED))
def test_mysql_cell_operations_reused_in_their_row_fail_compiled_and_pure_readers(
    tmp_path, shape
):
    """A forger who rewrites a native in-cell bundle or observation so that
    another value of the same row reads the cell's lpad, now(), date_of or
    capture read as an operand, or is that same operation (records may share an
    operation; a SELECT item never does), gets compiled replay, its
    template, load_bundle and the pure boundary to refuse it; the untouched
    bytes pass. The plan readers never see such a graph: the same nesting
    written in source is in LPAD_NOW_REFUSALS."""
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_compiled_build import build_compiled

    world, body, victim, shared = _REUSED[shape]
    merged = victim == shared
    _, outcome = lpad_now_world(tmp_path, world, "mysql", body)
    artifact = outcome.artifact
    assert outcome.status == "VERIFIED", outcome.blockers
    built = build_compiled(artifact)
    operations = [
        record
        for record in wire.decode(built.payload).records
        if record.address.kind == "operation"
    ]
    target = [r.address for r in operations if r.get("operator") == shared]
    target = target[0 if merged else -1]
    reader = [r.address for r in operations if r.get("operator") == victim][-1]

    def renamed(value: Any) -> Any:
        if type(value) is tuple:
            return tuple(map(renamed, value))
        return target if value == reader else value

    def reuse(record):
        if merged and record.address != reader:
            return wire.Record(record.address, renamed(record.values))
        if merged or record.address != reader:
            return record
        return _with_field(record, "operands", (target, *record.get("operands")[1:]))

    _assert_bundle_loads_or_refused(built, built.payload, False)
    _assert_bundle_loads_or_refused(built, _reencoded(built.payload, reuse), True)

    def operator(record):
        kind, fields = record["ref"][0], record["fields"]
        if kind == "sql_block_read":
            return ("scalar", fields["kind"])
        return (fields["kind"], fields["operator"]) if kind == "sql_operation" else None

    doc = _observation(artifact)
    assert pure.parse_emission_observation(_renumbered(doc)).status is pure.Status.OK
    found = [r["ref"] for r in doc["records"] if operator(r) == shared]
    found = found[0 if merged else -1]
    (*_, last) = (r for r in doc["records"] if operator(r) == victim)

    def named(value):
        if value == last["ref"]:
            return found
        if type(value) is dict:
            return {key: named(item) for key, item in value.items()}
        return list(map(named, value)) if type(value) is list else value

    if merged:
        doc["records"] = [named(r) for r in doc["records"] if r is not last]
    else:
        last["fields"]["operands"][0] = found
    refused = pure.parse_emission_observation(_renumbered(doc))
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "mysql scalar cell",
    )


def test_a_negative_mysql_lpad_width_literal_fails_compiled_and_pure_readers(
    tmp_path,
):
    """Source cannot write a negative Int literal (`-1` is a sign operation,
    outside every cell), but a forger can write -1 into the width literal of
    an in-cell bundle or observation: compiled replay, its template,
    load_bundle and the pure boundary refuse it, as every reader keeps a
    MySQL width from 0 to 256."""
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_compiled_build import build_compiled

    _, outcome = lpad_now_world(
        tmp_path, "rows", "mysql", _selected('p = lpad(text, 256, "0")')
    )
    artifact = outcome.artifact
    assert outcome.status == "VERIFIED", outcome.blockers
    built = build_compiled(artifact)

    def negative(record):
        if record.address.kind == "literal" and record.get("value") == wire.Scalar(
            "Int", 256
        ):
            return _with_field(record, "value", wire.Scalar("Int", -1))
        return record

    payload = _reencoded(built.payload, negative)
    assert payload != built.payload
    _assert_bundle_loads_or_refused(built, payload, True)
    doc = _observation(artifact)
    (literal,) = (
        r["fields"]["value"]
        for r in doc["records"]
        if r["ref"][0] == "sql_literal" and r["fields"]["value"]["tag"] == "Int"
    )
    literal["value"] = "-1"
    refused = pure.parse_emission_observation(_renumbered(doc))
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "lpad realization",
    )


def _stage_labelled(doc, labels):
    """``doc`` with each row body's block kind renamed by ``labels``."""
    edited = json.loads(json.dumps(doc))
    for record in edited["records"]:
        fields = record["fields"]
        if record["ref"][0] == "row_body" and fields["block_kind"] in labels:
            fields["block_kind"] = labels[fields["block_kind"]]
    return _renumbered(edited)


@pytest.mark.parametrize("shape", ("qualify_lpad_field", "qualify_now"))
def test_a_forged_mysql_qualify_relabelled_where_fails_every_reader(
    tmp_path, monkeypatch, shape
):
    """A QUALIFY body forged past the cell law and then relabelled to read as
    a WHERE fails every reader: the plan readers refuse the artifact;
    load_compiled and load_bundle refuse the bundle whose qualify row says
    where (COMPILED_ROW_SHAPE), as only a window feeds a qualify, so no
    compiled replay or template reads it; and the pure boundary refuses the
    observation whose qualify body says where, alone (out of order) or with
    its window body saying let (in order by label, not by structure).
    Nulling the window body's stage field too is refused as a body whose
    window columns name no window stage, and the cell law alone still sees
    those columns as a window under the WHERE."""
    import pietto.execution as execution
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled

    derive, docs = pure._mysql_scalar_cells, []
    monkeypatch.setattr(
        pure, "_mysql_scalar_cells", lambda d: docs.append(d) or derive(d)
    )
    world, policy, body = LPAD_NOW_REFUSALS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_scalar_cell", _in_a_cell(rows.mysql_scalar_cell))
        _, outcome = lpad_now_world(tmp_path, world, "mysql", body, policy)
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        built = build_compiled(artifact)
        loaded = _loaded(artifact)
    _assert_every_reader_refuses(artifact, observed, loaded, "mysql scalar cell")

    def where(record):
        if record.address.kind == "row" and record.get("stage") == "qualify":
            return _with_field(record, "stage", "where")
        return record

    payload = _reencoded(built.payload, where)
    assert payload != built.payload
    with pytest.raises(wire.CompiledError, match="^COMPILED_ROW_SHAPE$"):
        load_compiled(
            payload,
            expected_pin=wire.content_pin(payload),
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
    with pytest.raises(execution.RequestRejected) as rejected:
        execution.load_bundle(
            payload,
            expected_pin=wire.content_pin(payload),
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility[-1],
        )
    assert rejected.value.detail == "COMPILED_ROW_SHAPE"
    assert observed.canonical_bytes is not None
    doc = json.loads(observed.canonical_bytes)
    relabelled = {"qualify": "where", "window": "let"}
    for labels in ({"qualify": "where"}, relabelled):
        refused = pure.parse_emission_observation(_stage_labelled(doc, labels))
        assert (refused.status, refused.detail) == (
            pure.Status.INVALID_RELATION,
            "mysql scalar cell",
        )
    labelled = docs[-1]
    (window,) = (
        ref for ref in labelled.all("row_body") if labelled[ref]["window"] is not None
    )
    for record in doc["records"]:
        if record["ref"][0] == "row_body" and record["fields"]["window"] is not None:
            record["fields"]["window"] = None
    refused = pure.parse_emission_observation(_stage_labelled(doc, relabelled))
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "stage columns",
    )
    nulled = pure.Record(window, {**labelled[window], "window": None})
    assert derive(pure._Doc({**labelled.records, window: nulled})) == {}


# PL.49: conditions of the MySQL compiled scalar cell law that only the build
# keeps true, each with a bundle (LPAD_NOW_PAIRS form, or LPAD_NOW_REFUSALS
# body forged with the scalar law open) and one record edit that loads under
# its own pin and that only that condition refuses.
_COMPILED_CELL_EDITS = {
    "terminal_owned_by_its_source": ("pair", "s12_lpad_field"),
    "slot_without_native_use": ("forged", "bind_safe_context"),
    "operand_through_another_owner": ("pair", "s12_capture_context"),
    "date_of_an_lpad": ("pair", "s12_context"),
    "upstream_owned_by_the_query": ("forged", "capture_reads_an_upstream"),
}


def _compiled_cell_edit(name, records, entry):
    """The edited records and the value the edit is about."""

    def kind(record, *operator):
        return record.address.kind == "operation" and (
            record.get("operator") == ("scalar_call", *operator)
        )

    edited = dict(records)
    if name == "terminal_owned_by_its_source":
        (source,) = (
            r
            for r in records.values()
            if r.address.kind == "declaration" and r.get("kind") == "source"
        )
        terminal = records[entry.get("terminal")]
        edited[terminal.address] = _with_field(terminal, "owner", source.address)
        return edited, terminal.address
    if name == "slot_without_native_use":
        native = max(
            (a for a in records if a.kind == "native_use"), key=lambda a: a.position
        )
        del edited[native]
        return edited, native
    if name == "operand_through_another_owner":
        (lpad,) = (r for r in records.values() if kind(r, "lpad"))
        port = records[records[lpad.get("operands")[0]].get("port")]
        other = min(
            (
                r
                for r in records.values()
                if r.address.kind == "read"
                and records[r.get("port")].get("owner").kind == "row"
                and records[r.get("port")].get("logical")[0] == "Text"
            ),
            key=lambda r: r.address.position,
        )
        assert records[other.get("port")].get("owner") != port.get("owner")
        operands = (other.address, *lpad.get("operands")[1:])
        edited[lpad.address] = _with_field(lpad, "operands", operands)
        return edited, lpad.address
    if name == "date_of_an_lpad":
        (date_of,) = (r for r in records.values() if kind(r, "date_of"))
        now = records[date_of.get("operands")[0]]
        first = min(
            (r for r in records.values() if kind(r, "lpad")),
            key=lambda r: r.address.position,
        )
        for field in ("operator", "operands", "logical"):
            now = _with_field(now, field, first.get(field))
        edited[now.address] = now
        return edited, now.address
    (upstream,) = (
        r
        for r in records.values()
        if r.address.kind == "declaration" and r.get("label") == "base"
    )
    (row,) = (
        r
        for r in records.values()
        if r.address.kind == "row" and r.get("owner") == upstream.address
    )
    edited[row.address] = _with_field(row, "owner", entry.get("declaration"))
    return edited, row.address


@pytest.mark.parametrize("name", _COMPILED_CELL_EDITS)
def test_mysql_compiled_cell_law_conditions_hold_on_edited_records(
    tmp_path, monkeypatch, name
):
    """A forger's MySQL bundle, edited so that the terminal row belongs to its
    source, a bind-safe slot loses its native marker, an lpad reads its text
    through another row's port, the now() under date_of becomes an lpad, or an
    upstream row claims the selected query, loads under its own pin; the
    compiled scalar law given those records opens no cell for the edited
    value, and compiled replay, its template and load_bundle refuse it."""
    import pietto.execution as execution
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    source, form = _COMPILED_CELL_EDITS[name]
    with monkeypatch.context() as patch:
        if source == "forged":
            world, policy, body = LPAD_NOW_REFUSALS[form]
            patch.setattr(rows, "mysql_scalar_cell", _in_a_cell(rows.mysql_scalar_cell))
        else:
            world = "pair" if form == "s12_capture_context" else "words"
            policy, body = "preserve_literals", LPAD_NOW_PAIRS[form]
        _, outcome = lpad_now_world(tmp_path, world, "mysql", body, policy)
        assert outcome.artifact is not None, outcome.blockers
        built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    records, query = dict(loaded.records), loaded.description.query
    entry = records[query]
    edited, at = _compiled_cell_edit(name, records, entry)
    cells = rows.mysql_compiled_scalar_cells(edited, edited[query])
    if name == "operand_through_another_owner":
        assert rows.mysql_compiled_scalar_cells(records, entry)[at][2][0] == "field"
        assert cells[at][2][0] == "other"
    elif name == "date_of_an_lpad":
        assert at in rows.mysql_compiled_scalar_cells(records, entry)
        assert at not in cells
    else:
        assert cells == {}
    description = wire.decode(built.payload)
    payload = wire.encode(
        wire.Description(
            description.compatibility,
            description.producer,
            description.query,
            tuple(
                (member, tuple(edited[r.address] for r in kept if r.address in edited))
                for member, kept in description.members
            ),
        )
    )
    pin = wire.content_pin(payload)
    forged = load_compiled(
        payload,
        expected_pin=pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    emitted = "COMPILED_BINDING_SLOTS" if name == "slot_without_native_use" else None
    with pytest.raises(
        wire.CompiledError, match=f"^{emitted or 'COMPILED_PHYSICAL_DOMAIN'}$"
    ):
        emit_compiled(forged, ())
    with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        prepare_compiled_template(forged)
    with pytest.raises(execution.RequestRejected) as rejected:
        execution.load_bundle(
            payload,
            expected_pin=pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility[-1],
        )
    assert (rejected.value.code, rejected.value.detail) == (
        "PIE-R1004",
        "COMPILED_PHYSICAL_DOMAIN",
    )


@pytest.mark.parametrize(
    "form",
    (
        "s12_lpad_field",
        "s12_lpad_literal",
        "s12_now",
        "s12_context",
        "s12_capture_context",
    ),
)
def test_mysql_lpad_and_now_cells_agree_across_readers(tmp_path, monkeypatch, form):
    """Emission (from the plan), compiled replay (from the records) and the
    pure boundary (from the document) derive the same open cells."""
    import _pietto_sql_emission as probe
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows

    law, derive = rows.mysql_scalar_cell, pure._mysql_scalar_cells
    emitted, observed = {}, []

    def recorded(plan, expression, values):
        cell = law(plan, expression, values)
        if cell is not None:
            # Emission realizes a call more than once; count it once.
            emitted[id(expression.expression)] = cell
        return cell

    world = "pair" if form == "s12_capture_context" else "words"
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_scalar_cell", recorded)
        _, outcome = lpad_now_world(
            tmp_path, world, "mysql", probe.LPAD_NOW_PAIRS[form]
        )
    artifact = outcome.artifact
    assert artifact is not None, outcome.blockers
    loaded = _loaded(artifact)
    replayed = rows.mysql_compiled_scalar_cells(
        loaded.records, loaded.records[loaded.description.query]
    )

    def spied(doc):
        found = derive(doc)
        observed.extend(found.values())
        return found

    with monkeypatch.context() as patch:
        patch.setattr(pure, "_mysql_scalar_cells", spied)
        export = portable.export_emission_observation(artifact, artifact.request)
        assert export.canonical_bytes is not None
        assert pure.parse_emission_observation(export.canonical_bytes).status is (
            pure.Status.OK
        )
    assert sorted(emitted.values()) == sorted(replayed.values()) == sorted(observed)
    assert set(emitted.values()) <= rows.MYSQL_SCALAR_CELLS


def test_compiled_replay_counts_the_rendered_parameter_markers(tmp_path, monkeypatch):
    """A PostgreSQL `lpad` whose repeated text operand renders a capture
    read's bind-safe markers, forged past the live parameter law, loads; its
    compiled replay and template refuse it (six markers, two uses). MySQL
    refuses the same forgery earlier, outside the lpad cells."""
    import builtins

    import _pietto_sql_emission as probe
    from pietto._project import project_sql_emission as emission
    from pietto._project import project_sql_emission_inspection as inspection
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    body = (
        "table result:\n    let matched:\n        capture lhs\n        from rhs\n"
        '        where rhs.id == lhs.id and rhs.label == "x" and rhs.id > 7\n'
        "        select:\n            id\n            label\n    from lhs\n"
        '    select:\n        p = lpad(scalar matched.label, 4, "雪")\n'
    )
    law = rows.mysql_scalar_cell

    def opened(plan, expression, values):
        cell = law(plan, expression, values)
        return (
            None
            if cell is None
            else ("lpad", "select", ("field", "literal", "literal"))
        )

    for target, refusal in (
        ("postgres", "COMPILED_EMISSION_PARAMETER_INVENTORY"),
        ("mysql", "COMPILED_PHYSICAL_DOMAIN"),
    ):
        item = probe.labelled_join_witness(target, body, policy="bind_safe_literals")
        with monkeypatch.context() as patch:
            patch.setattr(verification, "verify_row_parameters", lambda artifact: True)
            patch.setattr(emission, "_public_document", lambda outcome: {})
            patch.setattr(
                inspection,
                "zip",
                lambda *args, strict=False: builtins.zip(*args),
                raising=False,
            )
            patch.setattr(rows, "mysql_scalar_cell", opened)
            _, outcome = probe.build_case(
                tmp_path / target,
                item["source"],
                item["contract"],
                "bind_safe_literals",
            )
            artifact = outcome.artifact
            assert artifact is not None
            assert (
                sum(event.kind == "parameter" for event in artifact.rendered.events),
                len(artifact.parameter_uses),
            ) == (6, 2)
            loaded = _loaded(artifact)
        values = tuple(value.value for value in artifact.fixed_values)
        for replay in (
            lambda: emit_compiled(loaded, values),
            lambda: prepare_compiled_template(loaded),
        ):
            with pytest.raises(wire.CompiledError, match=f"^{refusal}$"):
                replay()


# The refused bodies that another rule still refuses when the plan law admits
# every MySQL typed read, or that declare a UUID, which has no MySQL carrier:
# no artifact exists to forge.
_TYPED_UNFORGEABLE = frozenset(
    {"in_list", "coalesce", "add_months", "decimal_conflict", "decimal_arithmetic"}
    | {shape for shape in MYSQL_TYPED_REFUSED if shape.startswith("uuid_")}
)


@pytest.mark.parametrize("shape", sorted(MYSQL_TYPED_REFUSED))
def test_forged_mysql_typed_reads_outside_their_cells_fail_every_reader(
    tmp_path, monkeypatch, shape
):
    """An artifact of each refused body, emitted while the plan law admits
    every MySQL typed read, with its observation and compiled bundle, fails
    plain verification and the live template (plan), the pure boundary
    (document) and compiled replay and its template (records) once the law is
    back."""
    import _pietto_sql_emission_portable as portable
    from pietto._project import project_sql_emission_rows as rows

    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_typed_cells", lambda plan: True)
        _, outcome = typed_case(tmp_path, "mysql", MYSQL_TYPED_REFUSED[shape])
        artifact = outcome.artifact
        if shape in _TYPED_UNFORGEABLE:
            assert artifact is None and outcome.blockers
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _loaded(artifact)
    _assert_every_reader_refuses(artifact, observed, loaded, None)


@pytest.mark.parametrize(
    "shape", sorted(s for s in MYSQL_TYPED_REFUSED if s.startswith("uuid_"))
)
def test_a_forged_mysql_uuid_parameter_fails_every_reader(tmp_path, monkeypatch, shape):
    """S09 withdrew MySQL's UUID parameter carrier (D77.07). An artifact of
    each former UUID cell, and of a UUID declaration never read, emitted
    while the carrier is back and the plan law admits every MySQL typed
    read, with its compiled bundle, fails plain verification and the live
    template (plan) and compiled loading and load_bundle (records) once the
    carrier is gone. The pure boundary (document) refuses it as outside its
    schema even while the carrier is back, since it admits no header
    parameter."""
    import pietto.execution as execution
    from pietto._project import project_sql_emission_parameters as parameters
    from pietto._project import project_sql_emission_rows as rows
    import _pietto_sql_emission_portable as portable
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    with monkeypatch.context() as patch:
        patch.setitem(parameters.HEADER_PHYSICAL["mysql"], "UUID", "my_uuid_bytes")
        patch.setitem(parameters.HEADER_SQL_TYPES, "my_uuid_bytes", "BINARY(16)")
        patch.setattr(rows, "mysql_typed_cells", lambda plan: True)
        _, outcome = typed_case(tmp_path, "mysql", MYSQL_TYPED_REFUSED[shape])
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        built = build_compiled(artifact)
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    assert observed.status is portable.ObservationStatus.OUTSIDE_SCHEMA
    with pytest.raises(wire.CompiledError, match="^COMPILED_PARAMETER$"):
        load_compiled(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
    with pytest.raises(execution.RequestRejected) as rejected:
        execution.load_bundle(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility[-1],
        )
    # Verification refuses the bytes at load (BUNDLE_NOT_ACCEPTED).
    assert (rejected.value.code, rejected.value.detail) == (
        "PIE-R1008",
        "COMPILED_PARAMETER",
    )


def _swapped_comparison(record):
    if (
        record.address.kind == "operation"
        and record.get("operator")[0] == "comparison"
        and record.get("operands")[1].kind == "parameter_read"
    ):
        left, right = record.get("operands")
        return _with_field(record, "operands", (right, left))
    return record


def _claimed(kind, name, value):
    def change(record):
        if record.address.kind == kind:
            return _with_field(record, name, value)
        return record

    return change


@pytest.mark.parametrize(
    "change,detail",
    (
        (_swapped_comparison, "COMPILED_PHYSICAL_DOMAIN"),
        (_claimed("parameter", "tag", "Timestamp"), "COMPILED_PHYSICAL_DOMAIN"),
        (_claimed("native_use", "physical", "my_datetime"), "COMPILED_PLAN_USES"),
    ),
    ids=("parameter_left", "parameter_tag", "native_carrier"),
)
def test_a_tampered_mysql_typed_bundle_fails_replay_and_load_bundle(
    tmp_path, change, detail
):
    """A forger's bundle of `d == day or d == day` whose comparisons read the
    parameter on the left, whose Date parameter claims Timestamp, or whose
    native uses claim the Timestamp carrier, under its own pin, fails
    compiled replay, its template and load_bundle; the untouched bundle
    loads."""
    import pietto.execution as execution
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    _, outcome = typed_case(tmp_path, "mysql", MYSQL_TYPED_OPEN["twice"])
    built = build_compiled(outcome.artifact)
    _assert_bundle_loads_or_refused(built, built.payload, False)
    payload = _reencoded(built.payload, change)
    pin = wire.content_pin(payload)
    loaded = load_compiled(
        payload,
        expected_pin=pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match=f"^{detail}$"):
            replay()
    with pytest.raises(execution.RequestRejected) as rejected:
        execution.load_bundle(
            payload,
            expected_pin=pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility[-1],
        )
    assert (rejected.value.code, rejected.value.detail) == ("PIE-R1004", detail)


class _IndexedExpressions(_CountedExpressions):
    """_CountedExpressions that also count each item read by its index."""

    def __getitem__(self, index):
        self.yielded += 1
        return super().__getitem__(index)


def _typed_chain(k):
    """k comparisons of one Date parameter chained by `and`, and k SELECT
    items reading it."""
    where = " and ".join(["d == day"] * k)
    items = "".join(f"        a{i} = day\n" for i in range(k))
    return (
        f"query result(day: Date):\n    from rows\n    where {where}\n"
        f"    select:\n        id\n{items}"
    )


def test_mysql_typed_cells_are_derived_in_linear_work(tmp_path, monkeypatch):
    """PERF-2 (S09): the plan law reads each plan expression a bounded number
    of times and compiled replay looks each record up a bounded number of
    times, however long the `and` chain above the comparisons; emission and
    its verification ask the plan law as often for 32 reads as for 4."""
    from pietto._project import project_sql_emission_rows as rows

    law, seen = rows.mysql_typed_cells, []

    def counted(plan):
        wrapped = _CountedPlan(plan)
        wrapped.expressions = _IndexedExpressions(plan.expressions)
        found = law(wrapped)
        seen.append((wrapped.expressions.yielded / len(plan.expressions), found))
        return found

    calls, reads, compiled = {}, {}, {}
    for k in (4, 8, 16, 32):
        seen.clear()
        with monkeypatch.context() as patch:
            patch.setattr(rows, "mysql_typed_cells", counted)
            _, outcome = typed_case(tmp_path / f"k{k}", "mysql", _typed_chain(k))
        assert outcome.status == "VERIFIED", outcome.blockers
        assert seen and all(found for _, found in seen)
        calls[k], reads[k] = len(seen), max(ratio for ratio, _ in seen)
        loaded = _loaded(outcome.artifact)
        records = _CountedRecords(loaded.records)
        assert rows.mysql_compiled_typed_cells(
            records, loaded.records[loaded.description.query]
        )
        compiled[k] = records.count / len(loaded.records)
    assert calls[32] == calls[4]
    # Linear work: the share of reads among records grows with k, so the
    # ratio rises toward a constant; a quadratic climb would double it.
    for k in (8, 16, 32):
        assert reads[k] <= min(reads[k // 2] + 0.15, 3)
        assert compiled[k] <= min(compiled[k // 2] + 0.15, 3)


# Phase77 S03: MySQL conditional, JOIN and two-level sums in their forms.
# Refused shapes that no artifact holds even with the form law open: a
# composed aggregate. The guarded SUM's carrier law takes an INT argument
# since MC G1, so only the form law refuses one.
_S03_UNFORGEABLE = {
    "c1_beside_composed": "PIE-B1003",
}


@pytest.mark.parametrize("shape", sorted(_pietto_sql_emission.S03_REFUSALS))
def test_forged_mysql_s03_sums_fail_every_reader(tmp_path, monkeypatch, shape):
    """An artifact of each refused S03 shape, emitted while every MySQL
    statement counts as a paired form, with its observation and compiled
    bundle exported under that law, fails plain verification and the live
    template (plan), the pure boundary (document) and compiled replay and
    its template (records) once the law is back. (S03's relation alias and
    imported source, which fail the plan's readers only, are MC s03n's
    spellings now; its Z13 and Z14 keep that class.)"""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    with monkeypatch.context() as patch:
        patch.setattr(
            rows, "mysql_s03_statement", lambda request: request.family == "mysql"
        )
        _, outcome = _pietto_sql_emission.s03_world(
            tmp_path / "forged", "mysql", _pietto_sql_emission.S03_REFUSALS[shape]
        )
        artifact = outcome.artifact
        if shape in _S03_UNFORGEABLE:
            assert artifact is None
            assert {
                blocker["code"]
                for blocker in json.loads(serialize_project_sql_emission(outcome))[
                    "blockers"
                ]
            } == {_S03_UNFORGEABLE[shape]}
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    assert observed.canonical_bytes is not None
    parsed = pure.parse_emission_observation(observed.canonical_bytes)
    assert parsed.status is pure.Status.INVALID_RELATION
    assert parsed.detail in {"sum result", "conditional aggregate shape"}
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
            replay()


def _s03_record_edit(kind, name, change):
    """A record rewriter: ``change(value, record)`` of field ``name`` of each
    record of ``kind``, or the record kept when it returns None."""

    def edit(record):
        if record.address.kind != kind:
            return record
        values = list(record.values)
        index = wire.FIELDS[kind].index(name)
        changed = change(values[index], record)
        if changed is None:
            return record
        values[index] = changed
        return wire.Record(record.address, tuple(values))

    return edit


def _s03_document_edit(kind, name, change):
    def edit(doc):
        for record in doc["records"]:
            if record["ref"][0] == kind:
                changed = change(record["fields"][name], record["fields"])
                if changed is not None:
                    record["fields"][name] = changed
        return doc

    return edit


# Per tamper: the form's body, its records' and its document's edit, and the
# pure boundary's detail.
# A LEFT J1 and J2 with its ON operands reversed are MC G6's cells
# (G6_S03_CELLS), so the JOIN tampers make a FULL J1 and a `>=` in J2's ON.
_S03_TAMPERS = {
    "join_kind": (
        _pietto_sql_emission.S03_FORMS["J1"],
        _s03_record_edit("join", "kind", lambda value, record: "full"),
        _s03_document_edit("join_body", "join_kind", lambda value, fields: "full"),
        "sum result",
    ),
    "on_operator": (
        _pietto_sql_emission.S03_FORMS["J2"],
        _s03_record_edit(
            "operation",
            "operator",
            lambda value, record: (
                ("comparison", ">=") if value == ("comparison", "==") else None
            ),
        ),
        _s03_document_edit(
            "sql_operation",
            "operator",
            lambda value, fields: ">=" if value == "==" else None,
        ),
        "sum result",
    ),
    "test_operator": (
        _pietto_sql_emission.S03_FORMS["C3"],
        _s03_record_edit(
            "operation",
            "operator",
            lambda value, record: (
                ("comparison", ">=") if value == ("comparison", ">") else None
            ),
        ),
        _s03_document_edit(
            "sql_operation",
            "operator",
            lambda value, fields: ">=" if value == ">" else None,
        ),
        "conditional aggregate shape",
    ),
    "null_test_negated": (
        _pietto_sql_emission.S03_FORMS["C2"],
        _s03_record_edit(
            "operation",
            "operator",
            lambda value, record: (
                ("null_test", "is_not_null")
                if value == ("null_test", "is_null")
                else None
            ),
        ),
        _s03_document_edit(
            "sql_operation",
            "operator",
            lambda value, fields: "is not null" if value == "is null" else None,
        ),
        "conditional aggregate shape",
    ),
    # MC G7: a test outside its law, deep in T1's `and` or T5's tree, or a
    # sign other than `-` before T3's literal.
    "g7_test_operator": (
        _pietto_sql_emission.G7_FORMS["T1"],
        _s03_record_edit(
            "operation",
            "operator",
            lambda value, record: (
                ("comparison", ">=") if value == ("comparison", ">") else None
            ),
        ),
        _s03_document_edit(
            "sql_operation",
            "operator",
            lambda value, fields: ">=" if value == ">" else None,
        ),
        "conditional aggregate shape",
    ),
    "g7_null_test_negated": (
        _pietto_sql_emission.G7_FORMS["T5"],
        _s03_record_edit(
            "operation",
            "operator",
            lambda value, record: (
                ("null_test", "is_not_null")
                if value == ("null_test", "is_null")
                else None
            ),
        ),
        _s03_document_edit(
            "sql_operation",
            "operator",
            lambda value, fields: "is not null" if value == "is null" else None,
        ),
        "conditional aggregate shape",
    ),
    **{
        name: (
            body,
            _s03_record_edit(
                "literal",
                "value",
                lambda value, record: (
                    wire.Scalar("Int", -value.value) if value.tag == "Int" else None
                ),
            ),
            _s03_document_edit(
                "sql_literal",
                "value",
                lambda value, fields: (
                    {**value, "value": "-" + value["value"]}
                    if value["tag"] == "Int"
                    else None
                ),
            ),
            "conditional aggregate shape",
        )
        for name, body in (
            ("g7_negative_literal_under_minus", _pietto_sql_emission.G7_FORMS["T3"]),
            ("s03_negative_literal", _pietto_sql_emission.S03_FORMS["C3"]),
        )
    },
    "g7_literal_sign": (
        _pietto_sql_emission.G7_FORMS["T3"],
        _s03_record_edit(
            "operation",
            "operator",
            lambda value, record: ("unary", "+") if value == ("unary", "-") else None,
        ),
        _s03_document_edit(
            "sql_unary",
            "operator",
            lambda value, fields: "+" if value == "-" else None,
        ),
        "conditional aggregate shape",
    ),
}


@pytest.mark.parametrize("tamper", sorted(_S03_TAMPERS))
def test_tampered_mysql_s03_forms_fail_compiled_and_pure_readers(tmp_path, tamper):
    """A forger who rewrites a native S03 bundle or observation so that the
    JOIN's kind or its ON operator, outside MC G6's cell too, C3's test
    operator or C2's `is None` differ from the form, or a G7 form's test
    leaves G7's law, gets compiled replay and the pure boundary to refuse
    it; the untouched bytes pass. A key of another carrier is no tamper
    since G2 and G7: C1 by a BIGINT key is in G7's cell."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_compiled_lowering import emit_compiled

    body, records, document, detail = _S03_TAMPERS[tamper]
    _, outcome = _pietto_sql_emission.s03_world(tmp_path, "mysql", body)
    artifact = outcome.artifact
    assert artifact is not None
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    assert emit_compiled(_numeric_loaded(artifact), ()).rendered.sql == (
        artifact.rendered.sql
    )
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    with pytest.raises(wire.CompiledError):
        emit_compiled(_numeric_loaded(artifact, _numeric_rewritten(records)), ())
    refused = pure.parse_emission_observation(
        _numeric_document(document(json.loads(observed.canonical_bytes)))
    )
    assert (refused.status, refused.detail) == (pure.Status.INVALID_RELATION, detail)


# MC G7: refused shapes that no artifact holds even with G7's law open (a
# label too long, a sum of an expression, which the guarded SUM's argument
# law takes not, the conditional count, a composed sum, an Int literal
# outside the range, a Bool literal, a SMALLINT argument, whose conditional
# sum is no non-null Int then), and those whose unread window leaves the
# records and document of the same body read directly. (G7's R6 and R8,
# whose relation alias and imported source leave the records and document
# of the body read directly, are MC s03n's spellings.)
_G7_UNFORGEABLE = {
    "any": "PIE-B1003",
    "all": "PIE-B1003",
    "R1": "PIE-B1002",
    "R2": "PIE-B1004",
    "X3": "PIE-B1003",
    "X4": "PIE-B1003",
    "X9": "PIE-B1002",
    "X10": "PIE-B1003",
    "smallint_argument": "PIE-B1002",
}
_G7_ALIASES = {"window": _pietto_sql_emission.G7_FORMS["T1"]}


@pytest.mark.parametrize("shape", sorted(_pietto_sql_emission.G7_REFUSALS))
def test_forged_mysql_g7_sums_fail_every_reader(tmp_path, monkeypatch, shape):
    """An artifact of each G7 neighbour, emitted while every MySQL sum and
    conditional sum counts as in an S02 cell over any Int argument and any
    test, with its observation and compiled bundle exported under that law,
    fails plain verification and the live template (plan), the pure
    boundary (document) and compiled replay and its template (records) once
    the law is back. An unread window fails the plan's readers only
    (_G7_ALIASES); the pure boundary's closed schema has no header
    parameter."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    (policy,) = _pietto_sql_emission.G7_REFUSAL_POLICIES.get(
        shape, ("preserve_literals",)
    )
    with monkeypatch.context() as patch:
        _numeric_cells_opened(patch)
        patch.setattr(rows, "mysql_sum_test", lambda value: True)
        world = getattr(
            _pietto_sql_emission,
            _pietto_sql_emission.G7_WORLDS.get(shape, "s03_world"),
        )
        _, outcome = world(
            tmp_path / "forged",
            "mysql",
            _pietto_sql_emission.G7_REFUSALS[shape],
            policy,
        )
        artifact = outcome.artifact
        if shape in _G7_UNFORGEABLE:
            assert artifact is None
            assert {
                blocker["code"]
                for blocker in json.loads(serialize_project_sql_emission(outcome))[
                    "blockers"
                ]
            } == {_G7_UNFORGEABLE[shape]}
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    values = tuple(value.value for value in artifact.fixed_values)
    if shape in _G7_ALIASES:
        _, direct = _pietto_sql_emission.s03_world(
            tmp_path / "direct", "mysql", _G7_ALIASES[shape]
        )
        assert direct.artifact is not None
        assert artifact.rendered.sql == direct.artifact.rendered.sql
        assert observed.canonical_bytes is not None
        assert (
            pure.parse_emission_observation(observed.canonical_bytes).status
            is pure.Status.OK
        )
        assert emit_compiled(loaded, values).rendered.sql == artifact.rendered.sql
        return
    if artifact.request.plan.parameters:
        assert observed.status is portable.ObservationStatus.OUTSIDE_SCHEMA
    else:
        assert observed.canonical_bytes is not None
        refused = pure.parse_emission_observation(observed.canonical_bytes)
        assert (refused.status, refused.detail) == (
            pure.Status.INVALID_RELATION,
            # The lower level's plain sum, or the `let` sum beside S02's own
            # SMALLINT key, fails first.
            "sum result"
            if shape in ("lower", "smallint_key_let", "smallint_key_sum")
            else "conditional aggregate shape",
        )
    for replay in (
        lambda: emit_compiled(loaded, values),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
            replay()


# MC s03n's rule two that no artifact holds even with the list's law open:
# a label too long beside it, which the label law refuses on its own.
_S03N_UNFORGEABLE = {"Z1": "PIE-B1002", "Z2": "PIE-B1002"}
# And a cell whose artifact has no compiled bundle: its contract binds an
# imported source that nothing reads, which the bundle refuses for any
# statement.
_S03N_UNBUILT = {"Z142": "COMPILED_EXPORT_SOURCE_BINDING"}


@pytest.mark.parametrize("cell", sorted(_pietto_sql_emission.S03N_REFUSALS))
def test_forged_mysql_s03n_cells_fail_every_reader(tmp_path, monkeypatch, cell):
    """An artifact of each Z cell of the s03n list and of its control, under
    the policy that refuses it, emitted while every MySQL statement counts
    as a paired form or an s03n neighbour, with its observation and compiled
    bundle exported under that law, fails plain verification and the live
    template (plan), the pure boundary (document) and compiled replay and
    its template (records) once the law is back; the pure boundary's closed
    schema has no header parameter (Z32, Z84). A cell whose records and
    document are, apart from source positions and the source digest, those
    of a statement that the list or G7's law opens (S03N_ALIASES: a
    relation alias or an import such as Z13 and Z14, `asc` written out, a
    parenthesized ORDER BY key or WHERE test such as Z82, an upstream item
    under another name such as Z71 and Z72, a call or operand spelling at
    the literal of a test, Z92 to Z107, another spelling that only the
    plan's readers refuse, Z108 to Z131: a parenthesized HAVING line, part
    of TEST, sum argument, SELECT item or ON comparison, a read through its
    source's name or, at a JOIN, without its input's name, or a space or
    line break inside a sum's parentheses, or another shape of a `let`, an
    import or a window that only they refuse, Z132 to Z156: a `let` that
    FROM does not read, a second `let`, an alias of an alias or of a query,
    a parenthesized relation in it, a `let` or an import at a level below
    the selected one, an import beside another import or a `let`, or an
    unread window, or one at a check, caller or branch that no earlier cell
    reaches, Z157 to Z170: C-2 over a G7 statement that the list does not
    name, an upstream as a `let NAME:` block, a space, line break or
    trailing comma at a plain sum's or count's parentheses, a JOIN level's
    item without its input's name, a sum argument, key or item read
    through its relation's or the alias's name, or C-2's import beside an
    imported relationship; D77.24) fails the plan's
    readers only: the pure boundary reads OK and compiled replay replays
    that statement's bytes. Z142's contract binds an imported source that
    nothing reads, so its compiled bundle fails to build
    (COMPILED_EXPORT_SOURCE_BINDING) as any such statement's does. Z1 and
    Z2 keep their long label's refusal with the law open, so no artifact
    exists."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        bind_values,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    body = _pietto_sql_emission.S03N_REFUSALS[cell]
    extra = _pietto_sql_emission.S03N_REFUSAL_EXTRA.get(cell)
    (policy,) = _pietto_sql_emission.S03N_REFUSAL_POLICIES.get(
        cell, ("preserve_literals",)
    )
    with monkeypatch.context() as patch:
        patch.setattr(
            rows, "mysql_s03_statement", lambda request: request.family == "mysql"
        )
        _, outcome = _pietto_sql_emission.s03_world(
            tmp_path / "forged", "mysql", body, policy, extra=extra
        )
        artifact = outcome.artifact
        if cell in _S03N_UNFORGEABLE:
            assert artifact is None
            assert {
                blocker["code"]
                for blocker in json.loads(serialize_project_sql_emission(outcome))[
                    "blockers"
                ]
            } == {_S03N_UNFORGEABLE[cell]}
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        if cell in _S03N_UNBUILT:
            loaded = None
            with pytest.raises(wire.CompiledError, match="^%s$" % _S03N_UNBUILT[cell]):
                _numeric_loaded(artifact)
        else:
            loaded = _numeric_loaded(artifact)
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    if loaded is None:
        # The pure boundary reads the base's document; no bundle to replay.
        _, direct = _pietto_sql_emission.s03_world(
            tmp_path / "direct", "mysql", _pietto_sql_emission.S03N_ALIASES[cell]
        )
        assert direct.artifact is not None
        assert artifact.rendered.sql == direct.artifact.rendered.sql
        assert observed.canonical_bytes is not None
        parsed = pure.parse_emission_observation(observed.canonical_bytes)
        assert parsed.status is pure.Status.OK
        return
    values = tuple(value.value for value in artifact.fixed_values)
    if artifact.request.plan.parameters:
        assert observed.status is portable.ObservationStatus.OUTSIDE_SCHEMA
        for replay in (
            lambda: emit_compiled(loaded, values),
            lambda: prepare_compiled_template(loaded),
        ):
            with pytest.raises(
                wire.CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"
            ):
                replay()
        return
    assert observed.canonical_bytes is not None
    parsed = pure.parse_emission_observation(observed.canonical_bytes)
    if cell in _pietto_sql_emission.S03N_ALIASES:
        _, direct = _pietto_sql_emission.s03_world(
            tmp_path / "direct", "mysql", _pietto_sql_emission.S03N_ALIASES[cell]
        )
        assert direct.artifact is not None
        assert artifact.rendered.sql == direct.artifact.rendered.sql
        assert parsed.status is pure.Status.OK
        assert emit_compiled(loaded, ()).rendered.sql == artifact.rendered.sql
        template = prepare_compiled_template(loaded)
        assert (
            bind_values(template, (), ()).artifact.rendered.sql == artifact.rendered.sql
        )
        return
    # A plain sum (Law T's, or Z34's upstream's) is the first the document
    # refuses; Law C's conditional sum otherwise.
    assert (parsed.status, parsed.detail) == (
        pure.Status.INVALID_RELATION,
        "sum result"
        if re.search(r"sum\((?!o\.\w+ for o in group if )", body)
        else "conditional aggregate shape",
    )
    for replay in (
        lambda: emit_compiled(loaded, values),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
            replay()


# Phase77 S15: MySQL Int % and Float % cells (template T15-1).
# The forged shapes: a `%` cell beside an S01 cell, a comparison or a direct
# read of a DECIMAL, text or INT field, under a WHERE without a literal, and
# over an INT operand; Float ones beside the S01 cell, the comparison and
# under the WHERE.
_REMAINDER_FORGED = (
    "beside_s01",
    "beside_comparison",
    "under_where",
    "beside_decimal",
    "beside_text",
    "beside_narrow",
    "narrow_operand",
    "float_beside_s01",
    "float_beside_comparison",
    "float_under_where",
)


def _remainder_cells_opened(patch, verifier=False):
    """The emission law with every `%` item of a projection counted as an S15
    cell and its operand carrier relaxed to the tag; with ``verifier`` the
    live verifier's own operand carrier check is relaxed too."""
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_sql_plan_expressions import ProjectSQLBinary

    def opened(plan, items, columns):
        return frozenset(
            expression.ref
            for item in items
            if type(expression := rows._planned(plan, item.expression))
            is ProjectSQLBinary
            and expression.expression.operator == "%"
        )

    def tag_only(tag, values):
        return all(value.tag == tag for value in values)

    patch.setattr(rows, "mysql_remainder_cells", opened)
    patch.setattr(rows, "mysql_remainder_operands", tag_only)
    if verifier:
        patch.setattr(verification, "_mysql_remainder_operands", tag_only)


@pytest.mark.parametrize("shape", _REMAINDER_FORGED)
def test_forged_mysql_remainder_cells_fail_every_reader(tmp_path, monkeypatch, shape):
    """An artifact of each forged shape, emitted while every `%` item counts
    as an S15 cell over any operand of its tag, with its observation and
    compiled bundle exported under that law, fails plain verification and the
    live template (plan), compiled replay and its template (records: the S15
    set they derive is empty, so the `%` is COMPILED_PHYSICAL_DOMAIN) and the
    pure boundary (document: its own Int or Float remainder detail) once the
    law is back. The INT operand needs the live verifier's own carrier check
    relaxed as well, which otherwise refuses the patched emission."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    body = _pietto_sql_emission.REMAINDER_REFUSALS[shape]
    with monkeypatch.context() as patch:
        _remainder_cells_opened(patch)
        _, outcome = _pietto_sql_emission.remainder_world(
            tmp_path / "forged", "mysql", body, side=True
        )
        if shape == "narrow_operand":
            assert outcome.artifact is None
            assert [(b.code, b.detail) for b in outcome.blockers] == [
                ("PIE-B1008", "plan_ast_correspondence")
            ]
            _remainder_cells_opened(patch, verifier=True)
            _, outcome = _pietto_sql_emission.remainder_world(
                tmp_path / "relaxed", "mysql", body, side=True
            )
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
        description = wire.decode(build_compiled(artifact).payload)
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    records = {record.address: record for record in description.records}
    assert rows.mysql_compiled_cells(records, records[description.query])[2] == (
        frozenset()
    )
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
            replay()
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Float remainder cell"
        if shape.startswith("float")
        else "MySQL Int remainder cell",
    )


def _remainder_records(tmp_path, form="s15_mod_cells"):
    from pietto._project.project_compiled_build import build_compiled

    _, outcome = _pietto_sql_emission.remainder_world(
        tmp_path, "mysql", _pietto_sql_emission.REMAINDER_CELLS[form]
    )
    assert outcome.artifact is not None, outcome.blockers
    description = wire.decode(build_compiled(outcome.artifact).payload)
    return (
        {record.address: record for record in description.records},
        description.query,
        outcome.artifact,
    )


def test_a_mysql_remainder_bundle_keeps_its_record_identity(tmp_path):
    """A record swapped for an equal one between two verifications of an S15
    bundle is COMPILED_INPUT_CHANGED, not a value change (P76-PERF-1)."""
    from dataclasses import replace

    _, _, artifact = _remainder_records(tmp_path)
    loaded = _numeric_loaded(artifact)
    loaded.verify()
    description = loaded.description
    group = next(
        index for index, (_, records) in enumerate(description.members) if records
    )
    name, records = description.members[group]
    original = description.members
    object.__setattr__(
        description,
        "members",
        (
            *original[:group],
            (name, (replace(records[0]), *records[1:])),
            *original[group + 1 :],
        ),
    )
    try:
        with pytest.raises(wire.CompiledError, match="^COMPILED_INPUT_CHANGED$"):
            loaded.verify()
    finally:
        object.__setattr__(description, "members", original)
    loaded.verify()


# Phase77 R08: MySQL Int `/` cells (template T08-1). The forged shapes: a
# field over a field (a storage, a declared domain or a value_domain premise
# taken as proof), a literal divisor of 1 or 0 or under a sign, a literal
# over a literal, a cell beside an S01 cell and one under a WHERE. A `def`
# operand leaves the records and the document apart from source positions
# and the source digest, so only emission and plain verification refuse it.
_DIVISION_FORGED = (
    *(
        name
        for name in _pietto_sql_emission.DIVISION_REFUSALS
        if name.startswith(("storage_", "declared_", "value_domain_", "narrow_by_"))
    ),
    "bigint_by_one",
    "literal_by_literal",
    "beside_s01_cell",
    "under_where",
)


def _division_cells_opened(patch):
    """The emission law with every Int `/` item of a projection counted as an
    R08 cell and both its law and the live verifier's taking any operands."""
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_sql_plan_expressions import ProjectSQLBinary

    def opened(plan, items, columns):
        return frozenset(
            expression.ref
            for item in items
            if type(expression := rows._planned(plan, item.expression))
            is ProjectSQLBinary
            and expression.expression.operator == "/"
        )

    patch.setattr(rows, "mysql_division_cells", opened)
    patch.setattr(rows, "mysql_division_law", lambda left, right: True)
    patch.setattr(verification, "_mysql_division_operands", lambda operands: True)


@pytest.mark.parametrize("shape", _DIVISION_FORGED)
def test_forged_mysql_division_cells_fail_every_reader(tmp_path, monkeypatch, shape):
    """An artifact of each forged shape, emitted while every Int `/` item
    counts as an R08 cell over any operands, with its observation and
    compiled bundle exported under that law, fails plain verification and the
    live template (plan), compiled replay and its template (records:
    COMPILED_PHYSICAL_DOMAIN) and the pure boundary (document: its own Int
    division detail) once the law is back; the independent public decoder
    refuses the document where its operands are themselves forged."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    with monkeypatch.context() as patch:
        _division_cells_opened(patch)
        _, outcome = _pietto_sql_emission.division_world(
            tmp_path,
            "mysql",
            _pietto_sql_emission.DIVISION_REFUSALS[shape],
            premise=_pietto_sql_emission.DIVISION_PREMISES.get(shape),
        )
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        public = serialize_project_sql_emission(outcome)
        loaded = _numeric_loaded(artifact)
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
            replay()
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Int division cell",
    )
    if shape not in {"beside_s01_cell", "under_where"}:
        with pytest.raises(ValueError, match="^MySQL Int division operands$"):
            _pietto_sql_emission.decode_public(public)


@pytest.mark.parametrize("law", ("shared", "own"))
def test_each_mysql_division_law_refuses_alone(tmp_path, monkeypatch, law):
    """With the other law taking any operands, each one still refuses: the
    shared law (emission, compiled derivation) or plain verification's own
    (plain and compiled verification, where it raises on a fact derivation
    admitted). `b / 1` stays main's refusal and its forged bundle replays
    nowhere, and `100 / b` binds -5 through neither template."""
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        bind_values,
        prepare_compiled_template,
        prepare_live_template,
    )

    body = _pietto_sql_emission.DIVISION_REFUSALS["bigint_by_one"]
    with monkeypatch.context() as patch:
        _division_cells_opened(patch)
        _, forged = _pietto_sql_emission.division_world(tmp_path / "f", "mysql", body)
        assert forged.artifact is not None, forged.blockers
        loaded = _numeric_loaded(forged.artifact)
    _, genuine = _pietto_sql_emission.division_world(
        tmp_path / "g",
        "mysql",
        _pietto_sql_emission.DIVISION_CELLS["r08_literal_by_bigint"],
        "bind_safe_literals",
    )
    assert genuine.artifact is not None, genuine.blockers
    if law == "shared":
        monkeypatch.setattr(verification, "_mysql_division_operands", lambda _: True)
        replay = pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$")
    else:
        monkeypatch.setattr(rows, "mysql_division_law", lambda left, right: True)
        replay = pytest.raises(ValueError, match="^integer division or remainder$")
    _, outcome = _pietto_sql_emission.division_world(tmp_path / "e", "mysql", body)
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        ("PIE-B1003", "binary_operator_not_admitted")
    ]
    with replay:
        emit_compiled(loaded, ())
    for template in (
        prepare_live_template(genuine.artifact),
        prepare_compiled_template(_numeric_loaded(genuine.artifact)),
    ):
        with pytest.raises(BindingError, match="^BINDING_INVALID$"):
            bind_values(template, ((template.slots[0], -5),))


# --------------------------------------------------------------------------
# MC E4: MySQL Float +, -, * and unary - in their cell (MC.04, MC.05)
# --------------------------------------------------------------------------


# Shapes outside E4's and E4B's cells whose operands their laws refuse: a
# literal under `+` or under two signs.
_E4_FORGED = ("plus_literal", "double_negation")
# Shapes whose operation E4's operand law takes in a place its cell
# refuses, which compiled replay and the pure boundary derive on their own
# (plain verification asks emission's cell function): ORDER BY a field,
# LIMIT, a JOIN, a window beside it, under `coalesce` or `abs`, over an
# upstream query, beside a value `let`, in a set operand and beside an
# unread header parameter (which the pure boundary's closed schema does not
# hold). E4's `let` and WHERE (R5, R6) are E4B's cells (E4_OPENED).
_E4_PLACE_FORGED = (
    "r07_order_by_id",
    "r08_limit",
    "r14_join",
    "r15_window",
    "coalesced",
    "upstream",
    "abs_of_operation",
    "let_beside",
    "set_operand",
    "unread_parameter",
)


@pytest.mark.parametrize("shape", (*_E4_FORGED, *_E4_PLACE_FORGED))
def test_forged_mysql_float_cells_fail_every_later_reader(tmp_path, monkeypatch, shape):
    """An artifact of a shape outside E4's cell, its operands' or its
    place's, emitted and live-verified while every MySQL Float operation
    counts as a cell and plain verification's E4B JOIN law takes any JOIN,
    fails plain verification and the live template once the laws are back,
    and compiled replay, its template and the pure boundary, each from its
    own input."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_compiled_lowering import emit_compiled

    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(verification, "_mysql_float_shape", lambda _: True)
        patch.setattr(verification, "_mysql_float_join", lambda *_: True)
        _, outcome = _pietto_sql_emission.float_world(
            tmp_path, "mysql", _pietto_sql_emission.E4_REFUSALS[shape]
        )
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
            replay()
    if artifact.request.plan.parameters:
        # The pure boundary's closed schema has no header parameter.
        assert observed.status is portable.ObservationStatus.OUTSIDE_SCHEMA
        return
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Float arithmetic cell",
    )


# Lead ruling C13-R1: shapes whose operation is in E4's cell by its operands
# and its place but stands beside a SELECT item that no E4 form puts there
# (E4_NEIGHBOURS): an S12 call, an S01 Int operation, a comparison, a
# literal and other expressions.
@pytest.mark.parametrize("shape", sorted(_pietto_sql_emission.E4_NEIGHBOURS))
def test_forged_mysql_float_neighbours_fail_every_later_reader(
    tmp_path, monkeypatch, shape
):
    """An artifact of an E4 operation beside such an item, emitted and
    live-verified while every SELECT list counts as a cell's
    (mysql_float_select), fails plain verification and the live template
    once the rule is back, and compiled replay, its template and the pure
    boundary, each by its own reading of its input."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_compiled_lowering import emit_compiled

    body = _pietto_sql_emission.E4_NEIGHBOURS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_select", lambda _: True)
        _, outcome = _pietto_sql_emission.e4_world(tmp_path, "mysql", shape, body)
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
            replay()
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Float arithmetic cell",
    )


@pytest.mark.parametrize("shape", ("r17_imported", "row_input_alias", "unread_window"))
def test_forged_mysql_float_aliases_fail_the_plan_readers_only(
    tmp_path, monkeypatch, shape
):
    """An imported source, a relation alias or an unread window around an
    E4 cell, forged as above, fails plain verification and the live
    template only: its SQL is the direct read's (EM1, emitted with the law
    in place), and its records and document are that read's apart from
    source positions and the source digest, so compiled replay, its
    template and the pure boundary take it (NUMERIC_ALIASES' rule)."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_compiled_lowering import emit_compiled

    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(verification, "_mysql_float_shape", lambda _: True)
        _, outcome = _pietto_sql_emission.float_world(
            tmp_path, "mysql", _pietto_sql_emission.E4_REFUSALS[shape]
        )
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    _, direct = _pietto_sql_emission.float_world(
        tmp_path / "direct", "mysql", _pietto_sql_emission.E4_FORMS["EM1"]
    )
    assert direct.artifact is not None
    assert artifact.rendered.sql == direct.artifact.rendered.sql
    assert emit_compiled(loaded, ()).rendered.sql == artifact.rendered.sql
    prepare_compiled_template(loaded)
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )


@pytest.mark.parametrize("shape", _E4_FORGED)
def test_each_mysql_float_law_refuses_alone(tmp_path, monkeypatch, shape):
    """With emission's cell function taking every MySQL Float operation, plain
    verification's own operand law still refuses the shape (PIE-B1008
    plan_ast_correspondence); with that law taking any operands, emission
    still reports main's blockers."""
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification

    body = _pietto_sql_emission.E4_REFUSALS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        _, outcome = _pietto_sql_emission.float_world(tmp_path / "v", "mysql", body)
    assert outcome.status == "BLOCKED" and outcome.artifact is None
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]
    monkeypatch.setattr(verification, "_mysql_float_shape", lambda _: True)
    _, outcome = _pietto_sql_emission.float_world(tmp_path / "e", "mysql", body)
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        (code, detail)
        for code, detail, _, _ in _pietto_sql_emission.E4_REFUSAL_BLOCKERS[shape]
    ]


# --------------------------------------------------------------------------
# MC E4B: E4's wider positions on MySQL, chain B (P1-P3)
# --------------------------------------------------------------------------


# Chain B neighbours whose forged artifact another rule refuses first, by
# the blocker code it reports instead: a label too long (an output label
# rule), DISTINCT over the Float `let` (a comparison domain), unary `+` (plain
# verification's own sign law), `/` and an Int literal.
_E4B_UNFORGEABLE = {
    "p1_long_label": "PIE-B1002",
    "p2_long_label": "PIE-B1002",
    "p3_long_label": "PIE-B1002",
    "distinct": "PIE-B1003",
    "plus": "PIE-B1008",
    "division": "PIE-B1003",
    "int_literal": "PIE-B1003",
    # Chain B's JOIN over an alias `let`, which P9's own JOIN law in plain
    # verification refuses.
    "join": "PIE-B1008",
}
# A relation alias or an unread window leaves the records and document of
# the direct read beside each, which the plan's readers alone refuse
# (test_a_forged_mysql_e4b_alias_fails_the_plan_readers_only).
_E4B_DIRECT = _pietto_sql_emission._e4b(
    "query", "bsrc", "let t = x * 2.0", "select:", "    id", "    r = t"
)
_E4B_PLAN_READERS_ONLY = {"relation_alias": _E4B_DIRECT, "unread_window": _E4B_DIRECT}
# Every other chain B neighbour, each of whose exclusions (its shape, place
# or operands) the later readers refuse from their own input.
_E4B_FORGED = tuple(
    sorted(
        set(_pietto_sql_emission.E4B_REFUSALS)
        - set(_E4B_PLAN_READERS_ONLY)
        - set(_E4B_UNFORGEABLE)
    )
)


@pytest.mark.parametrize("shape", sorted((*_E4B_FORGED, *_E4B_UNFORGEABLE)))
def test_forged_mysql_e4b_cells_fail_every_later_reader(tmp_path, monkeypatch, shape):
    """An artifact of a chain B neighbour, emitted and live-verified while
    every MySQL Float operation counts as a cell, fails plain verification
    and the live template once the law is back, and compiled replay, its
    template and (without a header parameter, which the pure boundary's
    closed schema does not hold) the pure boundary, each from its own
    input; an unforgeable neighbour reports its other rule's code."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )

    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(verification, "_mysql_float_shape", lambda _: True)
        _, outcome = _pietto_sql_emission.e4b_world(
            tmp_path, "mysql", _pietto_sql_emission.E4B_REFUSALS[shape]
        )
        artifact = outcome.artifact
        if shape in _E4B_UNFORGEABLE:
            assert artifact is None
            assert {b.code for b in outcome.blockers} == {_E4B_UNFORGEABLE[shape]}
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    for replay in (
        lambda: emit_compiled(loaded, ()),
        lambda: prepare_compiled_template(loaded),
    ):
        with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
            replay()
    if artifact.request.plan.parameters:
        assert observed.canonical_bytes is None
        return
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Float arithmetic cell",
    )


@pytest.mark.parametrize("shape", sorted(_E4B_PLAN_READERS_ONLY))
def test_a_forged_mysql_e4b_alias_fails_the_plan_readers_only(
    tmp_path, monkeypatch, shape
):
    """A chain B statement over a relation alias of its source or beside an
    unread window, forged as above, fails plain verification and the live
    template only: its SQL is the direct read's, and its records and
    document differ from that read's only in source positions and the source
    digest, so compiled replay, its template and the pure boundary take it
    (NUMERIC_ALIASES' rule, as for E4's cell)."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )

    body = _pietto_sql_emission.E4B_REFUSALS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(verification, "_mysql_float_shape", lambda _: True)
        _, outcome = _pietto_sql_emission.e4b_world(tmp_path, "mysql", body)
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    _, read = _pietto_sql_emission.e4b_world(
        tmp_path / "direct", "mysql", _E4B_PLAN_READERS_ONLY[shape]
    )
    assert read.artifact is not None, read.blockers
    assert artifact.rendered.sql == read.artifact.rendered.sql
    assert emit_compiled(loaded, ()).rendered.sql == artifact.rendered.sql
    prepare_compiled_template(loaded)
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )


# Chain C neighbours whose forged artifact another rule refuses first, by
# the blocker code it reports instead: a label too long, a `count` composed
# into an expression and a `count_distinct`.
_E4BC_UNFORGEABLE = {
    "p4_long_label": "PIE-B1002",
    "p5_long_label": "PIE-B1002",
    "p6_long_label": "PIE-B1002",
    "count_composed": "PIE-B1003",
    "count_distinct": "PIE-B1003",
    "count_sign_composed": "PIE-B1003",
    "count_sign_distinct": "PIE-B1003",
}
# Every other chain C neighbour, each of whose exclusions (its shape, its
# operands or its `count`) the later readers refuse from their own input:
# each exclusion of P6 beside a `count` of an operation or of a sign among
# them.
_E4BC_FORGED = tuple(
    sorted(
        set(_pietto_sql_emission.E4BC_REFUSALS)
        - set(_pietto_sql_emission.E4BC_S3_REFUSALS)
        - set(_E4BC_UNFORGEABLE)
    )
)


@pytest.mark.parametrize("shape", sorted((*_E4BC_FORGED, *_E4BC_UNFORGEABLE)))
def test_forged_mysql_e4b_chain_c_cells_fail_every_later_reader(
    tmp_path, monkeypatch, shape
):
    """An artifact of a chain C neighbour, emitted while every MySQL Float
    operation counts as a cell and plain verification takes any operands,
    fails plain verification once the laws are back, and compiled replay and
    the pure boundary, each from its own input; an unforgeable neighbour
    reports its other rule's code."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_lowering import emit_compiled

    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(verification, "_mysql_float_shape", lambda *_: True)
        _, outcome = _pietto_sql_emission.e4bc_world(
            tmp_path, "mysql", _pietto_sql_emission.E4BC_REFUSALS[shape]
        )
        artifact = outcome.artifact
        if shape in _E4BC_UNFORGEABLE:
            assert artifact is None
            assert {b.code for b in outcome.blockers} == {_E4BC_UNFORGEABLE[shape]}
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        emit_compiled(loaded, ())
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Float arithmetic cell",
    )


@pytest.mark.parametrize(
    "shape",
    (
        "two_levels",
        "two_inner",
        "folded_inner",
        "parameter_beside_inner",
        "parameter_operation_nested",
        "parameter_operation_beside_field",
    ),
)
def test_each_mysql_e4b_operand_law_refuses_alone(tmp_path, monkeypatch, shape):
    """E4B's operand law stands in emission and in plain verification alone:
    with emission's cell function taking every MySQL Float operation, plain
    verification's own law still refuses two levels of nesting, two inner
    operations, a folded inner one, a parameter beside an inner operation
    and an operation over a parameter under a binary one (PIE-B1008
    plan_ast_correspondence); with that law taking any operands, emission
    still reports main's blockers."""
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification

    body = _pietto_sql_emission.E4BC_REFUSALS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        _, outcome = _pietto_sql_emission.e4bc_world(tmp_path / "v", "mysql", body)
    assert outcome.status == "BLOCKED" and outcome.artifact is None
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]
    monkeypatch.setattr(verification, "_mysql_float_shape", lambda *_: True)
    _, outcome = _pietto_sql_emission.e4bc_world(tmp_path / "e", "mysql", body)
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        (code, detail)
        for code, detail, _, _ in _pietto_sql_emission.E4BC_REFUSAL_BLOCKERS[shape]
    ]


# P7 and P8 neighbours whose forged artifact another rule refuses first, by
# the blocker code it reports instead: a label too long, and plain
# verification's own operand law for an operation without a field and for a
# `*` beside a parameter (PL.76; test_each_mysql_e4b_p7_law_refuses_alone).
_E4BC_S3_UNFORGEABLE = {
    "p7_long_label": "PIE-B1002",
    "p8_long_label": "PIE-B1002",
    "parameter_without_field": "PIE-B1008",
    "parameter_product": "PIE-B1008",
    "parameter_product_negated": "PIE-B1008",
    "parameter_product_let": "PIE-B1008",
    "parameter_product_where": "PIE-B1008",
    "parameter_product_order": "PIE-B1008",
    "parameter_product_with_inner": "PIE-B1008",
    "product_of_inner_and_parameter": "PIE-B1008",
    "product_over_parameter_operation": "PIE-B1008",
    "product_of_parameters": "PIE-B1008",
    "parameter_product_beside_field": "PIE-B1008",
}
# Every other chain C neighbour of P7 and P8, each of which each later reader
# refuses from its own input: a value nullable only through its parameter, a
# parameter beside an inner operation or in one nested under a `+`, a second
# header parameter, read or not, a second read, a parameter in a WHERE beside
# a `count`, a computed key under a WHERE, beside another `let` or a `count`
# argument, two keys of one field, keys of two fields or of a nesting among
# them.
_E4BC_S3_FORGED = tuple(
    sorted(set(_pietto_sql_emission.E4BC_S3_REFUSALS) - set(_E4BC_S3_UNFORGEABLE))
)


@pytest.mark.parametrize("shape", sorted((*_E4BC_S3_FORGED, *_E4BC_S3_UNFORGEABLE)))
def test_forged_mysql_e4b_p7_and_p8_cells_fail_every_later_reader(
    tmp_path, monkeypatch, shape
):
    """An artifact of a P7 or P8 neighbour, emitted while every MySQL Float
    operation and Float GROUP BY key counts as a cell and plain verification
    takes any operands, fails plain verification once the laws are back, and
    compiled replay and (without a header) the pure boundary, each from its
    own input; an unforgeable neighbour reports its other rule's code."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_compiled_template

    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(rows, "mysql_float_key_admitted", lambda *_: True)
        patch.setattr(verification, "_mysql_float_shape", lambda *_: True)
        _, outcome = _pietto_sql_emission.e4bc_world(
            tmp_path, "mysql", _pietto_sql_emission.E4BC_REFUSALS[shape]
        )
        artifact = outcome.artifact
        if shape in _E4BC_S3_UNFORGEABLE:
            assert artifact is None
            assert {b.code for b in outcome.blockers} == {_E4BC_S3_UNFORGEABLE[shape]}
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(
        wire.CompiledError,
        match="^(COMPILED_PHYSICAL_DOMAIN|COMPILED_GROUP_KEY)$",
    ):
        if artifact.request.plan.parameters:
            prepare_compiled_template(loaded)
        else:
            emit_compiled(loaded, ())
    if artifact.request.plan.parameters:
        return
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert refused.status is pure.Status.INVALID_RELATION
    assert refused.detail in {"MySQL Float arithmetic cell", "MySQL Float key cell"}


# P7's `*` beside a header parameter (PL.76) as a whole item, under a sign,
# in a `let`, a WHERE or a key, and beside or over a nesting.
_E4BC_PARAMETER_PRODUCTS = (
    "parameter_product",
    "parameter_product_negated",
    "parameter_product_let",
    "parameter_product_where",
    "parameter_product_order",
    "parameter_product_with_inner",
    "product_of_inner_and_parameter",
    "product_over_parameter_operation",
)


@pytest.mark.parametrize("shape", _E4BC_PARAMETER_PRODUCTS)
def test_each_mysql_e4b_p7_law_refuses_alone(tmp_path, monkeypatch, shape):
    """A `*` beside a header parameter stays refused by each reader's own
    law: emission's statement law holds no cell of the statement, and with
    emission's cell function taking every MySQL Float operation, plain
    verification's own P7 law still refuses it (PIE-B1008
    plan_ast_correspondence)."""
    from pietto._project import project_sql_emission_rows as rows

    body = _pietto_sql_emission.E4BC_REFUSALS[shape]
    checked, _ = _pietto_sql_emission.e4bc_world(tmp_path / "e", "mysql", body)
    assert rows.mysql_float_statement(checked.plan) == frozenset()
    monkeypatch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
    _, outcome = _pietto_sql_emission.e4bc_world(tmp_path / "v", "mysql", body)
    assert outcome.status == "BLOCKED" and outcome.artifact is None
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]


# Chain J's `on` neighbours outside the law's: a Float or Text ordering
# comparison, under a WHERE or not, a comparison with a literal, an `or`, a
# second key or an ordering beside an Int key, a `not` over an Int `!=` and a
# key of one input.
_E4BJ_ON = (
    "float_order_on",
    "float_order_on_where",
    "float_order_on_fields",
    "float_order_on_sign",
    "float_literal_on",
    "text_order_on",
    "or_on",
    "literal_on",
    "key_and_float_order_on",
    "two_keys_on",
    "negated_key_on",
    "one_input_key_on",
)
# Chain J neighbours whose forged artifact another rule refuses first, by
# the blocker code it reports instead: a label too long, an ORDER BY of an
# item and a GROUP BY beside the JOIN (main's JOIN rules), and DISTINCT over
# the Float item (a comparison domain).
_E4BJ_UNFORGEABLE = {
    "p9_long_label": "PIE-B1002",
    "ordered": "PIE-B1003",
    "grouped": "PIE-B1003",
    "distinct": "PIE-B1003",
}
# JOIN inputs that leave the records and document of EJ1's direct read, an
# alias `let` of a source and a source of another module, which the plan's
# readers alone refuse, and the query's own source again through an alias
# `let`, whose bundle compiled build refuses in this world
# (test_a_forged_mysql_e4b_join_alias_fails_the_plan_readers_only).
_E4BJ_PLAN_READERS_ONLY = ("alias_input", "imported_input", "self_join_alias")
# Every other chain J neighbour, each of which each later reader refuses
# from its own input: a nesting, a `-` of two fields, two fields under a
# WHERE on an Int or a Text JOIN, an operation in the `on`, an operation, a
# sign or an `any` in the WHERE, a WHERE beside each S06 Float-keyed JOIN, a
# Float key beside an Int key, a `not` over a Float `!=` under LEFT, a RIGHT
# JOIN, an upstream input, a `let`, a header parameter, ORDER BY a field,
# LIMIT, a literal item beside the operation, the S06 forms over S06's
# expression bound and the `on` neighbours above among them.
_E4BJ_FORGED = tuple(
    sorted(
        set(_pietto_sql_emission.E4BJ_REFUSALS)
        - set(_E4BJ_UNFORGEABLE)
        - set(_E4BJ_PLAN_READERS_ONLY)
    )
)
# Chain J neighbours that plain verification's own P9 law refuses alone,
# with both of emission's cell functions (E4's and S06's) taking every
# MySQL Float operation and Float row comparison: a WHERE beside each S06
# Float-keyed JOIN, a Float key beside an Int key, a RIGHT JOIN, a `not`
# over a Float `!=` under LEFT, an input that is an upstream query, an
# alias `let`, the query's own source again through one or a source of
# another module, an operation, a sign or an `any` in the WHERE, and an `or`
# of the S06 Float key and a Text key (which _E4BJ_ON's harness, with S06's
# cell function in place, would refuse by S06's cell).
_E4BJ_VERIFIER_ALONE = (
    "where_beside_float_key",
    "negated_float_key_where",
    "left_float_key_where",
    "float_text_keys_where",
    "float_key_and_int_key",
    "right_join",
    "left_not_ne",
    "upstream_input",
    "alias_input",
    "self_join_alias",
    "imported_input",
    "operation_in_where",
    "sign_in_where",
    "any_in_where",
    "float_or_text_on",
)


def _forged_document(raw):
    """A document's records as the pure boundary decodes them before it
    judges them, so its laws can be asked of a document it refuses."""
    import _pietto_sql_emission_pure_boundary as pure

    value = json.loads(
        raw,
        object_pairs_hook=pure._pairs,
        parse_int=pure._raw_int,
        parse_float=pure._raw_float,
        parse_constant=pure._raw_float,
    )
    records, _, _, _ = pure._decode(value)
    return pure._Doc(records)


@pytest.mark.parametrize("shape", sorted((*_E4BJ_FORGED, *_E4BJ_UNFORGEABLE)))
def test_forged_mysql_e4b_join_cells_fail_every_later_reader(
    tmp_path, monkeypatch, shape
):
    """An artifact of a chain J neighbour, emitted while every MySQL Float
    operation and Float row comparison counts as a cell and plain
    verification takes any operands, fails plain verification once the laws
    are back, and compiled replay and (without a header parameter) the pure
    boundary, each from its own input; the P9 law of each of those two holds
    no operation of it, so it refuses the statement alone, beside its own
    S06 law. An unforgeable neighbour reports its other rule's code."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(rows, "mysql_float_cell", lambda *_: ("inner", "none", "=="))
        patch.setattr(verification, "_mysql_float_shape", lambda *_: True)
        patch.setattr(verification, "_mysql_float_join", lambda *_: True)
        _, outcome = _pietto_sql_emission.e4bj_world(
            tmp_path, "mysql", _pietto_sql_emission.E4BJ_REFUSALS[shape]
        )
        artifact = outcome.artifact
        if shape in _E4BJ_UNFORGEABLE:
            assert artifact is None
            assert {b.code for b in outcome.blockers} == {_E4BJ_UNFORGEABLE[shape]}
            return
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        loaded = _numeric_loaded(artifact)
        description = wire.decode(build_compiled(artifact).payload)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(wire.CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        emit_compiled(loaded, ())
    records = {record.address: record for record in description.records}
    query = records[description.query]
    assert rows.mysql_compiled_float_join_statement(records, query) == frozenset()
    if artifact.request.plan.parameters:
        assert observed.canonical_bytes is None
        return
    assert observed.canonical_bytes is not None
    doc = _forged_document(observed.canonical_bytes)
    assert pure._mysql_float_join_statement(doc) == frozenset()
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert refused.status is pure.Status.INVALID_RELATION
    assert refused.detail in {
        "MySQL Float arithmetic cell",
        "MySQL Float row comparison cell",
    }


@pytest.mark.parametrize("shape", _E4BJ_ON)
def test_each_mysql_e4b_join_on_law_refuses_alone(tmp_path, monkeypatch, shape):
    """P9's `on` law stands in emission and in plain verification alone: with
    emission's cell function taking every MySQL Float operation, plain
    verification's own law still refuses an `on` outside the law's
    (PIE-B1008 plan_ast_correspondence); with that law taking any `on`,
    emission still reports main's blockers."""
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification

    body = _pietto_sql_emission.E4BJ_REFUSALS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        _, outcome = _pietto_sql_emission.e4bj_world(tmp_path / "v", "mysql", body)
    assert outcome.status == "BLOCKED" and outcome.artifact is None
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]
    monkeypatch.setattr(verification, "_mysql_float_join", lambda *_: True)
    _, outcome = _pietto_sql_emission.e4bj_world(tmp_path / "e", "mysql", body)
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        (code, detail)
        for code, detail, _, _ in _pietto_sql_emission.E4BJ_REFUSAL_BLOCKERS[shape]
    ]


@pytest.mark.parametrize("shape", _E4BJ_VERIFIER_ALONE)
def test_each_mysql_e4b_join_law_refuses_alone_in_plain_verification(
    tmp_path, monkeypatch, shape
):
    """P9's JOIN law stands in plain verification alone: with emission's E4
    and S06 cell functions taking every MySQL Float operation and Float row
    comparison, its own law still refuses the JOIN kind, the inputs, the
    `on` beside a WHERE and the operation's place (PIE-B1008
    plan_ast_correspondence); emission's statement law holds no operation
    of the statement, and with plain verification's JOIN law taking any
    statement, emission still reports main's blockers."""
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification

    body = _pietto_sql_emission.E4BJ_REFUSALS[shape]
    checked, _ = _pietto_sql_emission.e4bj_world(tmp_path / "s", "mysql", body)
    assert rows.mysql_float_statement(checked.plan) == frozenset()
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(rows, "mysql_float_cell", lambda *_: ("inner", "none", "=="))
        _, outcome = _pietto_sql_emission.e4bj_world(tmp_path / "v", "mysql", body)
    assert outcome.status == "BLOCKED" and outcome.artifact is None
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]
    monkeypatch.setattr(verification, "_mysql_float_join", lambda *_: True)
    _, outcome = _pietto_sql_emission.e4bj_world(tmp_path / "e", "mysql", body)
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        (code, detail)
        for code, detail, _, _ in _pietto_sql_emission.E4BJ_REFUSAL_BLOCKERS[shape]
    ]


@pytest.mark.parametrize("shape", _E4BJ_PLAN_READERS_ONLY)
def test_a_forged_mysql_e4b_join_alias_fails_the_plan_readers_only(
    tmp_path, monkeypatch, shape
):
    """A JOIN input that is an alias `let` of a source or a source of another
    module, forged as above, fails plain verification and the live template
    only: its SQL is the direct read's (emitted with the laws in place), and
    its records and document differ from that read's only in source
    positions and the source digest, so compiled replay, its template and
    the pure boundary take it (NUMERIC_ALIASES' rule). The query's own
    source again through an alias `let` fails compiled build in this world
    (COMPILED_EXPORT_SOURCE_BINDING), so compiled replay never reads it, and
    the pure boundary refuses its document."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_compiled_template,
        prepare_live_template,
    )
    from pietto._project.project_compiled_lowering import emit_compiled

    body = _pietto_sql_emission.E4BJ_REFUSALS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(rows, "mysql_float_arithmetic_cell", lambda *_: True)
        patch.setattr(rows, "mysql_float_cell", lambda *_: ("inner", "none", "=="))
        patch.setattr(verification, "_mysql_float_shape", lambda *_: True)
        patch.setattr(verification, "_mysql_float_join", lambda *_: True)
        _, outcome = _pietto_sql_emission.e4bj_world(tmp_path, "mysql", body)
        artifact = outcome.artifact
        assert artifact is not None, outcome.blockers
        observed = portable.export_emission_observation(artifact, artifact.request)
        if shape == "self_join_alias":
            with pytest.raises(
                wire.CompiledError, match="^COMPILED_EXPORT_SOURCE_BINDING$"
            ):
                _numeric_loaded(artifact)
            loaded = None
        else:
            loaded = _numeric_loaded(artifact)
    assert not verification.verify_project_sql_emission(
        artifact, artifact.request
    ).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    assert observed.canonical_bytes is not None
    if loaded is None:
        refused = pure.parse_emission_observation(observed.canonical_bytes)
        assert (refused.status, refused.detail) == (
            pure.Status.INVALID_RELATION,
            "MySQL Float arithmetic cell",
        )
        return
    direct = _pietto_sql_emission._e4b(
        "query",
        "f6o",
        _pietto_sql_emission._E4BJ_INNER,
        "select:",
        "    oid = f6o.id",
        "    r = f6o.v * 2.0",
    )
    _, read = _pietto_sql_emission.e4bj_world(tmp_path / "direct", "mysql", direct)
    assert read.artifact is not None, read.blockers
    assert artifact.rendered.sql == read.artifact.rendered.sql
    assert emit_compiled(loaded, ()).rendered.sql == artifact.rendered.sql
    prepare_compiled_template(loaded)
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
