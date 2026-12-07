"""Complete original named families are the source-side differential reference."""

import hashlib
import json
import re
import sys

import pytest

import _pietto_sql_emission as emission
import _pietto_sql_float_cells as float_cells
import _pietto_sql_nullsafe_cells as nullsafe
import _pietto_sql_paired as paired_forms
from _pietto_execution_binding import proof_artifact
from _pietto_execution_compiled import retained_unmapped_source
from _pietto_execution_refinement import capabilities
from _pietto_execution_rows_cases import CASES, build
from _pietto_execution_guard_cases import manifest, case_preparation
from _pietto_plan_nested import (
    HEAD,
    LISTED,
    LISTED_KEPT,
    LISTED_PLACES,
    UNNEST_PARENT,
    emission_contract,
    project,
)
from _pietto_semantic_join_asof import CANONICAL, project_contract
import _pietto_semantic_relationship_rows as rows
from pietto._project.project_compiled_build import CompiledBuild, build_compiled
from pietto._project.project_compiled_loading import load_compiled
from pietto._project.project_compiled_lowering import emit_compiled
from pietto._project.project_execution_template import (
    BindingError,
    bind_values,
    prepare_compiled_template,
    prepare_live_template,
)
from pietto._project.project_result_output import prepare_output
from pietto._project.project_sql_emission import serialize_project_sql_emission
from pietto._project.project_sql_emission_cli import POLICIES, emit_project

from _pietto_sql_emission import graft

from dataclasses import replace
from typing import Any
import _pietto_sql_emission as probe
from _pietto_sql_emission import S05_POSTGRES_BODY
from _pietto_sql_emission import emit_aggregate_composition
import _pietto_sql_emission_portable as portable
import _pietto_sql_emission_pure_boundary as pure
from pietto._project import project_compiled_schema as compiled_schema
from pietto._project import project_sql_emission_paired as pairing
from pietto._project.project_sql_emission_ast import SQLRowQuery
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
)
from _pietto_cli_python_route import python_route


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("case,variant", CASES)
def test_original_named_family_closure(tmp_path, target, case, variant):
    original = build(tmp_path / "source-build", target, case, variant)
    if original.status == "BLOCKED":
        assert original.artifact is None and original.blockers
        with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
            build_compiled(original.artifact)
        return
    _compare(original.artifact)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("operator", ("is None", "is not None"))
def test_loaded_null_test_rehydrates_non_null_bool(tmp_path, target, operator):
    item = emission.fixture(target, "T_row_direct", "query_bind")
    source = (
        item["source"]
        if operator == "is None"
        else item["source"].replace(
            "missing = flag is None", "missing = flag " + operator
        )
    )
    checked, original = emission.build_case(
        tmp_path / operator.replace(" ", "-"),
        source,
        item["contract"],
        item["policy"],
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    built = build_compiled(original.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    candidate = emit_compiled(
        loaded, tuple(value.value for value in original.artifact.fixed_values)
    )
    assert candidate.rendered.sql == original.artifact.rendered.sql
    assert (" IS NOT NULL" if operator == "is not None" else " IS NULL") in (
        candidate.rendered.sql.decode()
    )


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_abs_replays_from_compiled_input(tmp_path, target):
    """`abs` of an Int, a Float and a Decimal keeps its type and realization."""
    item = emission.fixture(target, "T_row_direct", "table_preserve")
    source = item["source"].split("table result:", 1)[0] + (
        "table result:\n    from rows\n    select:\n"
        "        widened = abs(id + 0)\n"
        "        ratio_size = abs(ratio)\n"
        "        money_size = abs(money)\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    # The R2 refinement page verifier reads no scalar call yet (fails closed).
    _compare(original.artifact, refinement=False)


# Each scalar family's select lines and the SQL each target writes for it;
# MySQL project SQL refuses `concat`.
SCALAR_FAMILIES = {
    "typed_null": (
        "        plus = id + None\n        times = None * 2\n"
        "        negated = -(id + None)\n",
        {"postgres": "CAST(NULL AS pg_catalog.int8)", "mysql": "CAST(NULL AS SIGNED)"},
    ),
    "same_value": (
        "        both_null = same_value(nullif(id, id), nullif(id, id))\n"
        '        texts = same_value(text, nullif(text, "x"))\n'
        "        amounts = same_value(money, money)\n"
        "        typed = same_value(id + None, id)\n"
        "        floats = same_value(ratio, 1.5)\n",
        {"postgres": " IS NOT DISTINCT FROM ", "mysql": " <=> "},
    ),
    "concat": (
        '        joined = concat(text, "x", text)\n        nulled = concat(text, None)\n',
        {"postgres": " || "},
    ),
}


@pytest.mark.parametrize(
    "target,family", [(t, f) for f, (_, sql) in SCALAR_FAMILIES.items() for t in sql]
)
def test_scalar_families_replay_and_bind_their_live_template(tmp_path, target, family):
    """Int arithmetic with a typed NULL (D-12), `same_value` and PostgreSQL
    `concat` build, load and replay from compiled input, and their live
    template renders the emitted SQL and binds its WHERE literal."""
    body, sql = SCALAR_FAMILIES[family]
    item = emission.fixture(target, "T_row_direct", "query_bind")
    source = item["source"].split("query result:", 1)[0] + (
        "query result:\n    from rows\n    where id > 0\n    select:\n        id\n"
        + body
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    assert original.artifact is not None
    assert sql[target].encode() in original.artifact.rendered.sql
    # The R2 refinement page verifier reads no scalar call (REFINEMENT_NATIVE_SQL)
    # and no typed NULL (REFINEMENT_SCALAR) yet; both fail closed.
    _compare(original.artifact, refinement=False)
    assert _live(original.artifact).values[0] == 0


# The list operations of a row's collected list (S06): in SELECT items, over
# a list carried through a LEFT JOIN, in a row let and the WHERE, and over a
# parent imported from another module.
LIST_OPERATIONS = {
    "select": {"main.pietto": HEAD.format(target="postgres") + LISTED},
    "left_join_carrier": {"main.pietto": HEAD.format(target="postgres") + LISTED_KEPT},
    "let_where": {"main.pietto": HEAD.format(target="postgres") + LISTED_PLACES},
    "imported_parent": {
        "parent.pietto": HEAD.format(target="postgres")
        + UNNEST_PARENT
        + "export (\n    query parent,\n)\n",
        "main.pietto": 'from "parent.pietto" import (\n    query parent,\n)\n'
        + LISTED.removeprefix(UNNEST_PARENT),
    },
}


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize("case", sorted(LIST_OPERATIONS))
def test_list_operations_replay_with_their_requirements(tmp_path, case, policy):
    """`len`, `sum` (the count included) and `any` over a collected list
    replay from compiled input with the live requirements: an element read
    `o.f` is a column read (R01) in both."""
    files = LIST_OPERATIONS[case]
    root = project(tmp_path / "project", files)
    document = json.loads(
        emission_contract(
            "postgres", "parent.pietto" if len(files) > 1 else "main.pietto"
        )
    )
    document["environment"] += [
        {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"},
        {
            "key": "parameter_protocol",
            "scope": "statement",
            "value": "postgres_extended",
        },
    ]
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    outcome, _ = emit_project(
        root,
        "main.pietto",
        "query",
        "result",
        "postgres",
        "contract.json",
        POLICIES[policy],
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    _compare(outcome.artifact, refinement=False)


@pytest.mark.parametrize(
    "case,variant",
    (
        ("V_aggregate_blocked", "sum_direct"),
        ("V_row_blocked", "int_overflow"),
        ("V_row_blocked", "unary_overflow"),
    ),
)
def test_postgresql_checked_bigint_replays_from_compiled_input(tmp_path, case, variant):
    """Q1/Q2: SUM's bigint casts, a checked operation's clipped range and the
    target-checked evidence replay from compiled input."""
    original = build(tmp_path, "postgres", case, variant)
    assert original.status == "VERIFIED" and original.artifact is not None
    aggregate = case == "V_aggregate_blocked"
    candidate = _compare(original.artifact, refinement=not aggregate)
    if aggregate:
        # The R2 refinement page reads no aggregate cast yet, as for AVG:
        # it refuses the statement rather than page it.
        with pytest.raises(ValueError, match="^REFINEMENT_NATIVE_SQL$"):
            _compare_refinement(original.artifact)
    evidence = [r.evidence for r in original.artifact.generated_requirements]
    assert ("target_checked_signed64_narrowing",) in evidence
    assert [r.evidence for r in candidate.generated_requirements] == evidence


@pytest.mark.parametrize(
    "variant,evidence",
    (
        ("stddev_direct", ()),
        ("stddev_float", ("target_checked_binary64_overflow",)),
    ),
)
def test_postgresql_stddev_replays_from_compiled_input(tmp_path, variant, evidence):
    """Lane F: SQRT(CAST(VAR_SAMP(x) AS float8)), its Float result and the
    argument-keyed R13 evidence replay from compiled input."""
    original = build(tmp_path, "postgres", "V_aggregate_blocked", variant)
    assert original.status == "VERIFIED" and original.artifact is not None
    candidate = _compare(original.artifact, refinement=False)
    assert b"SQRT(CAST(VAR_SAMP(" in candidate.rendered.sql
    # The R2 refinement page reads no aggregate cast, as for SUM and AVG.
    with pytest.raises(ValueError, match="^REFINEMENT_NATIVE_SQL$"):
        _compare_refinement(original.artifact)
    aggregate = [
        r.evidence
        for r in original.artifact.generated_requirements
        if r.kind == "aggregate"
    ]
    assert aggregate == [evidence]
    assert [r.evidence for r in candidate.generated_requirements] == [
        r.evidence for r in original.artifact.generated_requirements
    ]


BINARY64 = ("target_checked_binary64_overflow",)


@pytest.mark.parametrize(
    "variant,evidence", (("spread_direct", ()), ("spread_float", BINARY64))
)
def test_postgresql_variance_and_population_deviation_replay_from_compiled_input(
    tmp_path, variant, evidence
):
    """CAST(VAR_SAMP(x) AS float8), CAST(VAR_POP(x) AS float8) and the SQRT
    of the latter, their Float results and the argument-keyed R13 evidence
    replay from compiled input."""
    original = build(tmp_path, "postgres", "V_aggregate_blocked", variant)
    assert original.status == "VERIFIED" and original.artifact is not None
    candidate = _compare(original.artifact, refinement=False)
    sql = candidate.rendered.sql
    assert b"CAST(VAR_SAMP(" in sql and b"SQRT(CAST(VAR_SAMP(" not in sql
    assert sql.count(b"CAST(VAR_POP(") == 2 and sql.count(b"SQRT(CAST(VAR_POP(") == 1
    with pytest.raises(ValueError, match="^REFINEMENT_NATIVE_SQL$"):
        _compare_refinement(original.artifact)
    assert [
        r.evidence
        for r in original.artifact.generated_requirements
        if r.kind == "aggregate"
    ] == [evidence] * 3
    assert [r.evidence for r in candidate.generated_requirements] == [
        r.evidence for r in original.artifact.generated_requirements
    ]


@pytest.mark.parametrize(
    "target,variant,evidence",
    (
        ("postgres", "sum_float", [BINARY64]),
        ("postgres", "avg_float", [BINARY64]),
        ("postgres", "postgres_carriers", [()] * 5),
        ("mysql", "postgres_carriers", [()] * 5),
        (
            "postgres",
            "inline_arguments",
            [("target_checked_signed64_narrowing",), (), ()],
        ),
        ("postgres", "count_distinct_tuple", [()] * 4),
    ),
)
def test_aggregate_parity_replays_from_compiled_input(
    tmp_path, target, variant, evidence
):
    """S16: an uncast float8 SUM/AVG, a Text, Bool, Float or Decimal count,
    distinct count or extreme (on MySQL too) and an aggregate over a row
    expression replay from compiled input with their argument-keyed R13
    evidence."""
    original = build(tmp_path, target, "V_aggregate_blocked", variant)
    assert original.status == "VERIFIED" and original.artifact is not None
    candidate = _compare(original.artifact, refinement=False)
    assert [
        r.evidence
        for r in original.artifact.generated_requirements
        if r.kind == "aggregate"
    ] == evidence
    assert [r.evidence for r in candidate.generated_requirements] == [
        r.evidence for r in original.artifact.generated_requirements
    ]


def _nullable_ratio(tmp_path, body, header="query result:"):
    item = probe.nullable_ratio_fixture("mysql", header + "\n    from agg\n" + body)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED", outcome.blockers
    return outcome


@pytest.mark.parametrize(
    "function,spelling",
    (
        ("stddev", "STDDEV_SAMP"),
        ("variance", "VAR_SAMP"),
        ("pvariance", "VAR_POP"),
        ("pstdev", "STDDEV_POP"),
    ),
)
def test_mysql_float_statistic_cell_replays_from_compiled_input(
    tmp_path, function, spelling
):
    """Phase77 S05: the MySQL statistic of one nullable DOUBLE field alone,
    its nullable DOUBLE result and its binary64 evidence replay from
    compiled input."""
    original = _nullable_ratio(
        tmp_path, f"    select:\n        d = {function}(ratio)\n"
    )
    candidate = _compare(original.artifact, refinement=False)
    assert f"(SELECT {spelling}(`s0`.`ratio value`) AS".encode() in (
        candidate.rendered.sql
    )
    assert [
        r.evidence for r in candidate.generated_requirements if r.kind == "aggregate"
    ] == [BINARY64]


def _renamed_statistic(tmp_path, body, header="query result:"):
    """A loaded MySQL `max` bundle whose value is renamed `stddev`, and that
    value's address."""
    from pietto._project.project_compiled_schema import (
        FIELDS,
        Record,
        content_pin,
        encode,
    )

    built = build_compiled(_nullable_ratio(tmp_path, body, header).artifact)
    (value,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "aggregate_value" and r.get("function") == "max"
    )
    values = list(value.values)
    values[FIELDS["aggregate_value"].index("function")] = "stddev"
    forged = Record(value.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (name, tuple(forged if r.address == forged.address else r for r in members))
            for name, members in built.root.description.members
        ),
    )
    raw = encode(description)
    root = load_compiled(
        raw,
        expected_pin=content_pin(raw),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    return root, forged.address


@pytest.mark.parametrize(
    "header,body,accepted",
    (
        ("query result:", "    select:\n        d = max(ratio)\n", True),
        (
            "query result:",
            "    group by key\n    select:\n        key\n        d = max(ratio)\n",
            False,
        ),
        (
            "query result:",
            "    select:\n        lo = min(ratio)\n        d = max(ratio)\n",
            False,
        ),
        (
            "query result:",
            "    where rid > 1\n    select:\n        d = max(ratio)\n",
            False,
        ),
        ("query result(low: Int):", "    select:\n        d = max(ratio)\n", False),
        ("query result:", "    select:\n        d = max(ratio)\n    limit 1\n", False),
    ),
)
def test_a_compiled_mysql_statistic_is_judged_by_its_records(
    tmp_path, header, body, accepted
):
    """A MySQL `max` bundle whose value is renamed `stddev` replays as the S05
    cell only where its records hold the cell's structure; renamed in a
    grouped, two-value, filtered or limited aggregate, or in a query that
    declares a header parameter it never reads, it stays refused."""
    from pietto._project.project_compiled_schema import CompiledError

    root, _ = _renamed_statistic(tmp_path, body, header)
    if not accepted:
        with pytest.raises(CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
            emit_compiled(root, ())
        return
    assert b"(SELECT STDDEV_SAMP(`s0`.`ratio value`) AS `c0` FROM" in (
        emit_compiled(root, ()).rendered.sql
    )


@pytest.mark.parametrize(
    "layer,code",
    (
        ("semantics", "COMPILED_SEMANTIC_AGGREGATE_ARGUMENT"),
        ("stage", "COMPILED_AGGREGATE_ARGUMENT"),
        ("emission", "COMPILED_EMISSION_AGGREGATE_ARGUMENT"),
    ),
)
def test_each_compiled_reader_refuses_a_renamed_statistic_on_its_own(
    tmp_path, monkeypatch, layer, code
):
    """With the cell check of every earlier compiled reader made to accept a
    grouped `max` bundle renamed `stddev`, the semantic verifier, the stage
    builder and the emission verifier each derive the cell from the records
    themselves and refuse it."""
    from pietto._project import project_completed_semantics as semantics
    from pietto._project import project_sql_emission_aggregation as grouping
    from pietto._project.project_compiled_schema import CompiledError

    root, forged = _renamed_statistic(
        tmp_path, "    group by key\n    select:\n        key\n        d = max(ratio)\n"
    )
    accept = lambda *args: forged  # noqa: E731
    if layer == "semantics":
        with monkeypatch.context() as patch:
            patch.setattr(semantics, "_spread_cell", accept)
            completed = semantics.derive_compiled_semantics(root, ())
        with pytest.raises(CompiledError, match=f"^{code}$"):
            semantics.verify_compiled_semantics(completed)
        return
    monkeypatch.setattr(semantics, "_spread_cell", accept)
    if layer == "emission":
        stage = grouping.build_compiled_stage

        def accepting_stage(*args):
            with monkeypatch.context() as inner:
                inner.setattr(grouping, "mysql_compiled_spread_cell", accept)
                return stage(*args)

        monkeypatch.setattr(grouping, "build_compiled_stage", accepting_stage)
    with pytest.raises(CompiledError, match=f"^{code}$"):
        emit_compiled(root, ())


@pytest.mark.parametrize("field", ("mode", "keys"))
def test_the_compiled_statistic_cell_needs_a_global_aggregate_without_keys(
    tmp_path, field
):
    """The compiled cell check reads the aggregate record's own mode and keys:
    the cell's records with only that stage made grouped, or keyed by the
    value's argument, leave the cell."""
    from pietto._project import project_sql_emission_aggregation as grouping
    from pietto._project.project_compiled_schema import FIELDS, Record

    root = build_compiled(
        _nullable_ratio(tmp_path, "    select:\n        d = stddev(ratio)\n").artifact
    ).root
    records = dict(root.records)
    entry = records[root.description.query]
    assert grouping.mysql_compiled_spread_cell(records, entry) is not None
    stage = records[records[entry.get("terminal")].get("input")]
    values = list(stage.values)
    values[FIELDS["aggregate"].index(field)] = (
        "grouped"
        if field == "mode"
        else records[stage.get("values")[0]].get("arguments")
    )
    records[stage.address] = Record(stage.address, tuple(values))
    assert grouping.mysql_compiled_spread_cell(records, entry) is None


@pytest.fixture(scope="module")
def inline_arguments_bundle(tmp_path_factory):
    """The PostgreSQL `inline_arguments` bundle, built once: each forgery
    below copies the records it changes and leaves the bundle as it is."""
    original = build(
        tmp_path_factory.mktemp("inline-arguments"),
        "postgres",
        "V_aggregate_blocked",
        "inline_arguments",
    )
    assert original.status == "VERIFIED" and original.artifact is not None
    return build_compiled(original.artifact)


@pytest.mark.parametrize("function", ("sum", "avg", "count"))
@pytest.mark.parametrize("forgery", ("literal", "constant_operation"))
def test_a_compiled_aggregate_that_reads_no_row_stays_refused(
    inline_arguments_bundle, function, forgery
):
    """A row expression argument opens on PostgreSQL; a forged argument that
    reads no row, the expression's own literal or that expression over its
    literal alone, stays refused."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Record,
        content_pin,
        encode,
    )

    built = inline_arguments_bundle
    (aggregate,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "aggregate_value" and r.get("function") == function
    )
    (operation,) = aggregate.get("arguments")
    (literal,) = (
        operand
        for operand in built.root.records[operation].get("operands")
        if operand.kind == "literal"
    )
    record, field, value = (
        (aggregate, "arguments", (literal,))
        if forgery == "literal"
        else (built.root.records[operation], "operands", (literal, literal))
    )
    values = list(record.values)
    values[FIELDS[record.address.kind].index(field)] = value
    forged = Record(record.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (name, tuple(forged if r.address == forged.address else r for r in members))
            for name, members in built.root.description.members
        ),
    )
    raw = encode(description)
    root = load_compiled(
        raw,
        expected_pin=content_pin(raw),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    with pytest.raises(CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
        emit_compiled(root, ())


def _forged_field(built, record, field, value):
    """``built``'s description with one field of ``record`` replaced."""
    values = list(record.values)
    values[compiled_schema.FIELDS[record.address.kind].index(field)] = value
    return _replaced(built.root.description, {record.address: tuple(values)})


def _argument_refused(built, description, detail="COMPILED_AGGREGATE_ARGUMENT"):
    with pytest.raises(compiled_schema.CompiledError, match=f"^{detail}$"):
        emit_compiled(_loaded(built, description), ())
    public = replace(built, compatibility=built.compatibility[-1])
    assert _load_refusal(public, compiled_schema.encode(description)) == (
        "PIE-R1004",
        detail,
    )


def _aggregate(built, function):
    (value,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "aggregate_value" and r.get("function") == function
    )
    return value


@pytest.mark.parametrize(
    "function,field,value",
    (
        ("sum", "function", "min"),
        ("sum", "function", "max"),
        ("count", "function", "count_distinct"),
        *(
            ("avg", "function", name)
            for name in ("median", "stddev", "variance", "pstdev")
        ),
        ("sum", "operator", ("binary", "%")),
        ("sum", "operator", ("binary", "/")),
    ),
)
def test_a_compiled_aggregate_argument_keeps_the_source_law(
    inline_arguments_bundle, function, field, value
):
    """A row expression argument loads only in a form compile_query admits
    for its aggregate: renamed to one that reads only a field (or, for
    `count_distinct`, a Text field's `lower`/`trim` chain), or with `%` or
    `/` under `sum`, the replay and load_bundle refuse it."""
    built = inline_arguments_bundle
    record = _aggregate(built, function)
    if field == "operator":
        record = built.root.records[record.get("arguments")[0]]
    _argument_refused(built, _forged_field(built, record, field, value))


def test_the_compiled_semantic_verifier_keeps_the_argument_law_on_its_own(
    inline_arguments_bundle, monkeypatch
):
    """With the derivation made to admit any argument, the independent
    semantic verifier still refuses a `min` of a row expression."""
    from pietto._project import project_completed_semantics as semantics

    built = inline_arguments_bundle
    forged = _forged_field(built, _aggregate(built, "sum"), "function", "min")
    with monkeypatch.context() as patch:
        patch.setattr(semantics, "_source_argument", lambda *args: True)
        completed = semantics.derive_compiled_semantics(_loaded(built, forged), ())
    with pytest.raises(
        compiled_schema.CompiledError,
        match="^COMPILED_SEMANTIC_AGGREGATE_ARGUMENT$",
    ):
        semantics.verify_compiled_semantics(completed)


@pytest.mark.parametrize(
    "item",
    (
        "s = sum(id * 2)",
        "c = count(id + 1)",
        'g = string_agg(text if id > 2 else "-", ",", order by id)',
        "n = sum(1 for o in group if o.id > 2)",
    ),
)
def test_a_compiled_aggregate_argument_never_reads_a_query_parameter(
    tmp_path, monkeypatch, item
):
    """compile_query refuses a query parameter in every aggregate argument
    (PIE-S2355). With the WHERE's parameter read and the argument's Int
    literal swapped, the replay and load_bundle refuse the bundle, and so
    does the independent semantic verifier after a derivation made to admit
    it."""
    from _pietto_sql_query_parameters import parameterized_case
    from pietto._project import project_completed_semantics as semantics

    body = (
        "query result(low: Int):\n    from rows\n    where id > low\n"
        f"    group by flag\n    select:\n        flag\n        {item}\n"
    )
    _, outcome = parameterized_case(tmp_path, "postgres", body)
    assert outcome.status == "VERIFIED", outcome.blockers
    built = build_compiled(outcome.artifact)
    records = built.root.description.records
    operations = tuple(r for r in records if r.address.kind == "operation")
    (parameter,) = (r.address for r in records if r.address.kind == "parameter_read")
    (where,) = (r for r in operations if parameter in r.get("operands"))
    ((holder, literal),) = (
        (r, o)
        for r in operations
        if r is not where
        for o in r.get("operands")
        if o.kind == "literal" and built.root.records[o].get("tag") == "Int"
    )

    def swapped(record, old, new):
        values = list(record.values)
        values[compiled_schema.FIELDS["operation"].index("operands")] = tuple(
            new if o == old else o for o in record.get("operands")
        )
        return tuple(values)

    forged = _replaced(
        built.root.description,
        {
            where.address: swapped(where, parameter, literal),
            holder.address: swapped(holder, literal, parameter),
        },
    )
    _argument_refused(built, forged)
    with monkeypatch.context() as patch:
        patch.setattr(semantics, "_reads_a_parameter", lambda *args: False)
        patch.setattr(semantics, "_source_argument", lambda *args: True)
        completed = semantics.derive_compiled_semantics(_loaded(built, forged), ())
    with pytest.raises(
        compiled_schema.CompiledError,
        match="^COMPILED_SEMANTIC_AGGREGATE_ARGUMENT$",
    ):
        semantics.verify_compiled_semantics(completed)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("operator", ("and", "or"))
def test_a_compiled_count_of_none_under_and_or_or_is_refused(
    tmp_path, target, operator
):
    """`count`'s argument law, which the replay restates
    (`_source_argument`), admits a `None` operand under `and` and `or`, as
    the semantic shape law does, while check refuses `count(flag and None)`
    (PIE-S2315). A bundle of `count(flag and True)` forged to read `None`
    in place of `True`, its site's reason a typed NULL's, is refused by the
    replay and load_bundle before that law, since a `None` under `and` or
    `or` has no typed context."""
    body = _AGG_QUERY + f"    select:\n        c = count(flag {operator} True)\n"
    built = build_compiled(_agg_build(tmp_path, target, body).artifact)
    (true,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "literal" and r.get("tag") == "Bool"
    )
    site = built.root.records[true.get("site")]
    reason = compiled_schema.FIELDS["site"].index("reason")
    null = compiled_schema.Address("null_literal", 0)

    def swapped(value):
        if value == true.address:
            return null
        return tuple(map(swapped, value)) if type(value) is tuple else value

    def forged(record):
        if record.address == true.address:
            return compiled_schema.Record(null, (site.address,))
        values = tuple(map(swapped, record.values))
        if record.address == site.address:
            values = (*values[:reason], "contextual_typed_null", *values[reason + 1 :])
        return compiled_schema.Record(record.address, values)

    description = replace(
        built.root.description,
        members=tuple(
            (name, tuple(map(forged, records)))
            for name, records in built.root.description.members
        ),
    )
    _argument_refused(built, description, "COMPILED_NULL_CONTEXT")


def _agg_build(directory, target, body):
    """The `inline_arguments` declarations with ``body`` as the query."""
    item = emission.fixture(target, "V_aggregate_blocked", "inline_arguments")
    head = item["source"].split("query result:")[0]
    _, original = emission.build_case(directory, head + body, item["contract"])
    assert original.status == "VERIFIED", original.blockers
    return original


_AGG_QUERY = "query result:\n    from agg\n"
_TEXT_COUNTS = (
    _AGG_QUERY + "    select:\n        c = count(lower(label))\n"
    "        d = count_distinct(lower(trim(label)))\n"
)


@pytest.mark.parametrize(
    "target,body",
    (
        ("postgres", _TEXT_COUNTS),
        ("mysql", _TEXT_COUNTS),
        (
            "postgres",
            _AGG_QUERY
            + '    select:\n        g = string_agg(lower(label), ",", order by rid)\n',
        ),
        *(
            (
                "postgres",
                _AGG_QUERY + f"    let t = {let}\n    select:\n        v = {item}\n",
            )
            for let, item in (
                ("value * 2", "min(t)"),
                ("value + 1", "max(t)"),
                ("value % 2", "min(t)"),
                ("5", "max(t)"),
                ("value * 2", "sum(t)"),
                ("value % 2", "count(t)"),
                ("lower(label)", "count_distinct(t)"),
                ("value", "count_distinct(t, key)"),
                ("upper(label)", 'string_agg(t, ",", order by rid)'),
                ("trim(label)", "string_agg(label, t, order by rid)"),
                ("value", "first(t, order by rid)"),
                ("value", "sum(t) window(order by rid)"),
                ("value", "lag(t) window(order by rid)"),
            )
        ),
        *(
            ("postgres", _AGG_QUERY + body)
            for body in (
                "    let a = value * 2\n    let t = a + 1\n    select:\n        v = sum(t)\n",
                "    let t = value * 2\n    where t > 0\n    select:\n        v = sum(t)\n",
                "    let t = value % 2\n    group by flag\n    select:\n        flag\n"
                "        v = max(t)\n",
                "    let t = value * 2\n    group by flag\n    select:\n        flag\n"
                "        v = avg(t)\n",
                "    let t = value % 2\n    select:\n        t\n"
                "        v = sum(value) window(order by rid)\n",
                "    let t = value % 2\n    select:\n        m = max(t)\n"
                "        n = sum(1 for o in group if o.rid > 0)\n"
                "        s = sum(o.value for o in group if o.rid > 0)\n"
                "        a = any(o.rid > 0 for o in group)\n"
                "        b = all(o.flag for o in group)\n"
                "        g = string_agg(label, lower(label), order by rid)\n",
            )
        ),
        *(
            (
                "mysql",
                _AGG_QUERY
                + f"    let t = lower(label)\n    select:\n        v = {f}(t)\n",
            )
            for f in ("count", "count_distinct")
        ),
        *(
            (target, _AGG_QUERY + f"    select:\n        v = {argument}\n")
            for target, argument in (
                *(
                    ("postgres", argument)
                    for argument in (
                        "sum(value + key)",
                        "sum(+value)",
                        "sum(-value)",
                        "avg(ratio * 1.5)",
                        "count(value % 2)",
                        "count(value - key)",
                        "count(value * key)",
                        "count(-value)",
                        "count(flag and flag)",
                        "count(flag or flag)",
                        "count(len(label) % 2)",
                        'string_agg(trim(label), ",", order by rid)',
                        'string_agg(label, ",", order by rid + 1)',
                    )
                ),
                ("mysql", "count(flag or flag)"),
            )
        ),
        *(
            (
                "postgres",
                "query a:\n    from agg\n    let t = value % 2\n    select:\n"
                "        t\n        rid\n"
                f"query result:\n    from a\n    select:\n        v = {item}\n",
            )
            for item in ("sum(t)", "sum(t) window(order by rid)")
        ),
    ),
)
def test_a_compiled_aggregate_argument_of_the_source_law_replays(
    tmp_path, target, body
):
    """Arguments compile_query admits replay as they were emitted: a Text
    field's `lower`/`trim` chain under `count` and `count_distinct`, any Text
    expression under `string_agg`, field arithmetic, signs and a Float
    literal under `sum` and `avg`, and arithmetic, signs, `and`, `or` and
    `len` under `count`, and an expression `order by` key of `string_agg`; a
    `let:` name of any value under `min` and `max`, of a value its law
    admits under the aggregates that read the value (through a chain of
    names, a WHERE and a GROUP BY too, and on MySQL), of any Text value as a
    whole `string_agg` delimiter, and of a field under a window; beside a
    computed `let:`, conditional counts and sums, tests of the group and a
    `string_agg` delimiter's operation over fields; a field that an earlier
    declaration computed with `let:`; with `upper`, which compile_query
    refuses there, the Text counts stay refused on both targets."""
    original = _agg_build(tmp_path, target, body)
    built = build_compiled(original.artifact)
    _compare(original.artifact, refinement=False, built=built)
    if body != _TEXT_COUNTS:
        return
    for function in ("count", "count_distinct"):
        call = built.root.records[_aggregate(built, function).get("arguments")[0]]
        _argument_refused(
            built, _forged_field(built, call, "operator", ("scalar_call", "upper"))
        )


def _let_port(built):
    """The one port of ``built`` that holds a computed `let:` value."""
    records = built.root.records
    (port,) = (
        r.address
        for r in built.root.description.records
        if r.address.kind == "port"
        and r.get("owner").kind == "row"
        and records[r.get("owner")].get("stage") == "let"
        and r.get("source").kind != "read"
    )
    return port


def _verifier_refuses(built, description, detail):
    """With the derivation made to read no `let:` value, the independent
    semantic verifier still refuses ``description``."""
    from pietto._project import project_completed_semantics as semantics

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(semantics, "_let_value", lambda records, address: address)
        completed = semantics.derive_compiled_semantics(_loaded(built, description), ())
    with pytest.raises(
        compiled_schema.CompiledError, match=f"^COMPILED_SEMANTIC_{detail}$"
    ):
        semantics.verify_compiled_semantics(completed)


_LET_SUM = _AGG_QUERY + "    let t = value * 2\n    select:\n        v = sum(t)\n"


@pytest.mark.parametrize(
    "target,body,old,new",
    (
        ("postgres", _LET_SUM, "*", "%"),
        ("postgres", _LET_SUM.replace("sum", "avg"), "*", "/"),
        (
            "postgres",
            _LET_SUM.replace("    select", "    let u = t\n    select").replace(
                "(t)", "(u)"
            ),
            "*",
            "%",
        ),
        (
            "postgres",
            _LET_SUM.replace("t = value * 2", "a = value * 2\n    let t = a + 1"),
            "*",
            "%",
        ),
        (
            "postgres",
            _LET_SUM.replace("    select", "    where t > 0\n    select"),
            "*",
            "%",
        ),
        (
            "postgres",
            _LET_SUM.replace("select:\n", "group by flag\n    select:\n        flag\n"),
            "*",
            "%",
        ),
        *(
            (
                target,
                _AGG_QUERY
                + f"    let t = lower(label)\n    select:\n        v = {f}(t)\n",
                "lower",
                "upper",
            )
            for target in ("postgres", "mysql")
            for f in ("count", "count_distinct")
        ),
    ),
)
def test_a_compiled_let_value_keeps_the_aggregate_argument_law(
    tmp_path, target, body, old, new
):
    """An aggregate that reads a `let:` name's value judges that value by its
    argument law: with the value edited into a form compile_query refuses
    there (PIE-S2315), such as `sum(t)` with `let t = value % 2`, the replay,
    load_bundle and the independent semantic verifier refuse the bundle,
    through a chain of names, a value that reads another `let:` value, a
    WHERE and a GROUP BY, and on MySQL."""
    built = build_compiled(_agg_build(tmp_path, target, body).artifact)
    (operation,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "operation" and r.get("operator")[1] == old
    )
    role = operation.get("operator")[0]
    forged = _forged_field(built, operation, "operator", (role, new))
    _argument_refused(built, forged)
    _verifier_refuses(built, forged, "AGGREGATE_ARGUMENT")


@pytest.fixture(scope="module")
def let_extremum_bundle(tmp_path_factory):
    """`min(t)` with `let t = value % 2`: `min` and `max` read a `let:` name
    as a field, whatever its value."""
    body = _AGG_QUERY + "    let t = value % 2\n    select:\n        v = min(t)\n"
    original = _agg_build(tmp_path_factory.mktemp("let-extremum"), "postgres", body)
    return build_compiled(original.artifact)


@pytest.mark.parametrize(
    "function",
    ("sum", "avg", "count_distinct", "median", "stddev", "variance", "pstdev"),
)
def test_a_compiled_let_name_is_a_field_only_for_min_and_max(
    let_extremum_bundle, function
):
    """Renamed from `min`, an aggregate that reads the `let:` name's value,
    or reads only a field, refuses `value % 2`, as compile_query does."""
    built = let_extremum_bundle
    _argument_refused(
        built, _forged_field(built, _aggregate(built, "min"), "function", function)
    )


@pytest.mark.parametrize(
    "let,item,function,index",
    (
        ("value % 2", "s = sum(value + 1)", "sum", 0),
        ("value % 2", "f = first(value, order by rid)", "first", 0),
        ("value % 2", "n = count_distinct(key, rid)", "count_distinct_tuple", 0),
        ("value % 2", "n = count_distinct(key, rid)", "count_distinct_tuple", 1),
        ("value % 2", "f = first(value, order by rid)", "first", "order"),
        ("rid * 2", "f = last(value, order by rid)", "last", "order"),
        (
            "value % 2",
            's = string_agg(label, ",", order by rid)',
            "string_agg",
            "order",
        ),
        ("value % 2", "n = sum(1 for o in group if o.rid > 0)", "filtered_count", 0),
        *(
            (
                "value % 2",
                "n = sum(o.value for o in group if o.rid > 0)",
                "filtered_sum",
                i,
            )
            for i in (0, 1)
        ),
        *(
            ("value % 2", f"n = {f}(o.rid > 0 for o in group)", "group_" + f, 0)
            for f in ("any", "all")
        ),
    ),
)
def test_a_compiled_read_of_a_computed_let_port_is_refused(
    tmp_path, let, item, function, index
):
    """A field read edited to read the port of a computed `let d = ...` is
    refused by the replay, load_bundle and the independent semantic verifier,
    as compile_query refuses each source form: inside the argument's own
    operation by the law for the value written in place (`sum(d + 1)` with
    `let d = value % 2`; PIE-S2315), as the whole argument by the law for
    `d`'s value (`first(d, ...)`, either column of `count_distinct(key, d)`
    with `let d = value % 2`), as the `order by` key of `first`, `last` or
    `string_agg` (PIE-S2104, PIE-S2333), and in the test or the summed field
    of a conditional count or sum and in the test of `any` or `all` over a
    group, whose generator reads only fields of its member (PIE-S2102,
    PIE-S2334)."""
    body = _AGG_QUERY + (
        f"    let d = {let}\n    select:\n        c = count(d)\n        {item}\n"
    )
    built = build_compiled(_agg_build(tmp_path, "postgres", body).artifact)
    forged = _forged_field(
        built, _field_read(built, function, index), "port", _let_port(built)
    )
    _argument_refused(built, forged)
    _verifier_refuses(built, forged, "AGGREGATE_ARGUMENT")


@pytest.mark.parametrize(
    "let,item,written,function,index",
    (
        ("value * 2", "s = sum(value + 1)", "s = sum(d + 1)", "sum", 0),
        ("value * 2", "s = avg(value * 2)", "s = avg(d * 2)", "avg", 0),
        (
            "trim(label)",
            "s = count_distinct(lower(label))",
            "s = count_distinct(lower(d))",
            "count_distinct",
            0,
        ),
        (
            "trim(label)",
            "s = string_agg(label, lower(label), order by rid)",
            "s = string_agg(label, lower(d), order by rid)",
            "string_agg",
            1,
        ),
    ),
)
def test_a_compiled_read_of_a_computed_let_port_inside_an_argument_loads(
    tmp_path, let, item, written, function, index
):
    """PL.48 (1): `sum`, `avg`, `count_distinct` and `string_agg` read a
    `let:` name inside their argument, a delimiter's operation included, as
    its value. A field read there edited to read the port of a computed
    `let d = ...` whose value their law admits written in place is the bundle
    compile_query writes for the source that reads `d` there: it loads
    through load_bundle and renders that source's SQL."""
    from pietto.execution import load_bundle

    head = _AGG_QUERY + f"    let d = {let}\n    select:\n        c = count(d)\n"
    built = build_compiled(
        _agg_build(tmp_path / "field", "postgres", head + f"        {item}\n").artifact
    )
    forged = _forged_field(
        built, _field_read(built, function, index), "port", _let_port(built)
    )
    source = _agg_build(tmp_path / "let", "postgres", head + f"        {written}\n")
    assert source.artifact is not None
    rendered = emit_compiled(_loaded(built, forged), ()).rendered.sql
    assert rendered == source.artifact.rendered.sql
    payload = compiled_schema.encode(forged)
    load_bundle(
        payload,
        expected_pin=compiled_schema.content_pin(payload),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility[-1],
    )


def test_a_compiled_let_read_inside_a_mysql_avg_argument_replays(tmp_path):
    """PL.48 (1) on MySQL: over an `INT` column, `avg(d + 1)` with
    `let d = value * 2` aggregates the `let:` column of its row stage, and its
    bundle replays as it was emitted. MySQL emits no `sum` of these `Int`
    values (PIE-B1004) and no `string_agg` (PIE-B1003)."""
    item = emission.fixture("mysql", "V_aggregate_blocked", "inline_arguments")
    contract = json.loads(item["contract"])
    (field,) = (f for f in contract["sources"][0]["fields"] if f["name"] == "value")
    field["representation"]["storage"] = {"kind": "my_int"}
    field["representation"]["domain"] = {
        "kind": "int_range",
        "min": "-2147483648",
        "max": "2147483647",
    }
    source = item["source"].split("query result:")[0] + (
        _AGG_QUERY + "    let d = value * 2\n    group by flag\n    select:\n"
        "        flag\n        a = avg(d + 1)\n"
    )
    _, original = emission.build_case(
        tmp_path, source, emission.encoded(contract).decode()
    )
    assert original.status == "VERIFIED", original.blockers
    _compare(original.artifact, refinement=False)


@pytest.mark.parametrize("let", ("lhs.id * 2", "lhs.id + r.id"))
def test_a_compiled_let_read_inside_an_argument_over_join_rows_replays(tmp_path, let):
    """PL.48 (1) over JOIN rows: a PostgreSQL project aggregates the `let:`
    column of its row stage for `sum(d + 1)` and `count(d + 1)`, with a
    value of one input or of both, and its bundle replays as it was emitted.
    MySQL emits neither over these `Int` rows (PIE-B1002)."""
    body = (
        "query result:\n    from lhs\n    let r = rhs\n"
        "    inner join r on lhs.id == r.id\n"
        f"    let d = {let}\n    group by lhs.key\n    select:\n"
        "        k = lhs.key\n        s = sum(d + 1)\n        c = count(d + 1)\n"
    )
    item = emission.labelled_join_witness("postgres", body)
    _, outcome = emission.build_case(tmp_path, item["source"], item["contract"])
    assert outcome.status == "VERIFIED", outcome.blockers
    _compare(outcome.artifact, refinement=False)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("test", ("o.flag", "o.flag is not None"))
def test_an_inner_join_on_null_test_replays_its_narrowing(tmp_path, target, test):
    """An INNER JOIN's `on` conjunct that is a nullable Bool field, or tests
    one with `is not None`, makes the field non-null; its bundle replays the
    narrowing from its own records as it was emitted."""
    item = emission.join_fixture(target, "W_join_shapes", "inner")
    body = (
        "query result:\n    from rows\n    let o = rows\n"
        f"    inner join o on rows.id == o.id and {test}\n"
        "    select:\n        a = rows.id\n        f = o.flag\n"
    )
    header = item["source"].split("query result:", 1)[0]
    _, outcome = emission.build_case(
        tmp_path, header + body, item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED", outcome.blockers
    columns = prepare_output(outcome.artifact).columns
    assert [c.realization.nullable for c in columns] == [False, False]
    _compare(outcome.artifact, refinement=False)


@pytest.mark.parametrize(
    "target,lets,item,old,new",
    (
        ("postgres", "d = value * 2", "s = sum(d + 1)", "*", "%"),
        ("postgres", "d = value * 2", "s = sum(d + 1)", "*", "/"),
        ("postgres", "d = value + 1", "s = avg(d * 2)", "+", "%"),
        ("postgres", "a = value * 2\n    let d = a + 1", "s = sum(d + 1)", "*", "%"),
        ("postgres", "d = value * 2", "c = count(d + 1)", "*", "/"),
        *(
            (target, "d = trim(label)", f"c = {f}(lower(d))", "trim", "upper")
            for target in ("postgres", "mysql")
            for f in ("count", "count_distinct")
        ),
    ),
)
def test_a_compiled_let_value_inside_an_aggregate_argument_keeps_its_law(
    tmp_path, target, lets, item, old, new
):
    """PL.48 (1): an aggregate that reads a `let:` name inside its argument
    judges the value written in place by its law. With the value edited into
    a form compile_query refuses there (PIE-S2315), such as `sum(d + 1)` with
    `let d = value % 2` or `count(lower(d))` with `let d = upper(label)`,
    through a chain of names and on MySQL, the replay, load_bundle and the
    independent semantic verifier refuse the bundle."""
    body = _AGG_QUERY + f"    let {lets}\n    select:\n        {item}\n"
    built = build_compiled(_agg_build(tmp_path, target, body).artifact)
    (operation,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "operation" and r.get("operator")[1] == old
    )
    role = operation.get("operator")[0]
    forged = _forged_field(built, operation, "operator", (role, new))
    _argument_refused(built, forged)
    _verifier_refuses(built, forged, "AGGREGATE_ARGUMENT")


@pytest.fixture(scope="module")
def let_inside_sum_bundle(tmp_path_factory):
    """`sum(d + 1)` with `let d = value * 2` (PL.48 (1))."""
    body = _AGG_QUERY + "    let d = value * 2\n    select:\n        s = sum(d + 1)\n"
    original = _agg_build(tmp_path_factory.mktemp("let-inside"), "postgres", body)
    return build_compiled(original.artifact)


@pytest.mark.parametrize(
    "function",
    ("min", "max", "median", "stddev", "variance", "pstdev", "count_distinct"),
)
def test_a_compiled_let_read_inside_an_argument_keeps_the_other_laws(
    let_inside_sum_bundle, monkeypatch, function
):
    """`min`, `max`, `median` and the variances and standard deviations read
    no `let:` name inside an argument and admit no operation, and
    `count_distinct` only a Text field's `lower` and `trim` chain
    (PIE-S2315): renamed from `sum`, `sum(d + 1)` with `let d = value * 2` is
    refused by the replay and load_bundle, and as `min` or `max`, whose result
    keeps its type, by the independent semantic verifier after a derivation
    made to admit any argument."""
    from pietto._project import project_completed_semantics as semantics

    built = let_inside_sum_bundle
    forged = _forged_field(built, _aggregate(built, "sum"), "function", function)
    _argument_refused(built, forged)
    if function not in ("min", "max"):
        return
    with monkeypatch.context() as patch:
        patch.setattr(semantics, "_source_argument", lambda *args: True)
        completed = semantics.derive_compiled_semantics(_loaded(built, forged), ())
    with pytest.raises(
        compiled_schema.CompiledError,
        match="^COMPILED_SEMANTIC_AGGREGATE_ARGUMENT$",
    ):
        semantics.verify_compiled_semantics(completed)


# `count` and `avg` may read a parameter through a `let:` name that is their
# whole argument, but not through one inside an operation, which in a bundle
# only the parameter guard refuses.
@pytest.mark.parametrize(
    "item",
    (
        "s = sum(d + id)",
        "c = count(d + 1)",
        "a = avg(d + 1)",
        "c = count(d * d)",
        "a = avg(3 * d)",
    ),
)
def test_a_compiled_let_read_inside_an_argument_never_reads_a_query_parameter(
    tmp_path, monkeypatch, item
):
    """compile_query refuses a query parameter inside an aggregate argument
    also through a `let:` name it reads there (PIE-S2355; `sum(d + id)`,
    `count(d + 1)`, `avg(d + 1)`, `count(d * d)` or `avg(3 * d)` with
    `let d = id * low`). With the WHERE's parameter read and the `let:`
    value's Int literal swapped, the replay and load_bundle refuse the
    bundle, and so does the independent semantic verifier after a
    derivation made to admit it."""
    from _pietto_sql_query_parameters import parameterized_case
    from pietto._project import project_completed_semantics as semantics

    body = (
        "query result(low: Int):\n    from rows\n    let d = id * 2\n"
        "    where id > low\n    group by flag\n    select:\n        flag\n"
        f"        {item}\n"
    )
    _, outcome = parameterized_case(tmp_path, "postgres", body)
    assert outcome.status == "VERIFIED", outcome.blockers
    built = build_compiled(outcome.artifact)
    records = built.root.description.records
    (parameter,) = (r.address for r in records if r.address.kind == "parameter_read")
    (where,) = (
        r
        for r in records
        if r.address.kind == "operation" and parameter in r.get("operands")
    )
    # The `let:` value is the operation that a row port carries, not one
    # inside the argument such as `3 * d`.
    carried = {r.get("source") for r in records if r.address.kind == "port"}
    (value,) = (
        r
        for r in records
        if r.address.kind == "operation"
        and r.address in carried
        and r.get("operator") == ("binary", "*")
        and any(o.kind == "literal" for o in r.get("operands"))
    )
    (literal,) = (o for o in value.get("operands") if o.kind == "literal")

    def swapped(record, old, new):
        values = list(record.values)
        values[compiled_schema.FIELDS["operation"].index("operands")] = tuple(
            new if o == old else o for o in record.get("operands")
        )
        return tuple(values)

    forged = _replaced(
        built.root.description,
        {
            where.address: swapped(where, parameter, literal),
            value.address: swapped(value, literal, parameter),
        },
    )
    _argument_refused(built, forged)
    with monkeypatch.context() as patch:
        patch.setattr(semantics, "_reads_a_parameter", lambda *args: False)
        completed = semantics.derive_compiled_semantics(_loaded(built, forged), ())
    with pytest.raises(
        compiled_schema.CompiledError,
        match="^COMPILED_SEMANTIC_AGGREGATE_ARGUMENT$",
    ):
        semantics.verify_compiled_semantics(completed)


@pytest.mark.parametrize(
    "let,delimiter",
    (('trim("x")', "upper(d)"), ('trim("x")', "d"), (None, 'upper("x")')),
)
def test_a_compiled_string_agg_delimiter_never_reads_a_query_parameter(
    tmp_path, monkeypatch, let, delimiter
):
    """compile_query refuses a query parameter in a `string_agg` delimiter,
    written in it or read through a `let:` name that is the whole delimiter
    or inside its operation (PIE-S2355). With the WHERE's Text parameter read
    and the delimiter's Text literal swapped, as `upper(d)` or `d` with
    `let d = trim(sep)` or `upper(sep)`, the replay and load_bundle refuse
    the bundle, and so does the independent semantic verifier after a
    derivation made to admit it."""
    from _pietto_sql_query_parameters import parameterized_case
    from pietto._project import project_completed_semantics as semantics

    body = (
        "query result(sep: Text):\n    from rows\n"
        + (f"    let d = {let}\n" if let else "")
        + "    where text != sep\n    group by flag\n    select:\n        flag\n"
        + f"        g = string_agg(text, {delimiter}, order by id)\n"
    )
    _, outcome = parameterized_case(tmp_path, "postgres", body)
    assert outcome.status == "VERIFIED", outcome.blockers
    built = build_compiled(outcome.artifact)
    records = built.root.description.records
    operations = tuple(r for r in records if r.address.kind == "operation")
    (parameter,) = (r.address for r in records if r.address.kind == "parameter_read")
    (where,) = (r for r in operations if parameter in r.get("operands"))
    ((holder, literal),) = (
        (r, o)
        for r in operations
        for o in r.get("operands")
        if o.kind == "literal" and built.root.records[o].get("tag") == "Text"
    )

    def swapped(record, old, new):
        values = list(record.values)
        values[compiled_schema.FIELDS["operation"].index("operands")] = tuple(
            new if o == old else o for o in record.get("operands")
        )
        return tuple(values)

    forged = _replaced(
        built.root.description,
        {
            where.address: swapped(where, parameter, literal),
            holder.address: swapped(holder, literal, parameter),
        },
    )
    _argument_refused(built, forged)
    with monkeypatch.context() as patch:
        patch.setattr(semantics, "_reads_a_parameter", lambda *args: False)
        patch.setattr(semantics, "_source_argument", lambda *args: True)
        completed = semantics.derive_compiled_semantics(_loaded(built, forged), ())
    with pytest.raises(
        compiled_schema.CompiledError,
        match="^COMPILED_SEMANTIC_AGGREGATE_ARGUMENT$",
    ):
        semantics.verify_compiled_semantics(completed)


def _field_read(built, function, index):
    """The read of ``function``'s argument ``index`` or of its one
    `order by` key, or the one read below that operation."""
    aggregate = _aggregate(built, function)
    if index == "order":
        (order,) = aggregate.get("order_by")
        argument = built.root.records[order].get("value")
    else:
        argument = aggregate.get("arguments")[index]
    if argument.kind == "operation":
        (argument,) = (
            o for o in built.root.records[argument].get("operands") if o.kind == "read"
        )
    return built.root.records[argument]


@pytest.mark.parametrize(
    "let,item,function,index",
    (
        ("rid", "n = sum(1 for o in group if o.rid > 0)", "filtered_count", 0),
        *(
            (
                "value",
                "n = sum(o.value for o in group if o.value > 0)",
                "filtered_sum",
                i,
            )
            for i in (0, 1)
        ),
        ("rid", "n = all(o.rid > 0 for o in group)", "group_all", 0),
        ("value", "m = median(value)", "median", 0),
        ("label", "s = string_agg(label, lower(label), order by rid)", "string_agg", 1),
    ),
)
def test_a_compiled_read_of_an_alias_let_port_loads(
    tmp_path, let, item, function, index
):
    """compile_query reads no `let:` name in a generator (PIE-S2102,
    PIE-S2334) or as the whole argument of `median`, which reads no name by
    value (PIE-S2315), but the port of an alias `let d = <field>` carries
    that field's value as the stage's own port of the field does: a read of
    the field edited to read it still loads through load_bundle and emits,
    as a known equivalence (`median(d)` with `let d = value` as
    `median(value)`). Inside a `string_agg` delimiter's operation the name
    is its value (PL.48 (1)), so there the edit is an admitted read."""
    from pietto.execution import load_bundle

    body = _AGG_QUERY + (
        f"    let d = {let}\n    select:\n        c = count(d)\n        {item}\n"
    )
    built = build_compiled(_agg_build(tmp_path, "postgres", body).artifact)
    records = built.root.records
    (stage,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "row" and r.get("stage") == "let"
    )
    alias = stage.get("outputs")[-1]
    read = _field_read(built, function, index)
    # The alias is a second port of the field that the read reads.
    field = records[records[read.get("port")].get("source")].get("port")
    assert read.get("port") != alias
    assert records[records[alias].get("source")].get("port") == field
    forged = _forged_field(built, read, "port", alias)
    emit_compiled(_loaded(built, forged), ())
    payload = compiled_schema.encode(forged)
    load_bundle(
        payload,
        expected_pin=compiled_schema.content_pin(payload),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility[-1],
    )


_GROUPED_LET = (
    "    let d = value % 2\n    group by d, rid\n    select:\n        d\n"
    "        rid\n        s = sum(value)\n"
)


@pytest.mark.parametrize(
    "call",
    (
        "sum(value)",
        "min(value)",
        "lag(value)",
        "first_value(value)",
        *(f"{f}(s)" for f in ("sum", "lag", "first_value")),
    ),
)
def test_a_compiled_window_value_never_reads_a_let_value(tmp_path, call):
    """compile_query reads a window's value only from a field (PIE-S2103,
    PIE-S2104), or a `let:` name of one except under `min` and `max`, and
    the replay reads it only from a field, or an alias `let:` name, which
    reads as the field it renames. Edited to read the port of
    `let d = value % 2`, or from an aggregate output `s` to the GROUP BY key
    that carries that value on (`lag(d)` with `group by d` is PIE-S2104,
    `sum(d)` PIE-S2102), the window is refused by the replay, load_bundle and
    the independent semantic verifier."""
    grouped = call.endswith("(s)")
    head = (
        _GROUPED_LET if grouped else "    let d = value % 2\n    select:\n        d\n"
    )
    body = _AGG_QUERY + head + f"        v = {call} window(order by rid)\n"
    built = build_compiled(_agg_build(tmp_path, "postgres", body).artifact)
    records = built.root.records
    (window,) = (
        r for r in built.root.description.records if r.address.kind == "window_value"
    )
    ((_, argument),) = (a for a in window.get("arguments") if a[0] == "value")
    read = records[argument]
    port = _let_port(built)
    if grouped:
        (port,) = (
            key
            for key in records[read.get("use")].get("ports")
            if records[key].get("source").kind == "read"
            and records[records[key].get("source")].get("port") == port
        )
    forged = _forged_field(built, read, "port", port)
    _argument_refused(built, forged, "COMPILED_WINDOW_ARGUMENT")
    _verifier_refuses(built, forged, "WINDOW_ARGUMENT")


@pytest.mark.parametrize(
    "body",
    (
        "    group by key, rid\n    select:\n        key\n        rid\n"
        "        s = sum(value)\n"
        "        w = lag(key) window(partition by key order by rid)\n"
        "        x = sum(key) window(order by key, rid)\n",
        _GROUPED_LET + "        w = lag(s) window(order by rid)\n"
        "        x = sum(s) window(order by rid)\n"
        "        y = first_value(s) window(order by rid)\n",
        "    let d = value % 2\n    group by d, key, rid\n    select:\n        d\n"
        "        key\n        rid\n        s = sum(value)\n"
        "        w = lag(key) window(partition by key order by rid)\n"
        "        x = sum(s) window(order by key, rid)\n    order by:\n        d\n",
    ),
)
def test_a_compiled_window_beside_a_group_key_replays(tmp_path, body):
    """compile_query admits a window that reads a field GROUP BY key or an
    aggregate output, in its value, partition or order, also in a statement
    grouped and ordered by a computed `let:` value, which it reads in no
    window (PIE-S2102, PIE-S2103, PIE-S2104): each replays as it was emitted
    and loads through load_bundle."""
    from pietto.execution import load_bundle

    original = _agg_build(tmp_path, "postgres", _AGG_QUERY + body)
    assert original.artifact is not None
    built = build_compiled(original.artifact)
    replayed = emit_compiled(_loaded(built), ())
    assert replayed.rendered.sql == original.artifact.rendered.sql
    load_bundle(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility[-1],
    )


@pytest.mark.parametrize("item", ("count(t)", "avg(t)", "min(t)", "max(t)"))
def test_a_compiled_let_of_a_query_parameter_keeps_its_aggregates(tmp_path, item):
    """compile_query admits a `let:` value that reads a query parameter only
    as the whole argument of `count`, `avg`, `min` or `max` (PIE-S2355): each
    replays as it was emitted, and renamed `sum` it is refused by the replay,
    load_bundle and the independent semantic verifier."""
    from _pietto_sql_query_parameters import parameterized_case

    body = (
        "query result(low: Int):\n    from rows\n    let t = id * low\n"
        f"    select:\n        v = {item}\n"
    )
    _, outcome = parameterized_case(tmp_path, "postgres", body)
    assert outcome.status == "VERIFIED", outcome.blockers
    built = build_compiled(outcome.artifact)
    _compare(outcome.artifact, refinement=False, built=built)
    if item == "min(t)":
        forged = _forged_field(built, _aggregate(built, "min"), "function", "sum")
        _argument_refused(built, forged)
        _verifier_refuses(built, forged, "AGGREGATE_ARGUMENT")


def test_the_compiled_argument_law_is_the_semantic_one():
    """`_source_argument` restates
    `is_supported_semantic_aggregate_argument_expression` form by form. For
    each aggregate the records name (the filtered ones and the distinct-tuple
    count aside), each argument type that aggregate takes from a field, and
    each form up to depth two over a field, an Int, Float, Text and Bool
    literal, `None` and an Int, Float and Text query parameter, with signs,
    `not`, arithmetic, `and`, `or`, a comparison and calls, the two laws
    agree on the form written as the argument and, under the aggregates that
    read a `let:` name's value and `min` and `max`, which read the name as a
    field, on the form as the value of a `let:` name, and with a `let:` name
    in place of any one operand of the form at any depth, or of both operands
    of a binary form, whose value that operand is:
    `count`, `count_distinct`, `sum`, `avg`, `string_agg`, `first` and
    `last` read it as that value (PL.48 (1)), `min` and `max` read no name
    inside an argument. Where a parameter may be read at all is PIE-S2355's
    law (`_reads_a_parameter`), not this one."""
    from types import SimpleNamespace

    from pietto import ast_nodes as ast
    from pietto._project import project_completed_semantics as semantics
    from pietto._project import project_sql_emission_aggregation as grouping
    from pietto.semantic.aggregates import (
        LET_EXPANDABLE_AGGREGATE_ARGUMENT_NAMES,
        is_supported_semantic_aggregate_argument,
        is_supported_semantic_aggregate_argument_expression,
    )
    from pietto.semantic.model import (
        EffectiveNullability,
        ResolvedType,
        TypeKind,
        ValueType,
    )

    Address, Record = compiled_schema.Address, compiled_schema.Record
    span = ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    field = ast.NameExpr(name="x", span=span)
    leaves = (
        field,
        *(ast.LiteralExpr(value=v, span=span) for v in (2, 1.5, "a", True, None)),
        *(
            ast.ParameterRefExpr(
                name="p",
                ordinal=0,
                type_name=tag,
                nullability=ast.Nullability.NULLABLE,
                span=span,
            )
            for tag in ("Int", "Float", "Text")
        ),
    )

    def call(name, *arguments):
        return ast.CallExpr(
            callee=ast.NameExpr(name=name, span=span), arguments=arguments, span=span
        )

    def binary(left, operator, right):
        kind = ast.ComparisonExpr if operator == "==" else ast.BinaryExpr
        return kind(left=left, operator=operator, right=right, span=span)

    depth_one = (
        *(
            ast.UnaryExpr(operator=o, operand=leaf, span=span)
            for o in ("+", "-", "not")
            for leaf in leaves
        ),
        *(
            binary(left, o, right)
            for o in ("+", "-", "*", "/", "%", "and", "or", "==")
            for left in leaves
            for right in leaves
        ),
        *(
            call(n, leaf)
            for n in ("lower", "trim", "len", "upper", "abs")
            for leaf in leaves
        ),
        call("lower", field, field),
    )
    forms = (
        *leaves,
        *depth_one,
        *(
            wrapped
            for form in depth_one
            for wrapped in (
                ast.UnaryExpr(operator="-", operand=form, span=span),
                binary(field, "*", form),
                binary(form, "%", leaves[1]),
                call("len", form),
            )
        ),
    )

    declaration, row = Address("declaration", 0), Address("row", 0)
    aggregate, use = Address("aggregate", 0), Address("use", 0)
    port, let_port = Address("port", 0), Address("port", 1)
    tags = {int: "Int", float: "Float", str: "Text", bool: "Bool"}

    def records_of(expression, records):
        """The address of ``expression`` in ``records``, which it extends."""
        if isinstance(expression, ast.NameExpr):
            read = let_port if expression.name == "t" else port
            kind, values = "read", (read, use, "value")
        elif isinstance(expression, ast.ParameterRefExpr):
            parameter = Address("parameter", len(records))
            records[parameter] = Record(
                parameter, (declaration, 0, "p", expression.type_name, True, None)
            )
            kind, values = "parameter_read", (parameter,)
        elif isinstance(expression, ast.LiteralExpr) and expression.value is None:
            kind, values = "null_literal", (None,)
        elif isinstance(expression, ast.LiteralExpr):
            value: Any = expression.value
            tag = tags[type(value)]
            kind, values = "literal", (tag, compiled_schema.Scalar(tag, value), None)
        else:
            if isinstance(expression, ast.UnaryExpr):
                operator = (
                    ("not", "not")
                    if expression.operator == "not"
                    else ("unary", expression.operator)
                )
                children = (expression.operand,)
            elif isinstance(expression, ast.CallExpr):
                assert isinstance(expression.callee, ast.NameExpr)
                operator = ("scalar_call", expression.callee.name)
                children = expression.arguments
            else:
                assert isinstance(expression, (ast.BinaryExpr, ast.ComparisonExpr))
                role = "comparison" if expression.operator == "==" else "binary"
                operator = (role, expression.operator)
                children = (expression.left, expression.right)
            operands = tuple(records_of(child, records) for child in children)
            kind, values = "operation", (operator, operands, None, None)
        address = Address(kind, len(records))
        records[address] = Record(address, values)
        return address

    def argument(function, form, value_type, *, let, inner=None):
        records = {
            aggregate: Record(aggregate, (declaration, *(None,) * 8)),
            use: Record(use, (aggregate, row, 0, ())),
            port: Record(port, (Address("source", 0), 0, "x", None, None)),
            row: Record(row, (declaration, None, None, "let", (), None, (), None)),
        }
        if inner is not None:
            value = records_of(inner, records)
            records[let_port] = Record(let_port, (row, 0, "t", value, None))
        address = records_of(form, records)
        if let:
            records[let_port] = Record(let_port, (row, 0, "t", address, None))
            address = Address("read", len(records))
            records[address] = Record(address, (let_port, use, "value"))
        fact = SimpleNamespace(address=address, value_type=value_type)
        return semantics._source_argument(records, function, fact)

    functions = sorted(
        set(grouping.SPELLING) - grouping.FILTERED_FUNCTIONS - {"count_distinct_tuple"}
    )
    value_types = tuple(
        ValueType(ResolvedType(name, TypeKind.BUILTIN), EffectiveNullability.NULLABLE)
        for name in ("Int", "Float", "Decimal", "Text", "Bool", "Date")
    )
    let_name = ast.NameExpr(name="t", span=span)

    def children(form):
        """Each (child, form with that child replaced by a given one)."""
        if isinstance(form, ast.UnaryExpr):
            yield form.operand, lambda child: replace(form, operand=child)
        elif isinstance(form, ast.CallExpr):
            for i, argument in enumerate(form.arguments):
                yield (
                    argument,
                    lambda child, i=i: replace(
                        form,
                        arguments=(
                            *form.arguments[:i],
                            child,
                            *form.arguments[i + 1 :],
                        ),
                    ),
                )
        elif isinstance(form, (ast.BinaryExpr, ast.ComparisonExpr)):
            yield form.left, lambda child: replace(form, left=child)
            yield form.right, lambda child: replace(form, right=child)

    def operands_named(form):
        """Each (form with an operand at any depth written as `t`, that
        operand), and each binary form with both operands written as `t`,
        the left one's value."""
        for child, rebuilt in children(form):
            yield rebuilt(let_name), child
            for named, operand in operands_named(child):
                yield rebuilt(named), operand
        if isinstance(form, (ast.BinaryExpr, ast.ComparisonExpr)):
            yield replace(form, left=let_name, right=let_name), form.left

    differences = []
    for function in functions:
        for value_type in value_types:
            if not is_supported_semantic_aggregate_argument(function, value_type):
                continue
            for form in forms:
                cases = [
                    (
                        False,
                        is_supported_semantic_aggregate_argument_expression(
                            function, form, value_type
                        ),
                    )
                ]
                if function in LET_EXPANDABLE_AGGREGATE_ARGUMENT_NAMES | {"min", "max"}:
                    cases.append(
                        (
                            True,
                            is_supported_semantic_aggregate_argument_expression(
                                function,
                                let_name,
                                value_type,
                                let_expansions={"t": form},
                            ),
                        )
                    )
                for let, expected in cases:
                    if argument(function, form, value_type, let=let) != expected:
                        name = value_type.resolved_type.name
                        differences.append((function, name, let, form))
                if function not in LET_EXPANDABLE_AGGREGATE_ARGUMENT_NAMES | {
                    "min",
                    "max",
                }:
                    continue
                for named, operand in operands_named(form):
                    expected = is_supported_semantic_aggregate_argument_expression(
                        function, named, value_type, let_expansions={"t": operand}
                    )
                    observed = argument(
                        function, named, value_type, let=False, inner=operand
                    )
                    if observed != expected:
                        name = value_type.resolved_type.name
                        differences.append((function, name, "inner", named))
    assert not differences, differences[:5]
    assert len(forms) > 3000


def test_a_compiled_source_without_fields_is_refused(inline_arguments_bundle):
    """A source with no field, whose stages would render an empty column
    list, is refused before any rendering."""
    built = inline_arguments_bundle
    (source,) = (
        r for r in built.root.description.records if r.address.kind == "source"
    )
    payload = compiled_schema.encode(_forged_field(built, source, "fields", ()))
    public = replace(built, compatibility=built.compatibility[-1])
    assert _load_refusal(public, payload) == ("PIE-R1008", "COMPILED_SOURCE_FIELDS")


_CONDITIONAL_BODY = (
    "table result:\n    from rows\n    group by flag\n    select:\n"
    "        flag\n        n = sum(1 for o in group if o.id > 2)\n"
    '        s = sum(o.id for o in group if o.text == "a")\n'
)


@pytest.fixture(scope="module")
def conditional_original(tmp_path_factory):
    """The PostgreSQL conditional count and sum, built once: the replay and
    each forgery below read the artifact and leave it as it is."""
    item = emission.fixture("postgres", "T_row_direct", "table_preserve")
    source = item["source"].split("table result:", 1)[0] + _CONDITIONAL_BODY
    checked, original = emission.build_case(
        tmp_path_factory.mktemp("conditional"),
        source,
        item["contract"],
        item["policy"],
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    return original


def test_postgresql_conditional_count_and_sum_replay_from_compiled_input(
    conditional_original,
):
    """COUNT(CASE WHEN test THEN 1 END) and the COALESCE'd checked SUM of a
    conditional sum replay from compiled input with the sum's R13 evidence."""
    candidate = _compare(conditional_original.artifact, refinement=False)
    assert b"COUNT(CASE WHEN (" in candidate.rendered.sql
    assert b"COALESCE(CAST(SUM(CASE WHEN (" in candidate.rendered.sql
    assert [
        r.evidence for r in candidate.generated_requirements if r.kind == "aggregate"
    ] == [(), ("target_checked_signed64_narrowing",)]


@pytest.mark.parametrize(
    ("function", "forgery", "error"),
    (
        ("filtered_sum", "swapped", "COMPILED_AGGREGATE_SIGNATURE"),
        ("filtered_count", "int_test", "COMPILED_AGGREGATE_ARGUMENT"),
    ),
)
def test_a_compiled_conditional_aggregate_keeps_its_signature(
    conditional_original, function, forgery, error
):
    """A conditional sum reads one direct field, then its test; a conditional
    count's one argument is a Bool test: a forged bundle that breaks either is
    refused."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Record,
        content_pin,
        encode,
    )

    built = build_compiled(conditional_original.artifact)
    records = {
        r.get("function"): r
        for r in built.root.description.records
        if r.address.kind == "aggregate_value"
    }
    field, test = records["filtered_sum"].get("arguments")
    record = records[function]
    values = list(record.values)
    values[FIELDS[record.address.kind].index("arguments")] = (
        (test, field) if forgery == "swapped" else (field,)
    )
    forged = Record(record.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (name, tuple(forged if r.address == forged.address else r for r in members))
            for name, members in built.root.description.members
        ),
    )
    raw = encode(description)
    with pytest.raises(CompiledError, match=f"^{error}$"):
        emit_compiled(
            load_compiled(
                raw,
                expected_pin=content_pin(raw),
                accepted_producer=built.producer,
                accepted_compatibility=built.compatibility,
            ),
            (),
        )


_GROUP_TEST_BODY = (
    "table result:\n    from rows\n    group by flag\n    select:\n"
    "        flag\n        a = all(o.id > 2 for o in group)\n"
    '        b = any(o.text == "a" for o in group)\n'
    "        s = sum(o.id for o in group if o.id > 2)\n"
)


@pytest.fixture(scope="module")
def group_test_original(tmp_path_factory):
    """The PostgreSQL `all` and `any` of a group, built once: the replay and
    each forgery below read the artifact and leave it as it is."""
    item = emission.fixture("postgres", "T_row_direct", "table_preserve")
    source = item["source"].split("table result:", 1)[0] + _GROUP_TEST_BODY
    checked, original = emission.build_case(
        tmp_path_factory.mktemp("group-test"),
        source,
        item["contract"],
        item["policy"],
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    return original


def test_postgresql_group_tests_replay_from_compiled_input(group_test_original):
    """`all` and `any` of a group, a count of the test compared with 0,
    replay from compiled input with no R13 evidence."""
    candidate = _compare(group_test_original.artifact, refinement=False)
    sql = candidate.rendered.sql
    assert b"(COUNT(CASE WHEN (" in sql
    assert b" THEN NULL ELSE 1 END) = 0)" in sql
    assert b" THEN 1 END) > 0)" in sql
    assert [
        r.evidence for r in candidate.generated_requirements if r.kind == "aggregate"
    ] == [(), (), ("target_checked_signed64_narrowing",)]


@pytest.mark.parametrize(
    ("function", "forgery", "error"),
    (
        ("group_any", "two", "COMPILED_AGGREGATE_SIGNATURE"),
        ("group_all", "int_test", "COMPILED_AGGREGATE_ARGUMENT"),
    ),
)
def test_a_compiled_group_test_keeps_its_signature(
    group_test_original, function, forgery, error
):
    """A test of the group reads one Bool test: a forged bundle with two
    arguments or an Int one is refused."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Record,
        content_pin,
        encode,
    )

    built = build_compiled(group_test_original.artifact)
    records = {
        r.get("function"): r
        for r in built.root.description.records
        if r.address.kind == "aggregate_value"
    }
    field, test = records["filtered_sum"].get("arguments")
    record = records[function]
    values = list(record.values)
    values[FIELDS[record.address.kind].index("arguments")] = (
        (field, test) if forgery == "two" else (field,)
    )
    forged = Record(record.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (name, tuple(forged if r.address == forged.address else r for r in members))
            for name, members in built.root.description.members
        ),
    )
    raw = encode(description)
    with pytest.raises(CompiledError, match=f"^{error}$"):
        emit_compiled(
            load_compiled(
                raw,
                expected_pin=content_pin(raw),
                accepted_producer=built.producer,
                accepted_compatibility=built.compatibility,
            ),
            (),
        )


def test_postgresql_median_and_quantile_replay_from_compiled_input(tmp_path):
    """PERCENTILE_CONT, its float8 order cast, the fixed median fraction and
    the quantile's literal fraction replay from compiled input."""
    item = emission.fixture("postgres", "T_row_direct", "table_preserve")
    source = item["source"].split("table result:", 1)[0] + (
        "table result:\n    from rows\n    group by flag\n    select:\n"
        "        flag\n        middle = median(id)\n"
        "        high = quantile(id, 0.9)\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    candidate = _compare(original.artifact, refinement=False)
    assert candidate.rendered.sql.count(b"PERCENTILE_CONT(") == 2
    assert b"PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY CAST(" in (
        candidate.rendered.sql
    )
    assert b"PERCENTILE_CONT(CAST('0.9' AS pg_catalog.float8))" in (
        candidate.rendered.sql
    )


@pytest.mark.parametrize("grouped", [True, False])
def test_postgresql_first_and_last_replay_from_compiled_input(tmp_path, grouped):
    """The ordered ARRAY_AGG element, `last`'s flipped directions and a result
    that may be None only without GROUP BY replay from compiled input."""
    item = emission.fixture("postgres", "T_row_direct", "table_preserve")
    keys = (
        "    group by flag\n    select:\n        flag\n"
        if grouped
        else ("    select:\n")
    )
    source = item["source"].split("table result:", 1)[0].replace(
        "    ratio: Float\n", "    ratio: Float\n    row_key = unique(id)\n", 1
    ) + (
        "table result:\n    from rows\n"
        + keys
        + "        f = first(text, order by ratio desc, id)\n"
        "        l = last(money, order by id)\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    candidate = _compare(original.artifact, refinement=False)
    assert candidate.rendered.sql.count(b"(ARRAY_AGG(") == 2
    assert b'"s0"."order.id" DESC))[1]' in candidate.rendered.sql


def test_postgresql_quantile_over_join_rows_replays_from_compiled_input(tmp_path):
    """A quantile over LEFT JOIN rows keeps its literal fraction beside the
    joined argument in compiled input."""
    item = emission.fixture("postgres", "Z_aggregate_joined", "left_nullable")
    source = item["source"].split("query result:", 1)[0] + (
        "query result:\n    from keys\n    let r = agg\n"
        "    left join r on keys.rid == r.rid\n"
        "    group by:\n        keys.rid\n    select:\n        k = keys.rid\n"
        "        q = quantile(r.rid, 0.75)\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    candidate = _compare(original.artifact, refinement=False)
    assert b"PERCENTILE_CONT(CAST('0.75' AS pg_catalog.float8))" in (
        candidate.rendered.sql
    )


@pytest.mark.parametrize(
    "arguments", ["keys.label, r.rid, r.label", "keys.label, lb, r.rid"]
)
def test_postgresql_count_distinct_tuple_over_join_rows_replays(tmp_path, arguments):
    """A distinct-tuple count over LEFT JOIN rows keeps each field's read, one
    from each input, a `let:` name of a field in any position included, in
    compiled input."""
    item = emission.fixture("postgres", "Z_aggregate_joined", "left_nullable")
    source = item["source"].split("query result:", 1)[0] + (
        "query result:\n    from keys\n    let r = agg\n"
        "    left join r on keys.rid == r.rid\n    let lb = r.label\n"
        "    group by:\n        keys.rid\n    select:\n        k = keys.rid\n"
        f"        d = count_distinct({arguments})\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    candidate = _compare(original.artifact, refinement=False)
    assert candidate.rendered.sql.count(b" IS NOT NULL THEN ROW(") == 1


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_uuid_order_replays_from_compiled_input(tmp_path, target):
    """Q3: a UUID comparison and window and result ORDER keys replay from
    compiled input and prepare as a live template."""
    checked, original = emission.temporal_case(
        tmp_path,
        target,
        "    from rows\n    where u < u or u <= u <= u\n    select:\n"
        "        key = u\n        r = row_number() window(order by u desc)\n"
        "    order by u\n",
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    assert original.artifact is not None
    _compare(original.artifact, refinement=False)
    assert (
        prepare_live_template(original.artifact).artifact.rendered.sql
        == original.artifact.rendered.sql
    )
    # The R2 refinement page orders Int, Bool, Text and Decimal coordinates
    # only; it refuses a UUID key, as it refuses a Timestamp one.
    with pytest.raises(ValueError, match="^REFINEMENT_COMPARISON_DOMAIN$"):
        _compare_refinement(original.artifact)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "body",
    (
        "    let k = key\n    group by k\n    select:\n        k\n"
        "        n = count()\n",
        "    let k = key\n    group by key\n    select:\n        x = k\n"
        "        n = count()\n    order by k\n",
    ),
    ids=("let_key", "field_key_ordered"),
)
def test_a_let_that_renames_a_key_field_replays_from_compiled_input(
    tmp_path, target, body, monkeypatch
):
    """H3 (4): a `let` that renames a GROUP BY key's field, selected by its
    name or as another output's whole value, replays from compiled input, and
    its public bundle loads and renders the emitted SQL."""
    python_route(monkeypatch)
    from pietto.compiler import compile_sql
    from pietto.execution import compile_query, export_bundle, load_bundle

    item = emission.fixture(target, "V_aggregate_blocked", "inline_arguments")
    source = item["source"].split("query result:", 1)[0] + (
        "query result:\n    from agg\n" + body
    )
    checked, original = emission.build_case(
        tmp_path / "build", source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    assert original.artifact is not None
    _compare(original.artifact, refinement=False)
    directory = tmp_path / "project"
    directory.mkdir()
    (directory / "pietto.toml").write_text(emission.CONFIG, encoding="utf-8")
    (directory / "main.pietto").write_text(source, encoding="utf-8")
    (directory / "contract.json").write_text(item["contract"], encoding="utf-8")
    selection = dict(
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy="preserve",
    )
    result = compile_sql(str(directory), **selection)
    assert result.status == "VERIFIED", result.document
    bundle = export_bundle(compile_query(directory, **selection))
    loaded = load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    sql = json.loads(result.document)["sql"]
    assert loaded._template.artifact.rendered.sql.decode() == sql
    assert sql == original.artifact.rendered.sql.decode()


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "body",
    (
        "    from rows\n    group by id\n    select:\n        key = id\n"
        "        first = min(ts)\n        last = max(d2)\n",
        "    from rows\n    where id < 0\n    select:\n"
        "        first = min(ts2)\n        last = max(d)\n",
    ),
    ids=("grouped", "filtered_global"),
)
def test_temporal_extrema_replay_from_compiled_input(tmp_path, target, body):
    """MIN/MAX of a Timestamp and a Date replay from compiled input and
    prepare as a live template on both targets."""
    checked, original = emission.temporal_case(tmp_path, target, body)
    assert checked.verified and original.status == "VERIFIED", original.blockers
    assert original.artifact is not None
    _compare(original.artifact, refinement=False)
    assert (
        prepare_live_template(original.artifact).artifact.rendered.sql
        == original.artifact.rendered.sql
    )


@pytest.mark.parametrize(
    "target,variant",
    (
        ("postgres", "fo_ascending"),
        ("postgres", "fg_ratio"),
        ("postgres", "fd_rows"),
        ("postgres", "fi_all"),
        ("postgres", "fj_inner"),
        ("postgres", "fx_any"),
        ("postgres", "fc_rows"),
        ("mysql", "fc_rows"),
        ("mysql", "fc_where"),
        ("mysql", "fw_windows"),
        ("mysql", "fo_ascending"),
    ),
)
def test_float_equality_and_order_replay_from_compiled_input(tmp_path, target, variant):
    """Lane E: Float ORDER, GROUP BY, DISTINCT, INTERSECT, JOIN and correlated
    equalities and literal comparisons replay (MySQL Float ORDER too); R2
    refuses a Float coordinate, as it refuses a UUID one; the live template
    renders the same SQL."""
    original = build(tmp_path, target, emission.FLOAT_CASE, variant)
    assert original.status == "VERIFIED" and original.artifact is not None
    _compare(original.artifact, refinement=False)
    _live(original.artifact)
    if variant == "fo_ascending":
        with pytest.raises(ValueError, match="^REFINEMENT_COMPARISON_DOMAIN$"):
            _compare_refinement(original.artifact)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_compiled_float_equality_of_two_row_reads_is_refused_on_mysql(
    tmp_path, target, monkeypatch
):
    """Branch B on the compiled path: a record forged from `ratio < ratio` to
    `ratio == ratio` derives on PostgreSQL only; on MySQL derivation refuses it
    and the independent verifier refuses a derivation forged past that law."""
    from dataclasses import replace
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_completed_semantics import (
        derive_compiled_semantics,
        verify_compiled_semantics,
    )
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Record,
        content_pin,
        encode,
    )

    item = emission.fixture(target, "V_row_blocked", "float_comparison")
    source = item["source"].replace("same = ratio == ratio", "same = ratio < ratio")
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    built = build_compiled(original.artifact)
    (comparison,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "operation" and r.get("operator") == ("comparison", "<")
    )
    values = list(comparison.values)
    values[FIELDS["operation"].index("operator")] = ("comparison", "==")
    forged = Record(comparison.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (name, tuple(forged if r.address == forged.address else r for r in members))
            for name, members in built.root.description.members
        ),
    )
    raw = encode(description)
    root = load_compiled(
        raw,
        expected_pin=content_pin(raw),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    if target == "postgres":
        verify_compiled_semantics(derive_compiled_semantics(root, ()))
        return
    with pytest.raises(CompiledError):
        derive_compiled_semantics(root, ())
    law = physical.resolved_comparison_realization
    with monkeypatch.context() as patch:
        patch.setattr(
            physical,
            "resolved_comparison_realization",
            lambda *args, operator, rows_both_sides, **_: law(
                *args, operator=operator, rows_both_sides=False
            ),
        )
        derived = derive_compiled_semantics(root, ())
    # The verifier's own comparison law raises its PIE-B1003 detail.
    with pytest.raises(ValueError, match="comparison_type_pair_not_admitted"):
        verify_compiled_semantics(derived)


@pytest.mark.parametrize(
    "body",
    (*(body for _, _, body in float_cells.QUALIFIED), *float_cells.SAME_CLASS.values()),
    ids=(
        *(
            " ".join((*cell, key or "")).strip()
            for cell, key, _ in float_cells.QUALIFIED
        ),
        *float_cells.SAME_CLASS,
    ),
)
def test_mysql_float_row_cells_replay_from_compiled_input(tmp_path, body):
    """Phase77 S06: compiled replay re-derives each qualified cell from the
    bundle's own records and renders the emitted SQL; so does the live
    template."""
    original = float_cells.build(tmp_path, "mysql", body)
    assert original.status == "VERIFIED" and original.artifact is not None
    _compare(original.artifact, refinement=False)
    _live(original.artifact)


def _float_cell_bundle(directory, body, monkeypatch):
    """A MySQL bundle built while emission admits every Float comparison of
    two row reads, as if its cell law were bypassed."""
    from pietto._project import project_sql_emission_rows as physical

    with monkeypatch.context() as patch:
        patch.setattr(
            physical,
            "mysql_float_cell",
            lambda request, expression: ("same_row", "select", "=="),
        )
        original = float_cells.build(directory, "mysql", body)
        assert original.status == "VERIFIED"
        return build_compiled(original.artifact)


def _loaded(built, description=None):
    from pietto._project.project_compiled_schema import content_pin, encode

    raw = built.payload if description is None else encode(description)
    return load_compiled(
        raw,
        expected_pin=built.pin if description is None else content_pin(raw),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )


@pytest.mark.parametrize(
    "name",
    (
        *("same_field", "float_item", "key_first", "same_table", "semi_exists"),
        *("two_joins", "parameter_select"),
        *("same_value_same_field", "same_value_float_item"),
        *("join_same_side", "key_same_side", "mixed_key_widths"),
        *("non_null_operand", "nullable_key", "int_key", "key_width_255"),
        *("unselected_key_same_row", "unselected_wide_text"),
        *("unselected_nullable_float", "reordered_fields", "same_row_table_joined"),
        *("not_equal", "inner_not_equal"),
    ),
)
def test_a_compiled_mysql_float_comparison_outside_its_cell_is_refused(
    tmp_path, monkeypatch, name
):
    """A bundle whose emission bypassed the cell law: derivation re-derives
    the cell from the records and refuses it, and the independent verifier
    refuses a derivation forged past that law (a `same_value` call as its
    scalar-call domain, a comparison by the law's detail)."""
    from pietto._project import project_completed_semantics as semantics
    from pietto._project.project_compiled_schema import CompiledError

    built = _float_cell_bundle(tmp_path, float_cells.REFUSED[name][0], monkeypatch)
    root = _loaded(built)
    with pytest.raises(CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        emit_compiled(root, ())
    with monkeypatch.context() as patch:
        patch.setattr(
            semantics,
            "_compiled_float_cell",
            lambda records, address: ("same_row", "select", "=="),
        )
        derived = semantics.derive_compiled_semantics(root, ())
    refusal = (
        (CompiledError, "^COMPILED_SEMANTIC_DOMAIN$")
        if name.startswith("same_value")
        else (ValueError, "comparison_type_pair_not_admitted")
    )
    with pytest.raises(refusal[0], match=refusal[1]):
        semantics.verify_compiled_semantics(derived)


def test_a_tampered_compiled_mysql_float_cell_is_refused(tmp_path, monkeypatch):
    """A qualified `not (f1 != f2)` bundle rewritten to `not (f1 == f2)`, which
    no cell holds: derivation refuses it, and the independent verifier
    refuses a derivation forged past the cell law."""
    from pietto._project import project_completed_semantics as semantics
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Record,
    )

    body = float_cells.query("from f6s", "select:", "    r = not (f1 != f2)")
    built = build_compiled(float_cells.build(tmp_path, "mysql", body).artifact)
    (comparison,) = (
        r
        for r in built.root.description.records
        if r.address.kind == "operation" and r.get("operator") == ("comparison", "!=")
    )
    values = list(comparison.values)
    values[FIELDS["operation"].index("operator")] = ("comparison", "==")
    forged = Record(comparison.address, tuple(values))
    root = _loaded(
        built,
        replace(
            built.root.description,
            members=tuple(
                (
                    name,
                    tuple(
                        forged if r.address == forged.address else r for r in members
                    ),
                )
                for name, members in built.root.description.members
            ),
        ),
    )
    with pytest.raises(CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        semantics.derive_compiled_semantics(root, ())
    with monkeypatch.context() as patch:
        patch.setattr(
            semantics,
            "_compiled_float_cell",
            lambda records, address: ("same_row", "select", "not !="),
        )
        derived = semantics.derive_compiled_semantics(root, ())
    with pytest.raises(ValueError, match="comparison_type_pair_not_admitted"):
        semantics.verify_compiled_semantics(derived)


_KEY_CELL_FORMS = {**float_cells.KEY_FORMS, **float_cells.KEY_SAME_CLASS}


@pytest.mark.parametrize("name", sorted(_KEY_CELL_FORMS))
def test_mysql_float_key_cells_replay_from_compiled_input(tmp_path, name):
    """Phase77 S07: compiled replay re-derives each GROUP BY cell from the
    bundle's own records and renders the emitted SQL; so does the live
    template."""
    original = float_cells.build(tmp_path, "mysql", _KEY_CELL_FORMS[name][1])
    assert original.status == "VERIFIED" and original.artifact is not None
    _compare(original.artifact, refinement=False)
    _live(original.artifact)


@pytest.mark.parametrize(
    "name",
    (
        "group.fwf",
        "group_mixed_nullability",
        "group_where",
        "group_select_reordered",
        "group_upstream",
    ),
)
def test_a_compiled_mysql_float_key_outside_its_cell_is_refused(
    tmp_path, monkeypatch, name
):
    """A bundle whose emission bypassed the S07 cell law: compiled replay
    re-derives the cell from the records and refuses it, and the independent
    emission verifier refuses a replay whose derivation was forged past that
    law."""
    from pietto._project import project_completed_semantics as semantics
    from pietto._project.project_compiled_schema import CompiledError
    from pietto._project.project_compiled_verification import (
        verify_compiled_emission,
    )

    _, built, _ = float_cells.forged_key_artifact(
        tmp_path, float_cells.KEY_REFUSED[name][0], monkeypatch
    )
    root = _loaded(built)
    with pytest.raises(CompiledError, match="^COMPILED_GROUP_KEY$"):
        emit_compiled(root, ())
    with monkeypatch.context() as patch:
        patch.setattr(
            semantics, "_compiled_float_key_cell", lambda records: ("group", ("H",))
        )
        candidate = emit_compiled(root, ())
    with pytest.raises(CompiledError, match="^COMPILED_EMISSION_GROUP_KEY$"):
        verify_compiled_emission(candidate, candidate.request)


@pytest.mark.parametrize("name", float_cells.R02_ACCEPTED)
def test_mysql_r02_anti_cells_replay_from_compiled_input(tmp_path, name):
    """Phase77 R02: compiled replay re-derives each ANTI cell from the
    bundle's own records and renders the emitted SQL; so does the live
    template."""
    _, body = float_cells.R02_ACCEPTED[name]
    original = float_cells.r02_build(
        tmp_path, "mysql", body, controls=name not in float_cells.R02_FORMS
    )
    assert original.status == "VERIFIED" and original.artifact is not None
    _compare(original.artifact, refinement=False)
    _live(original.artifact)


@pytest.mark.parametrize(
    "name",
    (
        *("semi_exists", "semi_exists_kw", "anti_ne", "anti_not_ne"),
        *("anti_same_value", "anti_key_first", "anti_two_keys"),
        *("anti_key_mixed_width", "anti_outer_extra_field", "anti_key_255"),
        *("anti_nullable_key", "anti_int_key", "anti_nonnull_float"),
        *("anti_mixed_float", "anti_same_table", "anti_extra_conjunct"),
        *("anti_inner_extra_test", "anti_as_value", "anti_beside_join"),
        *("anti_upstream", "semi_exists_not_ne", "semi_exists_ne"),
        *("inner_on_outer_table", "anti_inner_floats"),
        *("anti_inner_key_both_sides", "anti_outer_key_both_sides"),
        "anti_upstream_binder",
    ),
)
def test_a_compiled_mysql_anti_comparison_outside_its_cell_is_refused(
    tmp_path, monkeypatch, name
):
    """A bundle of an R02 control whose emission bypassed the cell law:
    derivation re-derives the cell from the records and refuses it, and the
    independent verifier refuses a derivation forged past that law."""
    from pietto._project import project_completed_semantics as semantics
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_compiled_schema import CompiledError

    with monkeypatch.context() as patch:
        patch.setattr(
            physical,
            "mysql_float_cell",
            lambda request, expression: ("anti", "none", "=="),
        )
        original = float_cells.r02_build(
            tmp_path,
            "mysql",
            {**float_cells.R02_REFUSED, **float_cells.R02_ALSO_REFUSED}[name],
            controls=True,
        )
        assert original.status == "VERIFIED"
        built = build_compiled(original.artifact)
    root = _loaded(built)
    with pytest.raises(CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        emit_compiled(root, ())
    with monkeypatch.context() as patch:
        patch.setattr(
            semantics,
            "_compiled_float_cell",
            lambda records, address: ("anti", "none", "=="),
        )
        derived = semantics.derive_compiled_semantics(root, ())
    refusal = (
        (CompiledError, "^COMPILED_SEMANTIC_DOMAIN$")
        if name == "anti_same_value"
        else (ValueError, "comparison_type_pair_not_admitted")
    )
    with pytest.raises(refusal[0], match=refusal[1]):
        semantics.verify_compiled_semantics(derived)


@pytest.mark.parametrize("target", nullsafe.TARGETS)
@pytest.mark.parametrize("kind", nullsafe.KINDS)
@pytest.mark.parametrize("structure", nullsafe.STRUCTURES)
def test_null_safe_join_cells_replay_from_compiled_input(
    tmp_path, target, kind, structure
):
    """Phase77 S06 null-safe JOIN: compiled replay re-derives each cell from
    the bundle's own records, the independent verifier accepts it, and both
    render the emitted SQL with the columns `same_value` leaves nullable; so
    does the live template."""
    from pietto._project import project_completed_semantics as semantics

    for cell in nullsafe.OPEN:
        if cell[:3] != (target, kind, structure):
            continue
        original = nullsafe.cell(tmp_path / cell[3], *cell)
        assert original.status == "VERIFIED" and original.artifact is not None
        _compare(original.artifact, refinement=False)
        _live(original.artifact)
        root = _loaded(build_compiled(original.artifact))
        semantics.verify_compiled_semantics(
            semantics.derive_compiled_semantics(root, ())
        )
        columns = prepare_output(emit_compiled(root, ())).columns
        # Each input's `v`: `same_value` proves neither non-null, INNER too.
        assert columns[1].realization.nullable is True
        assert columns[len(columns) // 2 + 1].realization.nullable is True


@pytest.mark.parametrize("target", nullsafe.TARGETS)
@pytest.mark.parametrize("name", ("semi", "anti"))
def test_same_value_inside_any_replays_beside_the_null_safe_join_cells(
    tmp_path, target, name
):
    """`any(...)` and `not any(...)` are no JOIN `on`: compiled replay, which
    gates each `same_value` of a JOIN's `on` tree, still derives, verifies
    and renders main's emission of one there."""
    from pietto._project import project_completed_semantics as semantics

    original = nullsafe.build(tmp_path, *nullsafe.membership(target)[name])
    assert original.status == "VERIFIED" and original.artifact is not None
    _compare(original.artifact, refinement=False)
    root = _loaded(build_compiled(original.artifact))
    semantics.verify_compiled_semantics(semantics.derive_compiled_semantics(root, ()))


def _nullsafe_bundle(directory, target, name, monkeypatch):
    """A bundle built while emission admits every `same_value` call of a JOIN
    `on`, as if its cell law were bypassed."""
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project import project_sql_plan_expressions as plan_rows

    with monkeypatch.context() as patch:
        patch.setattr(
            physical,
            "nullsafe_join_calls",
            lambda request: frozenset(
                e.ref
                for e in request.plan.expressions
                if type(e) is plan_rows.ProjectSQLScalarCall
                and e.callee_symbol.name == "same_value"
            ),
        )
        original = nullsafe.build(directory, *nullsafe.refused(target)[name])
        assert original.status == "VERIFIED"
        return build_compiled(original.artifact)


@pytest.mark.parametrize("target", nullsafe.TARGETS)
@pytest.mark.parametrize(
    "name",
    (
        *("same_table", "literal_operand", "same_side_operands"),
        *("non_null_operand", "int4_carrier", "text_width_1000"),
        *("text_domains_differ", "unselected_wide_text", "unselected_float"),
        *("key_on_id", "key_on_v"),
        *("select_subset", "select_reordered", "select_repeated"),
        *("relation_alias_let_where", "left_where_is_none", "left_where_other"),
        *("chain_after_left", "chain_before_equality", "semi_before_join"),
        *("anti_before_join", "inner_order_by", "header_parameter", "mixed"),
    ),
)
def test_a_compiled_null_safe_join_outside_its_cell_is_refused(
    tmp_path, monkeypatch, target, name
):
    """A bundle whose emission bypassed the cell law: derivation re-derives
    the cell from the records and refuses it, and the independent verifier
    refuses a derivation forged past that law. A source key is a record
    here (`source_unique`), so this reader sees it."""
    from pietto._project import project_completed_semantics as semantics
    from pietto._project.project_compiled_schema import CompiledError

    root = _loaded(_nullsafe_bundle(tmp_path, target, name, monkeypatch))
    with pytest.raises(CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        emit_compiled(root, ())
    with monkeypatch.context() as patch:
        patch.setattr(
            semantics,
            "_compiled_nullsafe_cell",
            lambda records, address: (target, "inner", "S1", "int"),
        )
        derived = semantics.derive_compiled_semantics(root, ())
    with pytest.raises(CompiledError, match="^COMPILED_SEMANTIC_DOMAIN$"):
        semantics.verify_compiled_semantics(derived)


# Forms compile_query refuses in a statement with a JOIN (sited_admitted),
# over `labelled_join_witness` sources: an inclusive comparison chain, a
# conditional, a scalar call and a cast in the WHERE or a `let:` of a
# definition with its own JOIN, a membership test in its `on` or a `let:`, a
# chain in the QUALIFY of that definition or of one reading its rows, and on
# MySQL also a chain and a membership test in a definition with no JOIN of
# its own. MySQL refuses the call for another reason.
_JOINED = (
    "query result:\n    from lhs\n    let r = rhs\n    inner join r on lhs.id == r.id"
)
_SELECT = "    select:\n        a = lhs.id\n"
_READER = (
    "query joined:\n    from lhs\n    let r = rhs\n    inner join r on lhs.id == r.id\n"
    + _SELECT
    + "query result:\n    from joined\n"
)
_READ = "    select:\n        a\n"
_JOINED_SITES = {
    "where_chain": _JOINED + "\n    where 1 <= lhs.id <= 3\n" + _SELECT,
    "where_conditional": _JOINED
    + "\n    where (1 if lhs.id > 2 else 0) == 1\n"
    + _SELECT,
    "where_call": _JOINED + "\n    where abs(lhs.id) > 2\n" + _SELECT,
    "where_cast": _JOINED + "\n    where Float(lhs.id) > 1.5\n" + _SELECT,
    "on_membership": _JOINED + " and lhs.id in (1, 2)\n" + _SELECT,
    **{
        name: _JOINED + f"\n    let t = {let}\n" + _SELECT + "        t\n"
        for name, let in (
            ("let_chain", "1 <= lhs.id <= 3"),
            ("let_conditional", "1 if lhs.id > 2 else 0"),
            ("let_call", "abs(lhs.id)"),
            ("let_cast", "Float(lhs.id)"),
            ("let_membership", "lhs.id in (1, 2)"),
        )
    },
    "joined_qualify": _JOINED
    + "\n"
    + _SELECT
    + "        n = row_number() window(order by lhs.id)\n    qualify 1 <= n <= 3\n",
    "reader_qualify": _READER
    + _READ
    + "        n = row_number() window(order by a)\n    qualify 1 <= n <= 3\n",
    "reader_where_chain": _READER + "    where 1 <= a <= 3\n" + _READ,
    "reader_let_membership": _READER
    + "    let m = a in (1, 2)\n"
    + _READ
    + "        m\n",
}
_MYSQL_ONLY = ("reader_where_chain", "reader_let_membership")


@pytest.mark.parametrize(
    "target,name",
    tuple(
        (target, name)
        for target in nullsafe.TARGETS
        for name in ("joined_where", "joined_let", *_JOINED_SITES)
        if (target, name) not in {("mysql", "where_call"), ("mysql", "let_call")}
        and (target == "mysql" or name not in _MYSQL_ONLY)
    ),
)
def test_a_compiled_joined_site_keeps_its_limits(tmp_path, monkeypatch, target, name):
    """A bundle built past emission's law for a site of a statement with a
    JOIN (`same_value` past its cell, the other forms past sited_admitted):
    the replay and load_bundle refuse it."""
    from pietto._project import project_sql_emission_joins as joining
    from pietto._project.project_compiled_schema import CompiledError

    if name in _JOINED_SITES:
        item = emission.labelled_join_witness(target, _JOINED_SITES[name])
        _, main = emission.build_case(
            tmp_path / "main", item["source"], item["contract"]
        )
        assert main.status == "BLOCKED"
        with monkeypatch.context() as patch:
            patch.setattr(joining, "sited_admitted", lambda *args: True)
            _, original = emission.build_case(
                tmp_path / "forced", item["source"], item["contract"]
            )
            assert original.status == "VERIFIED", original.blockers
            bundle = build_compiled(original.artifact)
    else:
        bundle = _nullsafe_bundle(tmp_path, target, name, monkeypatch)
    with pytest.raises(CompiledError, match="^COMPILED_OPERATOR$"):
        emit_compiled(_loaded(bundle), ())
    public = replace(bundle, compatibility=bundle.compatibility[-1])
    assert _load_refusal(public, bundle.payload) == ("PIE-R1004", "COMPILED_OPERATOR")


@pytest.mark.parametrize(
    "target,body",
    (
        ("postgres", _READER + "    where band(a) == 1\n" + _READ),
        *(
            (
                target,
                "query result:\n    from lhs\n"
                "    where any(o.id == lhs.id for o in rhs)\n"
                + _SELECT
                + "        n = row_number() window(order by lhs.id)\n"
                "    qualify 1 <= n <= 3\n",
            )
            for target in nullsafe.TARGETS
        ),
    ),
)
def test_a_compiled_form_beside_the_joined_sites_replays(tmp_path, target, body):
    """The joined-site law spares a PostgreSQL WHERE conditional in a
    definition reading JOIN rows, and a QUALIFY chain in a statement whose
    only `any` is no JOIN: both replay their SQL."""
    item = emission.labelled_join_witness(target, body)
    _, outcome = emission.build_case(tmp_path, item["source"], item["contract"])
    assert outcome.artifact is not None, outcome.blockers
    replayed = emit_compiled(_loaded(build_compiled(outcome.artifact)), ())
    assert replayed.rendered.sql == outcome.artifact.rendered.sql


@pytest.mark.parametrize("target", nullsafe.TARGETS)
def test_a_tampered_compiled_null_safe_join_is_refused(tmp_path, monkeypatch, target):
    """An S1 Int cell's bundle whose ON reads the left input's `id` for its
    `v`, which no cell holds: derivation refuses it, and the independent
    verifier refuses a derivation forged past the cell law."""
    from pietto._project import project_completed_semantics as semantics
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Record,
    )

    built = build_compiled(
        nullsafe.cell(tmp_path, target, "inner", "S1", "int").artifact
    )
    records = {r.address: r for r in built.root.description.records}
    (call,) = (
        r
        for r in records.values()
        if r.address.kind == "operation"
        and r.get("operator") == ("scalar_call", "same_value")
    )
    read = records[call.get("operands")[0]]
    use = records[read.get("use")]
    values = list(read.values)
    values[FIELDS["read"].index("port")] = use.get("ports")[0]
    forged = Record(read.address, tuple(values))
    root = _loaded(
        built,
        replace(
            built.root.description,
            members=tuple(
                (
                    name,
                    tuple(
                        forged if r.address == forged.address else r for r in members
                    ),
                )
                for name, members in built.root.description.members
            ),
        ),
    )
    with pytest.raises(CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        semantics.derive_compiled_semantics(root, ())
    with monkeypatch.context() as patch:
        patch.setattr(
            semantics,
            "_compiled_nullsafe_cell",
            lambda records, address: (target, "inner", "S1", "int"),
        )
        derived = semantics.derive_compiled_semantics(root, ())
    with pytest.raises(CompiledError, match="^COMPILED_SEMANTIC_DOMAIN$"):
        semantics.verify_compiled_semantics(derived)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_compiled_float_membership_of_two_row_reads_is_refused_on_mysql(
    tmp_path, target, monkeypatch
):
    """`ratio in (ratio, 1.0)`, its option an `==` of two row reads, emitted
    past the membership law, derives on PostgreSQL only; on MySQL derivation
    refuses it and the independent verifier refuses a derivation forged past
    that law."""
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_completed_semantics import (
        derive_compiled_semantics,
        verify_compiled_semantics,
    )
    from pietto._project.project_compiled_schema import CompiledError

    law = physical.resolved_membership_realization

    def admitted(*args, row_option_pair):
        return law(*args, row_option_pair=False)

    item = emission.fixture(target, "V_row_blocked", "float_comparison")
    source = item["source"].replace(
        "same = ratio == ratio", "same = ratio in (ratio, 1.0)"
    )
    with monkeypatch.context() as patch:
        patch.setattr(physical, "resolved_membership_realization", admitted)
        checked, original = emission.build_case(
            tmp_path, source, item["contract"], item["policy"]
        )
        built = build_compiled(original.artifact)
    assert checked.verified and original.status == "VERIFIED"
    root = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    if target == "postgres":
        verify_compiled_semantics(derive_compiled_semantics(root, ()))
        return
    with pytest.raises(CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        derive_compiled_semantics(root, ())
    with monkeypatch.context() as patch:
        patch.setattr(physical, "resolved_membership_realization", admitted)
        derived = derive_compiled_semantics(root, ())
    with pytest.raises(CompiledError, match="^COMPILED_SEMANTIC_DOMAIN$"):
        verify_compiled_semantics(derived)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "name",
    ("r01_c_kw_in", "r01_c_kw_nn_not_in", "select", "r01_u_let_in", "r01_u_src_not_in"),
)
def test_a_compiled_correlated_float_membership_is_refused_on_mysql(
    tmp_path, target, name, monkeypatch
):
    """R01: a class C form of the R01 cells, emitted as main (rows.AS_MAIN,
    which shuts emission's refusal), derives on PostgreSQL only; on MySQL
    derivation refuses it from the bundle's records and the independent
    verifier refuses a derivation forged past that check. The same read as
    a SELECT item, and a class U read, derive on both."""
    from pietto._project import project_completed_semantics as semantics
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_compiled_schema import CompiledError

    body = float_cells.R01_FORMS.get(name) or float_cells.query(
        "let m:",
        "    capture r01o",
        "    from r01i",
        "    where kw == r01o.kw",
        "    select:",
        "        v",
        "from r01o",
        "select:",
        "    id",
        "    f = v in m",
    )
    token = physical.AS_MAIN.set(True)
    try:
        outcome = float_cells.build(tmp_path, target, body)
        assert outcome.status == "VERIFIED" and outcome.artifact is not None
        with monkeypatch.context() as patch:
            patch.setattr(semantics, "_compiled_float_membership", lambda *a: False)
            built = build_compiled(outcome.artifact)
    finally:
        physical.AS_MAIN.reset(token)
    root = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    if target == "postgres" or name == "select" or "_u_" in name:
        semantics.verify_compiled_semantics(
            semantics.derive_compiled_semantics(root, ())
        )
        return
    with pytest.raises(CompiledError, match="^COMPILED_PHYSICAL_DOMAIN$"):
        semantics.derive_compiled_semantics(root, ())
    with monkeypatch.context() as patch:
        patch.setattr(semantics, "_compiled_float_membership", lambda *a: False)
        derived = semantics.derive_compiled_semantics(root, ())
    with pytest.raises(CompiledError, match="^COMPILED_SEMANTIC_DOMAIN$"):
        semantics.verify_compiled_semantics(derived)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("variant", ("let_key", "bind"))
def test_computed_let_determinant_replays_from_compiled_input(
    tmp_path, target, variant
):
    """A CASE determinant and MAX over a CASE LET value replay their own ports."""
    item = emission.fixture(target, "Y_aggregate_computed", variant)
    checked, original = emission.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    assert len(original.artifact.parameter_uses) == (6 if variant == "bind" else 0)
    # The R2 refinement page verifier does not read CASE yet (fails closed).
    _compare(original.artifact, refinement=False)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("bound", (False, True))
def test_computed_comparison_determinant_refines_from_compiled_input(
    tmp_path, target, bound
):
    """A comparison determinant and MAX over a LET value also keep the compiled
    refinement differential; the public R2 entry still refuses this shape."""
    item = emission.fixture(
        target, "Y_aggregate_satisfying", "bind" if bound else "retained"
    )
    source = emission.AGGREGATE_HEADER.format(target=target) + (
        "query result:\n    from agg\n    let big = value > 5\n"
        "    let level = 3\n    group by:\n        big\n    select:\n        big\n"
        "        total = count()\n        top = max(level)\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    assert len(original.artifact.parameter_uses) == (2 if bound else 0)
    _compare(original.artifact)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "value",
    (
        "1 if key > 1 else 0",
        "1 <= key <= 3",
        "key in (1, 2)",
        "Float(key)",
    ),
)
def test_row_let_operation_keeps_its_requirement_rules_on_replay(
    tmp_path, target, value
):
    """The compiled input attributes each retained demand as the source did."""
    item = emission.fixture(target, "Y_aggregate_satisfying", "retained")
    source = emission.AGGREGATE_HEADER.format(target=target) + (
        f"query result:\n    from agg\n    let w = {value}\n"
        "    select:\n        w\n        rid\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    # The independent public consumer derives the source rules on its own.
    emission.decode_public(serialize_project_sql_emission(original))
    # The R2 refinement page verifier does not read these operations yet.
    _compare(original.artifact, refinement=False)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "case,variant",
    (
        ("L_relation_exists", "kept"),
        ("L_relation_exists", "correlated"),
        ("L_relation_scalar", "kept"),
        ("L_relation_membership", "correlated"),
    ),
)
def test_block_read_keeps_its_requirement_rules_on_replay(
    tmp_path, target, case, variant
):
    """An `exists`, `scalar` or `in` read keeps its R11 demand in the compiled
    input, as the source attributes it (an `any` read: the named families)."""
    item = emission.fixture(target, case, variant)
    checked, original = emission.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    assert "R11" in {r.rule for r in original.artifact.original_requirements}
    emission.decode_public(serialize_project_sql_emission(original))
    # R2 refines no `exists`, `scalar` or `in` read yet (fails closed).
    _compare(original.artifact, refinement=False)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("bound", (False, True))
@pytest.mark.parametrize(
    "tail", ("", "    having:\n        b\n    order by:\n        b desc\n")
)
def test_joined_computed_determinant_replays_from_compiled_input(
    tmp_path, target, bound, tail
):
    """S05j: compiled replay re-derives the two-sided determinant's risk law,
    MIN/MAX over the joined LET value and filtering/ordering by its output."""
    item = emission.fixture(
        target, "Y_aggregate_satisfying", "bind" if bound else "retained"
    )
    source = (
        emission.AGGREGATE_HEADER.format(target=target)
        + emission.AGGREGATE_COMPUTED_JOIN
        + tail
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    assert len(original.artifact.parameter_uses) == (2 if bound else 0)
    _compare(original.artifact)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("bound", (False, True))
def test_joined_field_free_let_extrema_replay_from_compiled_input(
    tmp_path, target, bound
):
    """A12: MIN/MAX over a joined LET value that reads no field replay with no
    field dependency and the source's own linkage."""
    item = emission.fixture(
        target, "Y_aggregate_satisfying", "bind" if bound else "retained"
    )
    source = emission.AGGREGATE_HEADER.format(target=target) + (
        "query result:\n    from agg\n    let r = agg\n"
        "    inner join r on agg.key == r.key\n    let level = 3 * 2\n"
        "    group by:\n        agg.rid\n        r.rid\n    select:\n"
        "        rid = agg.rid\n        low = min(level)\n        top = max(level)\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    assert len(original.artifact.parameter_uses) == (2 if bound else 0)
    _compare(original.artifact)


_RIGHT_R = (
    "relationship link(many: Agg, one: Agg):\n    many.key == one.rid\n"
    "query result:\n    from agg\n    let r = agg\n"
    "    right join r on link(agg, r)\n"
)


def _right_case(tmp_path, target, body):
    item = emission.fixture(target, "Y_aggregate_satisfying", "retained")
    source = emission.AGGREGATE_HEADER.format(target=target) + _RIGHT_R + body
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    built = build_compiled(original.artifact)
    plan = emit_compiled(
        built.root, tuple(v.value for v in original.artifact.fixed_values)
    ).request.plan
    (evidence,) = plan.aggregate_evidence
    return original.artifact, built, evidence


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "body",
    (
        "    select:\n        n = count(agg.rid)\n",
        "    let p = agg\n    inner join p on link(p, agg)\n"
        "    select:\n        n = count(p.rid)\n",
    ),
    ids=("left_argument", "matched_input"),
)
def test_right_join_match_replays_only_for_aggregates_skipping_unmatched_rows(
    tmp_path, target, body
):
    """A RIGHT JOIN's at-most-one match gives no left-to-right grain dependency
    in the replay either, and an aggregate that never reads a right row that
    matches no left row (its argument is NULL there, or it reads an input
    matched from the left side) gets it back the same way: the replayed fan-out
    evidence equals the original and repeats no row."""

    artifact, built, evidence = _right_case(tmp_path, target, body)
    _compare(artifact, built=built)
    (right,) = (j for j in evidence.region.joins if j.record.get("kind") == "right")
    introduced = evidence.region.uses[right.record.get("inputs")[1]].ref
    assert not any(
        factor.introduction_use is introduced
        for dependency in right.properties.relational.grain.dependencies
        for factor in (*dependency.determinants, *dependency.dependents)
    )
    (linkage,) = evidence.grain_linkages
    assert linkage.closure.factors == evidence.region.final_properties.grain.active
    assert not linkage.multiplicity_exposures


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_nullable_unique_key_in_the_group_items_replays(tmp_path, target):
    """A nullable unique key that a GROUP BY item compares keys the groups
    whose key is not NULL, so `on` both names of that key bounds the JOIN;
    the replay rebuilds that LAX key (before: no key, so PIE-S2333)."""
    item = emission.fixture(target, "Y_aggregate_satisfying", "retained")
    header = emission.AGGREGATE_HEADER.format(target=target).replace(
        "    agg_row = unique(rid)",
        "    agg_match = unique(key)\n    agg_row = unique(rid)",
    )
    body = (
        "query per_key:\n    from agg\n    group by:\n        key\n        value\n"
        "    select:\n        k = key\n        j = key\n        value\n"
        "        n = count()\n"
        "query result:\n    from per_key\n    let a = agg\n"
        "    inner join a on a.key == per_key.k and a.key == per_key.j\n"
        "    group by per_key.k\n    select:\n        k = per_key.k\n"
        "        n = count(a.rid)\n"
    )
    checked, original = emission.build_case(
        tmp_path, header + body, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    _compare(original.artifact)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("nullable_key", (False, True))
def test_correlated_match_and_non_null_group_key_replay(tmp_path, target, nullable_key):
    item = emission.fixture(target, "Y_aggregate_satisfying", "retained")
    header = emission.AGGREGATE_HEADER.format(target=target)
    body = _RIGHT_R
    if nullable_key:
        header = header.replace(
            "    agg_row = unique(rid)",
            "    agg_match = unique(key)\n    agg_row = unique(rid)",
        )
        body = body.removesuffix("\n") + " and r.flag\n"
    match = "link(p, r) and p.rid > 0"
    body += (
        "    let p = agg\n"
        + (
            f"    inner join p on {match}\n"
            if nullable_key
            else f"    where any({match} for p in p)\n"
        )
        + "    let x = agg\n    cross join x\n"
        "    group by agg.rid"
        + (", p.key" if nullable_key else "")
        + "\n    select:\n        n = count(x.rid)\n"
    )
    checked, original = emission.build_case(
        tmp_path, header + body, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    built = build_compiled(original.artifact)
    _compare(original.artifact, built=built)
    plan = emit_compiled(
        built.root, tuple(v.value for v in original.artifact.fixed_values)
    ).request.plan
    (evidence,) = plan.aggregate_evidence
    if nullable_key:
        from dataclasses import replace
        from pietto._project.project_compiled_schema import CompiledError
        from pietto._project.project_joined_aggregation import (
            verify_compiled_aggregate_evidence,
        )
        from pietto._project.project_row_keys import ProjectRowUniquenessStrength

        assert all(
            key.strength is ProjectRowUniquenessStrength.STRICT
            for protection in evidence.group_protections
            for key in protection.strict_keys
        )
        (protection,) = (
            protection
            for protection in evidence.group_protections
            if any(
                member.field_position == 0
                for value_class in protection.seed.classes
                for member in value_class.members
            )
        )
        assert not protection.protected_factors
        (nullable,) = (
            key
            for key in protection.input_properties.keys
            if key.strength is ProjectRowUniquenessStrength.LAX
        )
        forged = replace(protection, strict_keys=(*protection.strict_keys, nullable))
        supplied = (
            replace(
                evidence,
                group_protections=tuple(
                    forged if p is protection else p for p in evidence.group_protections
                ),
            ),
        )
        with pytest.raises(CompiledError, match="^COMPILED_GROUP_PROTECTION_KEYS$"):
            verify_compiled_aggregate_evidence(plan.ir, supplied)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("retained", (False, True), ids=("selected", "retained"))
@pytest.mark.parametrize(
    "variant",
    ("reordered", "duplicates", "wrong_pair", "missing_duplicate", "extra_on"),
)
def test_reordered_composite_reverse_match_replays_with_authored_order(
    tmp_path, monkeypatch, target, retained, variant
):
    from pietto._project import project_compiled_verification as verification
    from pietto._project.project_joined_aggregation import (
        ProjectConcreteJoinedAggregation,
        compiled_orphan_free_dependencies,
        orphan_free_dependencies,
    )

    item = emission.fixture(target, "Y_aggregate_satisfying", "retained")
    forward = "many.key == one.rid and many.value == one.rid"
    reverse = "one.rid == many.value and one.rid == many.key"
    if variant in {"duplicates", "missing_duplicate"}:
        forward += " and many.key == one.rid"
    if variant == "duplicates":
        reverse += " and one.rid == many.key"
    elif variant == "wrong_pair":
        reverse = "one.rid == many.value and one.rid == many.rid"
    proved = variant in {"reordered", "duplicates"}
    extra_on = " and r.flag" if variant == "extra_on" else ""
    # Independent grouping keeps the negative controls valid without this proof.
    group = "agg.rid" if proved else "agg.rid, r.rid"
    source = emission.AGGREGATE_HEADER.format(target=target) + (
        f"relationship forward_match(many: Agg, one: Agg):\n    {forward}\n"
        f"relationship reverse_match(one: Agg, many: Agg):\n    {reverse}\n"
        "query result:\n    from agg\n    let r = agg\n"
        f"    right join r on forward_match(agg, r){extra_on}\n"
        "    let p = agg\n    where any(reverse_match(r, p) for p in p)\n"
        f"    let x = agg\n    cross join x\n    group by {group}\n"
        "    select:\n        n = count(x.rid)\n"
    )
    logical = []
    if retained:
        # The request fixture needs a matching boundary; INNER TRUE keeps the product.
        source = (
            source.replace("query result:", "query unused:").replace(
                "cross join x", "inner join x on True"
            )
            + "query result:\n    from agg\n    select:\n        rid\n"
        )

        def witness(*args, **kwargs):
            return {**item, "source": source}

        monkeypatch.setattr(emission, "join_witness", witness)
        original = proof_artifact(tmp_path, retained=True)
        checker = verification.verify_logical_export

        def capture(description, checked, correspondence):
            checker(description, checked, correspondence)
            logical.append(checked.plan)

        monkeypatch.setattr(verification, "verify_logical_export", capture)
    else:
        checked, original = emission.build_case(
            tmp_path, source, item["contract"], item["policy"]
        )
        assert checked.verified
    assert original.status == "VERIFIED"
    artifact = original.artifact
    assert artifact is not None
    built = build_compiled(artifact)
    if retained:
        loaded = load_compiled(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
        replay = emit_compiled(loaded, tuple(v.value for v in artifact.fixed_values))
        assert replay.rendered.sql == artifact.rendered.sql
        assert len(replay.parameter_uses) == len(artifact.parameter_uses)
        (reference,) = logical
        assert not replay.request.plan.single_matches
        assert replay.request.plan.all_single_matches
        _compare_aggregate_evidence(reference, replay.request.plan)
    else:
        replay = _compare(artifact, built=built)
        reference = artifact.request.plan
    (source_aggregate,) = (
        a.authority.source
        for a in reference.aggregations
        if type(a.authority.source) is ProjectConcreteJoinedAggregation
    )
    (evidence,) = replay.request.plan.aggregate_evidence
    if retained:
        (source_request,) = (
            a
            for a in artifact.request.verification.completed.single_matches.entries
            if a.request.use.identity.join_position == 2
        )
        (compiled_request,) = (
            o.assessment
            for o in replay.request.plan.all_single_matches
            if o.request.use.get("boundaries")
            == (evidence.region.joins[-1].record.address,)
        )
        for assessment in (source_request, compiled_request):
            assert assessment.state.value == "legal_unproved"
            assert not assessment.proofs
            assert assessment.downstream_enforcement_required
    (source_occurrence,) = source_aggregate.aggregates
    (aggregate_address,) = evidence.stage.record.get("values")
    arguments = replay.request.plan.ir.completed.root.records[aggregate_address].get(
        "arguments"
    )
    old_dependencies = orphan_free_dependencies(source_occurrence)
    new_dependencies = compiled_orphan_free_dependencies(
        replay.request.plan.ir, evidence.region, evidence.stage, arguments
    )

    def signature(dependencies, grain):
        positions = {factor.identity: i for i, factor in enumerate(grain.factors)}
        return tuple(
            (
                tuple(positions[f] for f in dependency.determinants),
                tuple(positions[f] for f in dependency.dependents),
            )
            for dependency in dependencies
        )

    source_region = source_aggregate.input_filter.joined_semantics.multifact_region
    expected = (((0,), (1,)),) if proved else ()
    assert (
        signature(old_dependencies, source_region.final_properties.relational.grain)
        == signature(new_dependencies, evidence.region.final_properties.grain)
        == expected
    )
    (linkage,) = evidence.grain_linkages
    assert linkage.closure.factors == evidence.region.final_properties.grain.active
    assert not linkage.multiplicity_exposures


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "where",
    (
        "x.rid is None",
        "r.rid > 5 and r.rid < 3",
        "agg.rid is not None or x.rid is None",
        "r.rid == 3",
    ),
    ids=("never_none", "contradiction", "vacuous_or", "key_held"),
)
def test_unmatched_row_value_proofs_replay_with_the_compiled_records(
    tmp_path, target, where
):
    """D-11: the compiled records give back the left-to-right dependency of a
    RIGHT JOIN whose unmatched rows the aggregate reads through values only
    (a never-None field tested `is None`, contradictory bounds, a vacuous
    `or`) or of one right row only (a key held to one value), as the written
    query does, so the replay finds no repeated rows either."""
    from pietto._project.project_joined_aggregation import (
        ProjectConcreteJoinedAggregation,
        compiled_orphan_free_dependencies,
        orphan_free_dependencies,
    )

    item = emission.fixture(target, "Y_aggregate_satisfying", "retained")
    source = emission.AGGREGATE_HEADER.format(target=target) + (
        "relationship forward_match(many: Agg, one: Agg):\n"
        "    many.key == one.rid\n"
        "query result:\n    from agg\n    let r = agg\n"
        "    right join r on forward_match(agg, r)\n    let x = agg\n"
        f"    cross join x\n    where {where}\n    group by agg.rid\n"
        "    select:\n        n = count(x.rid)\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified
    assert original.status == "VERIFIED"
    artifact = original.artifact
    assert artifact is not None
    replay = _compare(artifact)
    reference = artifact.request.plan
    (source_aggregate,) = (
        a.authority.source
        for a in reference.aggregations
        if type(a.authority.source) is ProjectConcreteJoinedAggregation
    )
    (evidence,) = replay.request.plan.aggregate_evidence
    (source_occurrence,) = source_aggregate.aggregates
    (aggregate_address,) = evidence.stage.record.get("values")
    arguments = replay.request.plan.ir.completed.root.records[aggregate_address].get(
        "arguments"
    )

    def signature(dependencies, grain):
        positions = {factor.identity: i for i, factor in enumerate(grain.factors)}
        return tuple(
            (
                tuple(positions[f] for f in dependency.determinants),
                tuple(positions[f] for f in dependency.dependents),
            )
            for dependency in dependencies
        )

    source_region = source_aggregate.input_filter.joined_semantics.multifact_region
    assert (
        signature(
            orphan_free_dependencies(source_occurrence),
            source_region.final_properties.relational.grain,
        )
        == signature(
            compiled_orphan_free_dependencies(
                replay.request.plan.ir, evidence.region, evidence.stage, arguments
            ),
            evidence.region.final_properties.grain,
        )
        == (((0,), (1,)),)
    )
    (linkage,) = evidence.grain_linkages
    assert not linkage.multiplicity_exposures


JOINED_AGGREGATE_HEADER = """shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
query per_key:
    from rhs
    group by:
        key
    select:
        key
        n = count()
"""
# The JOINs, WHERE and aggregates of `result` grouped by `lhs.key`.
JOINED_AGGREGATES = {
    "set_insensitive": (
        "    let r = rhs\n    left join r on r.key == lhs.key\n"
        "    let p = rhs\n    left join p on p.key == lhs.key\n",
        "top = max(r.id)\n        low = min(p.id)\n        n = count_distinct(r.key)",
    ),
    "left_many_side": (
        "    let r = rhs\n    left join r on r.key == lhs.id\n",
        "n = count(r.id)",
    ),
    "anti_join": (
        "    let r = rhs\n    left join r on r.key == lhs.key\n    where r.id is None\n",
        "n = count(lhs.id)",
    ),
    "grouped_key": (
        "    let g = per_key\n    left join g on g.key == lhs.id\n",
        "n = count(lhs.id)\n        m = count(g.n)",
    ),
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("name", JOINED_AGGREGATES)
def test_sound_joined_aggregates_replay_and_bind_their_live_template(
    tmp_path, target, name
):
    """D-11 and B14: MIN, MAX and COUNT DISTINCT over JOINs that repeat rows,
    a count of a LEFT JOIN's many side, an anti-join through a never-None
    field and a JOIN on every GROUP BY key of a grouped query build, load and
    replay from compiled input with the live facts, and their live template
    renders the emitted SQL."""
    joins, aggregates = JOINED_AGGREGATES[name]
    item = emission.join_witness(
        target,
        {
            "main.pietto": JOINED_AGGREGATE_HEADER.format(target=target)
            + "query result:\n    from lhs\n"
            + joins
            + "    group by lhs.key\n    select:\n        k = lhs.key\n"
            + f"        {aggregates}\n"
        },
    )
    _, original = emission.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert original.status == "VERIFIED", original.blockers
    assert original.artifact is not None
    sql = original.artifact.rendered.sql
    assert b" LEFT JOIN " in sql and b" GROUP BY " in sql
    _compare(original.artifact)
    _live(original.artifact)


DERIVED_INPUT_HEADER = (
    JOINED_AGGREGATE_HEADER
    + """query per_id:
    from rhs
    group by:
        id
    select:
        id
        n = count()
query per_pair:
    from rhs
    group by:
        key
        id
    select:
        key
        id
        n = count()
query over_id:
    from per_id
    select:
        id
        n
query joined:
    from rhs
    let l = lhs
    inner join l on l.id == rhs.key
    select:
        id = rhs.id
        key = rhs.key
query computed:
    from rhs
    select:
        id
        c = id >= 2
query filtered:
    from rhs
    where id > 2
    select:
        id
        key
    order by:
        id
    limit 5
query let_rows:
    from rhs
    let d = id
    select:
        id
        key
query windowed:
    from rhs
    select:
        id
        rn = row_number() window(order by id)
query distinct_rows:
    from rhs
    select distinct:
        id
        key
query any_rows:
    from rhs
    where any(p.id == rhs.key for p in lhs)
    select:
        id
        key
query over_any:
    from any_rows
    select:
        id
        key
query per_let:
    from rhs
    let k = id
    group by:
        k
    select:
        k
        n = count()
query per_twice:
    from rhs
    let k = id
    group by:
        id
    select:
        id
        k
        n = count()
query per_dup:
    from rhs
    group by:
        id
    select:
        id
        x = id
        n = count()
query over_let:
    from per_let
    select:
        id = k
        n
query let_alias:
    from rhs
    let d = id
    select:
        id
        d
query over_alias:
    from per_id
    let z = id
    select:
        id = z
        n
query per_computed:
    from rhs
    let k = id + 1
    group by:
        k
    select:
        k
        n = count()
query per_id_key:
    from rhs
    group by:
        id
        key
    select:
        k = id
        j = id
        key
        n = count()
query over_id_key:
    from per_id_key
    select:
        k
        j
        key
        n
query per_pair_twice:
    from rhs
    group by:
        key
        id
    select:
        k = key
        j = key
        n = count()
query distinct_twice:
    from per_pair_twice
    select distinct:
        k
        j
query except_twice:
    except all per_pair_twice, per_pair_twice
query intersect_id_key:
    intersect distinct per_id_key, per_id_key
query distinct_pair:
    from rhs
    select distinct:
        key
        c = id >= 2
query pair_reversed:
    from distinct_pair
    select:
        c
        key
query distinct_pair_reversed:
    from distinct_pair
    select distinct:
        c
        key
query per_pair_limited:
    from rhs
    group by:
        key
        id
    select:
        k = key
        j = key
        id
        n = count()
    order by:
        k
        id
    limit 1
query over_limited:
    from per_pair_limited
    select:
        k
        j
        n
query per_fixed:
    from rhs
    where id == 2
    group by:
        key
        id
    select:
        k = key
        j = key
        n = count()
query over_fixed:
    from per_fixed
    select:
        k
        j
        n
query per_equal:
    from rhs
    where id == key
    group by:
        key
        id
    select:
        k = key
        j = key
        id
        n = count()
query per_held:
    from rhs
    group by:
        key
        id
    select:
        k = key
        j = key
        id
        n = count()
    having:
        id == 2
query per_next:
    from rhs
    let c = key + 1
    group by:
        key
        c
    select:
        k = key
        j = key
        c
        n = count()
query per_determined:
    from rhs
    let c = key > 2
    group by:
        key
        c
    select:
        k = key
        j = key
        c
        n = count()
query per_alias_fixed:
    from rhs
    let c = id + 1
    let d = c
    where d == 3
    group by:
        key
        c
    select:
        k = key
        j = key
        n = count()
query joined_swapped:
    from lhs
    let x = rhs
    inner join x on x.id == lhs.id
    select:
        a = lhs.id
        b = x.id
        k = lhs.key
query loose_rows:
    from rhs
    let l = lhs
    inner join l on l.key == rhs.key
    select:
        key = rhs.key
        a = l.id
        c = rhs.id >= 2
query per_loose:
    from loose_rows
    group by:
        c
        key
    select:
        key
        c
        n = count()
query per_loose_fixed:
    from loose_rows
    where key == 1
    group by:
        key
        c
        a
    select:
        a
        c
        n = count()
query per_image:
    from rhs
    let k = 3 - -id * 2
    group by:
        k
        key
    select:
        k
        j = k
        key
        n = count()
query per_two_images:
    from rhs
    let j = id + 1
    group by:
        id
        j
        key
    select:
        id
        j
        key
        n = count()
query per_regrouped:
    from per_image
    group by:
        k
        j
    select:
        k
        j
        n = count()
query per_regrouped_fixed:
    from per_image
    where k == 1
    group by:
        k
        j
    select:
        k
        j
        n = count()
query computed_rows:
    from rhs
    select:
        k = id + 1
        key
query per_alias:
    from computed_rows
    let a = k * 2
    group by:
        k
        a
    select:
        k
        a
        n = count()
query per_float_fixed:
    from rhs
    where Float(id) == -2.0
    group by:
        key
        id
    select:
        k = key
        j = key
        n = count()
query per_not_fixed:
    from rhs
    where not (id != 2)
    group by:
        key
        id
    select:
        k = key
        j = key
        n = count()
query per_pair_named:
    from rhs
    group by:
        key
        id
    select:
        k = key
        j = key
        id
        n = count()
query reader_fixed:
    from per_pair_named
    let i = id
    where i == 2
    select:
        k
        j
        n
query reader_not_fixed:
    from per_pair_named
    where not (id != 2)
    select:
        k
        j
        n
query rows_fixed:
    from rhs
    where id == 2
    select:
        k = key
        j = key
        n = id
query let_rows_fixed:
    from let_rows
    where id == 2
    select:
        k = key
        j = key
        n = id
query reader_null_fixed:
    from per_pair_named
    where k is None
    select:
        k = id
        n
"""
)
# A relationship call over the shape of rhs, which the guarded witness below
# changes.
_RELATED_INPUT = """relationship key_to_id(a: Row, b: Row):
    a.key == b.id
query related:
    from rhs
    where key_to_id(rhs, rhs)
    select:
        id
        key
"""
_DERIVED_SELECT = "    select:\n        a = lhs.id\n        b = {}\n"
_DERIVED_COUNTS = (
    "    group by lhs.{}\n    select:\n        k = lhs.{}\n"
    "        n = count(lhs.id)\n        m = count(g.n)\n"
)
# JOINs onto inputs that live completion materializes, whose keys a live `on`
# matches once they are materialized (PL.61 (1)), and onto a filtered query,
# whose keys it matches as its relation carries them.
DERIVED_JOINS = {
    **{
        f"grouped_{kind}": (
            f"    let g = per_key\n    {kind} join g on g.key == lhs.key\n"
            + _DERIVED_SELECT.format("g.n")
        )
        for kind in ("inner", "left", "right", "full")
    },
    # GROUP BY a key: the groups determine their source rows.
    "grouped_unique": "    let g = per_id\n    inner join g on g.id == lhs.key\n"
    + _DERIVED_SELECT.format("g.n"),
    "grouped_pair": (
        "    let g = per_pair\n    inner join g on lhs.id == g.id and lhs.key == g.key\n"
        + _DERIVED_SELECT.format("g.n")
    ),
    "over_grouped": "    let r = over_id\n    left join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.n"),
    # Its groups determine their source rows, outside the JOIN's active
    # factors; an aggregate's grain keeps the active ones (before: `check`
    # raised `ValueError`).
    **{
        f"over_grouped_{kind}_counts": (
            f"    let r = over_id\n    {kind} join r on r.id == lhs.key\n"
            "    group by lhs.id\n    select:\n        k = lhs.id\n"
            "        m = count(r.n)\n        c = count()\n        x = max(r.n)\n"
        )
        for kind in ("inner", "left", "right", "full")
    },
    "joined_query": "    let r = joined\n    inner join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.id"),
    # A `let`, a computed value, a WHERE `any(...)` or relationship call, a
    # window or a DISTINCT also materializes the input; a filter, an order and
    # a limit do not.
    "computed_query": "    let r = computed\n    inner join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.c"),
    "filtered_query": "    let r = filtered\n    left join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.key"),
    "let_query": "    let r = let_rows\n    inner join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.key"),
    "windowed_query": "    let r = windowed\n    inner join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.rn"),
    "distinct_query": "    let r = distinct_rows\n    left join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.key"),
    "any_query": "    let r = any_rows\n    inner join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.key"),
    "over_any_query": "    let r = over_any\n    left join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.key"),
    "related_query": "    let r = related\n    inner join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.key"),
    # A relation let's block is materialized too; `result` declares it before
    # it reads lhs.
    "let_block": (
        "    let kids:\n        from rhs\n"
        "        select:\n            id\n            key\n"
        "    from lhs\n    inner join kids on kids.id == lhs.key\n"
        + _DERIVED_SELECT.format("kids.key")
    ),
    # A regrouping of a computed key is keyed by either column it groups.
    "computed_regroup": "    let g = per_regrouped\n    left join g on g.j == lhs.key\n"
    + _DERIVED_SELECT.format("g.n"),
    # A later JOIN's local reverse source is no grouped input's key.
    "chain_local": (
        "    let g = per_key\n    inner join g on g.key == lhs.key\n"
        "    let r = rhs\n    inner join r on r.key == g.key\n"
        + _DERIVED_SELECT.format("r.id")
    ),
    # `grouped_one` for an INNER JOIN, and the replay that 0.2.2 refused.
    "grouped_counts": "    let g = per_key\n    inner join g on g.key == lhs.id\n"
    + _DERIVED_COUNTS.format("key", "key"),
    "unique_inner_counts": "    let g = per_id\n    inner join g on g.id == lhs.key\n"
    + _DERIVED_COUNTS.format("id", "id"),
    "unique_left_counts": "    let g = per_id\n    left join g on g.id == lhs.key\n"
    + _DERIVED_COUNTS.format("id", "id"),
    "pair_counts": (
        "    let g = per_pair\n    inner join g on g.key == lhs.key and g.id == lhs.id\n"
        + _DERIVED_COUNTS.format("key", "key")
    ),
    "right_unique_counts": (
        "    let g = per_id\n    right join g on g.id == lhs.key\n"
        "    group by g.id\n    select:\n        k = g.id\n        n = count(lhs.id)\n"
    ),
    # No `grouped_one` where the `on` matches a value of a grouped input, or
    # only some of its GROUP BY keys.
    "grouped_value_max": (
        "    let g = per_key\n    inner join g on g.n == lhs.key\n"
        "    group by lhs.id\n    select:\n        k = lhs.id\n"
        "        n = max(lhs.id)\n        m = max(g.n)\n"
    ),
    "grouped_value_by_right": (
        "    let g = per_key\n    left join g on g.n == lhs.key\n"
        "    group by g.key\n    select:\n        k = g.key\n        n = count(lhs.id)\n"
    ),
    "grouped_part_max": (
        "    let g = per_pair\n    inner join g on g.id == lhs.key\n"
        "    group by lhs.id\n    select:\n        k = lhs.id\n"
        "        n = max(lhs.id)\n        m = max(g.n)\n"
    ),
    # The left input's image too: a FROM input grouped by a key keeps no
    # dependency of its groups on their source rows.
    "from_grouped_unique": (
        "    from per_id\n    let s = lhs\n    inner join s on s.id == per_id.id\n"
        "    select:\n        a = per_id.id\n        b = s.key\n"
    ),
    "from_grouped_counts": (
        "    from per_id\n    let s = lhs\n    left join s on s.id == per_id.id\n"
        "    group by per_id.id\n    select:\n        k = per_id.id\n"
        "        n = count(s.id)\n"
    ),
    # An outer JOIN's left side determines a joined query's rows only where
    # `check` proves it, WHERE holding its key included.
    "right_joined_counts": (
        "    let r = joined\n    right join r on r.id == lhs.key\n"
        "    group by r.id\n    select:\n        k = r.id\n        n = count(lhs.id)\n"
    ),
    # An input whose key an `on` matches pins a later JOIN's rows, a
    # materialized one included.
    **{
        f"pinned_{name}": (
            f"    let r = {query}\n    inner join r on r.{key} == lhs.key\n"
            f"    let p = rhs\n    left join p on p.key == r.{key}\n"
            "    group by lhs.id\n    select:\n        k = lhs.id\n"
            "        n = count(p.id)\n"
        )
        for name, query, key in (
            ("filtered", "filtered", "id"),
            ("grouped", "per_key", "key"),
            ("unique", "per_id", "id"),
        )
    },
    "pinned_joined": (
        "    let r = joined\n    inner join r on r.id == lhs.key\n"
        "    let p = rhs\n    left join p on p.key == r.id\n"
        "    group by lhs.id\n    select:\n        k = lhs.id\n"
        "        n = max(p.id)\n        m = min(r.id)\n"
    ),
    "full_joined_held": (
        "    let r = joined\n    full join r on r.id == lhs.key\n    where r.id == 1\n"
        "    group by r.id\n    select:\n        k = r.id\n        n = count(lhs.id)\n"
    ),
    # Every output that selects one GROUP BY key is one value class however
    # it is spelled, a key read from the GROUP BY items, so `on` one of them
    # proves `grouped_one`, directly and through a reader.
    "let_grouped": "    let g = per_let\n    inner join g on g.k == lhs.key\n"
    + _DERIVED_SELECT.format("g.n"),
    "let_grouped_counts": "    let g = per_let\n    inner join g on g.k == lhs.key\n"
    + _DERIVED_COUNTS.format("id", "id"),
    "twice_grouped_counts": "    let g = per_twice\n    left join g on g.id == lhs.key\n"
    + _DERIVED_COUNTS.format("id", "id"),
    "dup_grouped_counts": "    let g = per_dup\n    inner join g on g.x == lhs.key\n"
    + _DERIVED_COUNTS.format("id", "id"),
    "over_let_by_right": (
        "    let r = over_let\n    inner join r on r.id == lhs.key\n"
        "    group by r.id\n    select:\n        k = r.id\n        n = count(lhs.id)\n"
    ),
    # A `let` alias of a field is in that field's value class.
    "let_alias_query": "    let r = let_alias\n    inner join r on r.id == lhs.key\n"
    + _DERIVED_SELECT.format("r.d"),
    "over_alias_by_right": (
        "    let r = over_alias\n    inner join r on r.id == lhs.key\n"
        "    group by r.id\n    select:\n        k = r.id\n        n = count(lhs.id)\n"
    ),
    # A selected computed GROUP BY key is a key too; MySQL emits no such key.
    "computed_grouped_counts": (
        "    let g = per_computed\n    left join g on g.k == lhs.key\n"
        + _DERIVED_COUNTS.format("id", "id")
    ),
    # A strict input key inside the GROUP BY items keys the groups.
    "input_key_counts": "    let g = per_id_key\n    inner join g on g.k == lhs.key\n"
    + _DERIVED_COUNTS.format("id", "id"),
    "over_input_key_counts": (
        "    from over_id_key\n    let s = lhs\n"
        "    inner join s on s.key == over_id_key.k and s.key == over_id_key.j\n"
        "    group by over_id_key.k\n    select:\n        k = over_id_key.k\n"
        "        n = count(s.id)\n"
    ),
    # `select distinct` keys its whole row; a keyless EXCEPT ALL is its own
    # row domain, which a set-insensitive aggregate reads.
    "distinct_over_twice": (
        "    from distinct_twice\n    let s = lhs\n"
        "    inner join s on s.key == distinct_twice.k and s.key == distinct_twice.j\n"
        "    group by distinct_twice.k\n    select:\n        k = distinct_twice.k\n"
        "        n = count(s.id)\n"
    ),
    # A key's columns are a set, whatever order a reader lists them in.
    "reversed_pair_counts": (
        "    from pair_reversed\n    let s = lhs\n"
        "    inner join s on s.key == pair_reversed.key\n"
        "    group by:\n        pair_reversed.key\n        pair_reversed.c\n"
        "    select:\n        k = pair_reversed.key\n        n = count(s.id)\n"
    ),
    "distinct_reversed_pair_counts": (
        "    from distinct_pair_reversed\n    let s = lhs\n"
        "    inner join s on s.key == distinct_pair_reversed.key\n"
        "    group by:\n        distinct_pair_reversed.key\n"
        "        distinct_pair_reversed.c\n"
        "    select:\n        k = distinct_pair_reversed.key\n"
        "        n = count(s.id)\n"
    ),
    "except_over_twice": (
        "    from except_twice\n    let s = lhs\n"
        "    inner join s on s.key == except_twice.k\n"
        "    group by except_twice.k\n    select:\n        k = except_twice.k\n"
        "        n = count_distinct(s.id)\n"
    ),
    # At most one row is keyed by no column (`limit 1`, an EXCEPT of a query
    # by itself); WHERE or HAVING that fixes a GROUP BY item, an item equal to
    # or computed from the key, and a key computed one to one from an input
    # key leave the key selected twice a key.
    **{
        f"{name}_counts": (
            f"    from {query}\n    let s = lhs\n"
            f"    {kind} join s on s.key == {query}.k and s.key == {query}.j\n"
            f"    group by {query}.k\n    select:\n        k = {query}.k\n"
            "        n = count(s.id)\n"
        )
        for name, query, kind in (
            ("limited", "over_limited", "inner"),
            ("except_self", "except_twice", "inner"),
            ("fixed", "per_fixed", "inner"),
            ("over_fixed", "over_fixed", "inner"),
            ("equal", "per_equal", "inner"),
            ("held", "per_held", "inner"),
            ("computed_next", "per_next", "left"),
            ("computed_image", "per_image", "left"),
            ("determined", "per_determined", "left"),
            ("computed_alias_fixed", "per_alias_fixed", "left"),
            # A reader's own WHERE fixes its input's key column, also over a
            # query that completion materializes (a rebound fragment).
            ("reader_fixed", "reader_fixed", "inner"),
            ("let_rows_fixed", "let_rows_fixed", "left"),
        )
    },
    # A reader's own WHERE fixes its input's key column, to a value or to
    # NULL (`is None`, the GROUP BY key being one strict value), and one that
    # fixes the key `id` of rhs keeps at most one row: single matches.
    **{
        f"{name}_match": (
            f"    let g = {name}\n    inner join g on g.k == lhs.id\n"
            + _DERIVED_SELECT.format("g.n")
        )
        for name in (
            "reader_fixed",
            "reader_null_fixed",
            "rows_fixed",
            "let_rows_fixed",
        )
    },
    # A NULL-extended relation of at most one row keeps the keys it holds
    # beside the key with no column.
    **{
        f"{kind}_limited": (
            f"    let g = over_limited\n    {kind} join g on g.k == lhs.id\n"
            + _DERIVED_SELECT.format("g.n")
        )
        for kind in ("left", "full")
    },
    # An `on` that reads no column of a relation of at most one row, a CROSS
    # JOIN onto it or onto an EXCEPT of a query by itself, or an equality of
    # its own columns, matches no key, the key with no column neither.
    **{
        name: f"    let g = {query}\n    {join}\n" + _DERIVED_SELECT.format("g.n")
        for name, query, join in (
            ("cross_limited", "over_limited", "cross join g"),
            ("cross_except_self", "except_twice", "cross join g"),
            ("own_columns_limited", "over_limited", "inner join g on g.k == g.j"),
        )
    },
    "cross_from_limited": (
        "    from over_limited\n    let s = lhs\n    cross join s\n"
        "    select:\n        a = over_limited.n\n        b = s.id\n"
    ),
    # A reader of a JOIN whose select orders the classes otherwise.
    "over_swapped": "    let s = joined_swapped\n    inner join s on s.k == lhs.key\n"
    + _DERIVED_SELECT.format("s.a"),
    # Grouped queries over a keyless input whose key lists its classes out
    # of the order of their outputs, as selected or once WHERE fixes `key`.
    "loose_swapped": "    let g = per_loose\n    left join g on g.key == lhs.id\n"
    + _DERIVED_SELECT.format("g.n"),
    "loose_fixed_swapped": "    let g = per_loose_fixed\n    left join g on g.a == lhs.id\n"
    + _DERIVED_SELECT.format("g.n"),
    # `on` matches the key of a reader whose `let` renames it, on the JOIN
    # side too.
    "over_alias_by_left": "    let g = over_alias\n    inner join g on g.id == lhs.key\n"
    + _DERIVED_COUNTS.format("id", "id"),
    # Each image of the input key `id` among the GROUP BY items keys the
    # groups: `j` alone keys `per_two_images`, as `id` does.
    "computed_second_image_counts": (
        "    from per_two_images\n    let s = lhs\n"
        "    left join s on s.key == per_two_images.j\n"
        "    group by per_two_images.j\n    select:\n"
        "        k = per_two_images.j\n        n = count(s.id)\n"
    ),
    # A regrouping query's keys read its input's columns, not the computed
    # key behind them: `j` alone keys `per_regrouped`, as `k` does.
    "computed_regroup_counts": (
        "    from per_regrouped\n    let s = lhs\n"
        "    left join s on s.key == per_regrouped.j\n"
        "    group by per_regrouped.j\n    select:\n        k = per_regrouped.j\n"
        "        n = count(s.id)\n"
    ),
    # WHERE reads the regrouped columns: `k == 1` fixes `k` and `j` with it,
    # so `per_regrouped_fixed` keeps at most one row, keyed by no column.
    "computed_regroup_fixed_counts": (
        "    from per_regrouped_fixed\n    let s = lhs\n"
        "    left join s on s.key == per_regrouped_fixed.n\n"
        "    group by per_regrouped_fixed.n\n    select:\n"
        "        k = per_regrouped_fixed.n\n        n = count(s.id)\n"
    ),
    # A key that reads a computed column of another query reads that column,
    # and its image `a` alone keys `per_alias`, as `k` does.
    "computed_alias_counts": (
        "    from per_alias\n    let s = lhs\n"
        "    left join s on s.key == per_alias.a\n"
        "    group by per_alias.a\n    select:\n        k = per_alias.a\n"
        "        n = count(s.id)\n"
    ),
    "intersect_over_input_key": (
        "    from intersect_id_key\n    let s = lhs\n"
        "    inner join s on s.key == intersect_id_key.k"
        " and s.key == intersect_id_key.j\n"
        "    group by intersect_id_key.k\n    select:\n"
        "        k = intersect_id_key.k\n        n = count(s.id)\n"
    ),
}


def _join_signatures(plan_joins, operators):
    """Each JOIN's classes, keys, FDs and grain, live or compiled, in order."""
    from pietto._project.project_query_block_ir_verification import (
        _actual_fd_signatures,
        _actual_key_signatures,
        _class_signatures,
    )

    def grain(value):
        positions = {factor.identity: i for i, factor in enumerate(value.factors)}
        return (
            value.state.value,
            tuple(positions[f] for f in value.active),
            tuple(
                (
                    tuple(positions[f] for f in d.determinants),
                    tuple(positions[f] for f in d.dependents),
                )
                for d in value.dependencies
            ),
        )

    return tuple(
        (
            _class_signatures(p),
            _actual_key_signatures(p),
            _actual_fd_signatures(p),
            grain(p.grain),
        )
        for p in (*(j.properties for j in plan_joins), *operators)
    )


def _derived_result(name):
    """`query result:` with the JOIN of `DERIVED_JOINS[name]`, which reads lhs
    unless it names its own FROM input, after the relation lets it declares
    first, if any."""
    body = DERIVED_JOINS[name]
    own_from = re.search(r"^    from ", body, re.MULTILINE)
    return "query result:\n" + ("" if own_from else "    from lhs\n") + body


def _derived_artifact(directory, target, name):
    item = emission.join_witness(
        target,
        {
            "main.pietto": DERIVED_INPUT_HEADER.format(target=target)
            + _RELATED_INPUT
            + _derived_result(name)
        },
    )
    _, original = emission.build_case(
        directory, item["source"], item["contract"], item["policy"]
    )
    assert original.status == "VERIFIED", original.blockers
    assert original.artifact is not None
    return original.artifact


# The PostgreSQL SQL of four queries whose key, or own row domain, now has
# its own proof: `select distinct`, an input key inside the GROUP BY items,
# read plainly or through INTERSECT, and a keyless EXCEPT ALL; the same
# bytes as before these proofs.
_KEPT_KEY_SQL = {
    "distinct_over_twice": ", ".join(
        (
            'WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."key value" AS "c0",'
            ' "s0"."order.id" AS "c1", COUNT(*) AS "c2" FROM "public"."phase66'
            ' rhs é" AS "s0" GROUP BY "s0"."key value", "s0"."order.id")',
            '"p1" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", "t1"."c0"'
            ' AS "c1", "t1"."c2" AS "c2" FROM "p0" AS "t1")',
            '"p2" ("c0", "c1") AS (SELECT "s1"."c0" AS "c0", "s1"."c1" AS "c1"'
            ' FROM "p1" AS "s1")',
            '"p3" ("c0", "c1") AS (SELECT DISTINCT "t0"."c0" AS "c0",'
            ' "t0"."c1" AS "c1" FROM "p2" AS "t0")',
            '"p4" ("c0", "c1", "c2", "c3") AS (SELECT "m0"."c0" AS "c0",'
            ' "m0"."c1" AS "c1", "m1"."order.id" AS "c2", "m1"."key value" AS'
            ' "c3" FROM "p3" AS "m0" INNER JOIN "public"."phase66 lhs é" AS'
            ' "m1" ON (("m1"."key value" = "m0"."c0") AND ("m1"."key value" ='
            ' "m0"."c1")))',
            '"p5" ("c0", "c1") AS (SELECT "t0"."c0" AS "c0", COUNT("t0"."c2")'
            ' AS "c1" FROM "p4" AS "t0" GROUP BY "t0"."c0") SELECT "t4"."c0"'
            ' AS "k", "t4"."c1" AS "n" FROM "p5" AS "t4"',
        )
    ),
    "over_input_key_counts": ", ".join(
        (
            'WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."order.id" AS "c0",'
            ' "s0"."key value" AS "c1", COUNT(*) AS "c2" FROM'
            ' "public"."phase66 rhs é" AS "s0" GROUP BY "s0"."order.id",'
            ' "s0"."key value")',
            '"p1" ("c0", "c1", "c2", "c3") AS (SELECT "t1"."c0" AS "c0",'
            ' "t1"."c0" AS "c1", "t1"."c1" AS "c2", "t1"."c2" AS "c3" FROM'
            ' "p0" AS "t1")',
            '"p2" ("c0", "c1", "c2", "c3") AS (SELECT "s1"."c0" AS "c0",'
            ' "s1"."c1" AS "c1", "s1"."c2" AS "c2", "s1"."c3" AS "c3" FROM'
            ' "p1" AS "s1")',
            '"p3" ("c0", "c1", "c2", "c3", "c4", "c5") AS (SELECT "m0"."c0" AS'
            ' "c0", "m0"."c1" AS "c1", "m0"."c2" AS "c2", "m0"."c3" AS "c3",'
            ' "m1"."order.id" AS "c4", "m1"."key value" AS "c5" FROM "p2" AS'
            ' "m0" INNER JOIN "public"."phase66 lhs é" AS "m1" ON (("m1"."key'
            ' value" = "m0"."c0") AND ("m1"."key value" = "m0"."c1")))',
            '"p4" ("c0", "c1") AS (SELECT "t0"."c0" AS "c0", COUNT("t0"."c4")'
            ' AS "c1" FROM "p3" AS "t0" GROUP BY "t0"."c0") SELECT "t4"."c0"'
            ' AS "k", "t4"."c1" AS "n" FROM "p4" AS "t4"',
        )
    ),
    "except_over_twice": ", ".join(
        (
            'WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."key value" AS "c0",'
            ' "s0"."order.id" AS "c1", COUNT(*) AS "c2" FROM "public"."phase66'
            ' rhs é" AS "s0" GROUP BY "s0"."key value", "s0"."order.id")',
            '"p1" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", "t1"."c0"'
            ' AS "c1", "t1"."c2" AS "c2" FROM "p0" AS "t1")',
            '"p2" ("c0", "c1", "c2") AS ((SELECT "o0"."c0" AS "c0", "o0"."c1"'
            ' AS "c1", "o0"."c2" AS "c2" FROM "p1" AS "o0") EXCEPT ALL (SELECT'
            ' "o1"."c0" AS "c0", "o1"."c1" AS "c1", "o1"."c2" AS "c2" FROM'
            ' "p1" AS "o1"))',
            '"p3" ("c0", "c1", "c2", "c3", "c4") AS (SELECT "m0"."c0" AS "c0",'
            ' "m0"."c1" AS "c1", "m0"."c2" AS "c2", "m1"."order.id" AS "c3",'
            ' "m1"."key value" AS "c4" FROM "p2" AS "m0" INNER JOIN'
            ' "public"."phase66 lhs é" AS "m1" ON ("m1"."key value" ='
            ' "m0"."c0"))',
            '"p4" ("c0", "c1") AS (SELECT "t0"."c0" AS "c0", COUNT(DISTINCT'
            ' "t0"."c3") AS "c1" FROM "p3" AS "t0" GROUP BY "t0"."c0") SELECT'
            ' "t3"."c0" AS "k", "t3"."c1" AS "n" FROM "p4" AS "t3"',
        )
    ),
    "intersect_over_input_key": ", ".join(
        (
            'WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."order.id" AS "c0",'
            ' "s0"."key value" AS "c1", COUNT(*) AS "c2" FROM'
            ' "public"."phase66 rhs é" AS "s0" GROUP BY "s0"."order.id",'
            ' "s0"."key value")',
            '"p1" ("c0", "c1", "c2", "c3") AS (SELECT "t1"."c0" AS "c0",'
            ' "t1"."c0" AS "c1", "t1"."c1" AS "c2", "t1"."c2" AS "c3" FROM'
            ' "p0" AS "t1")',
            '"p2" ("c0", "c1", "c2", "c3") AS ((SELECT "o0"."c0" AS "c0",'
            ' "o0"."c1" AS "c1", "o0"."c2" AS "c2", "o0"."c3" AS "c3" FROM'
            ' "p1" AS "o0") INTERSECT DISTINCT (SELECT "o1"."c0" AS "c0",'
            ' "o1"."c1" AS "c1", "o1"."c2" AS "c2", "o1"."c3" AS "c3" FROM'
            ' "p1" AS "o1"))',
            '"p3" ("c0", "c1", "c2", "c3", "c4", "c5") AS (SELECT "m0"."c0"'
            ' AS "c0", "m0"."c1" AS "c1", "m0"."c2" AS "c2", "m0"."c3" AS'
            ' "c3", "m1"."order.id" AS "c4", "m1"."key value" AS "c5" FROM'
            ' "p2" AS "m0" INNER JOIN "public"."phase66 lhs é" AS "m1" ON'
            ' (("m1"."key value" = "m0"."c0") AND ("m1"."key value" ='
            ' "m0"."c1")))',
            '"p4" ("c0", "c1") AS (SELECT "t0"."c0" AS "c0", COUNT("t0"."c4")'
            ' AS "c1" FROM "p3" AS "t0" GROUP BY "t0"."c0") SELECT "t3"."c0"'
            ' AS "k", "t3"."c1" AS "n" FROM "p4" AS "t3"',
        )
    ),
}


@pytest.mark.parametrize("name", _KEPT_KEY_SQL)
def test_a_proved_grouped_key_keeps_its_sql(tmp_path, name):
    """A JOIN over a query that keeps a key of its grouped input by its own
    proof emits VERIFIED SQL, byte for byte as before the positional key
    was replaced."""
    artifact = _derived_artifact(tmp_path, "postgres", name)
    assert artifact.rendered.sql.decode() == _KEPT_KEY_SQL[name]


@pytest.mark.parametrize(
    "target,name",
    [
        (target, name)
        for target in ("postgres", "mysql")
        for name in DERIVED_JOINS
        # MySQL has no FULL JOIN and blocks a computed GROUP BY key
        # (PIE-B1002), which computed_query does not group by.
        if target == "postgres"
        or not ("full" in name or ("computed" in name and name != "computed_query"))
    ],
)
def test_joins_onto_derived_inputs_replay_their_live_facts(tmp_path, target, name):
    """PL.61 (1): the replay rebuilds each JOIN's keys, FDs and grain, each
    aggregate's orphan-free dependencies, the aggregate evidence and the
    selected output by the live law for the JOINs of `DERIVED_JOINS`, and an
    aggregate over a JOIN onto a query grouped by a key replays (PL.62
    (3))."""
    from pietto._project.project_joined_aggregation import (
        ProjectConcreteJoinedAggregation,
        compiled_orphan_free_dependencies,
        orphan_free_dependencies,
    )

    artifact = _derived_artifact(tmp_path, target, name)
    candidate = _compare(artifact)
    live = artifact.request.plan.joins
    compiled = tuple(o for o in candidate.request.plan.ir.operators if o.kind == "join")
    assert len(live) == len(compiled)
    signatures = _join_signatures(
        live, tuple(o.properties.relational for o in compiled)
    )
    assert signatures[: len(live)] == signatures[len(live) :]

    def dependencies(items, grain):
        positions = {factor.identity: i for i, factor in enumerate(grain.factors)}
        return tuple(
            (
                tuple(positions[f] for f in d.determinants),
                tuple(positions[f] for f in d.dependents),
            )
            for d in items
        )

    records = candidate.request.plan.ir.completed.root.records
    sources = tuple(
        source
        for source in (a.authority.source for a in artifact.request.plan.aggregations)
        if type(source) is ProjectConcreteJoinedAggregation
    )
    assert tuple(
        dependencies(
            orphan_free_dependencies(occurrence),
            source.input_filter.joined_semantics.multifact_region.final_properties.relational.grain,
        )
        for source in sources
        for occurrence in source.aggregates
    ) == tuple(
        dependencies(
            compiled_orphan_free_dependencies(
                candidate.request.plan.ir,
                evidence.region,
                evidence.stage,
                records[value].get("arguments"),
            ),
            evidence.region.final_properties.grain,
        )
        for evidence in candidate.request.plan.aggregate_evidence
        for value in evidence.stage.record.get("values")
    )
    _live(artifact)


def _replayed_keys(directory, item, kind):
    """The key count of each compiled `kind` operator of a VERIFIED witness,
    after its compiled replay and its verifier rebuilt each JOIN's facts as
    live."""
    _, original = emission.build_case(
        directory, item["source"], item["contract"], item["policy"]
    )
    assert original.status == "VERIFIED", original.blockers
    artifact = original.artifact
    assert artifact is not None
    candidate = _compare(artifact, refinement=False)
    operators = candidate.request.plan.ir.operators
    live = artifact.request.plan.joins
    compiled = tuple(o for o in operators if o.kind == "join")
    signatures = _join_signatures(
        live, tuple(o.properties.relational for o in compiled)
    )
    assert signatures[: len(live)] == signatures[len(live) :]
    _live(artifact)
    return tuple(len(o.properties.relational.keys) for o in operators if o.kind == kind)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_an_except_that_reads_a_capturing_limit_replays_no_key(tmp_path, target):
    """An EXCEPT of a query by itself that reads a capturing let's `limit`
    has no key with no column, live, compiled or verified: MySQL may run
    that `limit` in each of its two reads (before: that key)."""
    item = emission.join_witness(
        target,
        {
            "main.pietto": JOINED_AGGREGATE_HEADER.format(target=target)
            + "query lateral_pick:\n    let pick:\n        capture rhs\n"
            "        from lhs\n        where lhs.key == rhs.key\n"
            "        select:\n            id\n        limit 1\n    from rhs\n"
            "    let o = pick\n    inner join o on True\n    select:\n"
            "        k = key\n        m = o.id\n"
            "query except_lateral:\n    except all lateral_pick, lateral_pick\n"
            "query result:\n    from lhs\n    let g = except_lateral\n"
            "    inner join g on g.k == lhs.key\n" + _DERIVED_SELECT.format("g.m")
        },
    )
    assert _replayed_keys(tmp_path, item, "set") == (0,)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("clause", ("where", "having"))
def test_a_null_extended_grouping_that_fixes_every_key_keeps_its_key(
    tmp_path, target, clause
):
    """`one` fixes its only GROUP BY key, so it keeps at most one row, keyed
    by no column and still by `id`, as `main` keyed it: the LEFT JOIN that
    NULL-extends it drops the first and keeps the second, which `result`'s
    `on` matches through `per_side`, live, compiled and verified alike
    (before: PIE-S2333, as no key stood for `main`'s)."""
    grouped = "    group by id\n    select:\n        id\n        n = count()\n"
    fixed = f"    {clause} id == 2\n"
    item = emission.join_witness(
        target,
        {
            "main.pietto": JOINED_AGGREGATE_HEADER.format(target=target)
            + "query one:\n    from rhs\n"
            + (fixed + grouped if clause == "where" else grouped + fixed)
            + "query side:\n    from lhs\n    left join one on one.id == lhs.id\n"
            "    select:\n        fid = one.id\n        lid = lhs.id\n"
            "query per_side:\n    from side\n    group by:\n        fid\n"
            "        lid\n    select:\n        fid\n        lid\n        n = count()\n"
            "query result:\n    from lhs\n    let g = per_side\n"
            "    inner join g on g.fid == lhs.key\n"
            + _DERIVED_COUNTS.format("id", "id")
        },
    )
    assert _replayed_keys(tmp_path, item, "aggregate") == (2, 2, 1)


def test_a_wide_group_of_keys_that_determine_each_other_replays_one_key(tmp_path):
    """`wide` groups by `xi` and `ji = xi + 1`, which determine each other,
    for 20 fields: the live and the compiled law, and the compiled verifier,
    key its groups by the `xi` alone, which `result`'s `on` matches (before:
    2**20 keys, which no build finished)."""
    width = 20
    names = range(1, width + 1)
    item = emission.join_witness(
        "postgres",
        {
            "main.pietto": "shape Row:\n    id: Int\n    key: Int | None\n"
            + "".join(f"    x{i}: Int\n" for i in names)
            + "    row_key = unique(id)\n"
            'source lhs: Row = postgres.table("lhs")\n'
            'source rhs: Row = postgres.table("rhs")\n'
            "query wide:\n    from rhs\n"
            + "".join(f"    let j{i} = x{i} + 1\n" for i in names)
            + "    group by:\n"
            + "".join(f"        x{i}\n        j{i}\n" for i in names)
            + "    select:\n"
            + "".join(f"        x{i}\n        j{i}\n" for i in names)
            + "        n = count()\n"
            "query result:\n    from lhs\n    let w = wide\n    inner join w on "
            + " and ".join(f"w.x{i} == lhs.x{i}" for i in names)
            + "\n    group by lhs.key\n    select:\n        k = lhs.key\n"
            "        n = count(lhs.id)\n"
        },
    )
    contract = json.loads(item["contract"])
    for source in contract["sources"]:
        identity = source["fields"][0]
        source["fields"].extend(
            identity | {"ordinal": i + 1, "name": f"x{i}", "column": f"x{i}"}
            for i in names
        )
    item |= {"contract": emission.encoded(contract).decode()}
    assert _replayed_keys(tmp_path, item, "aggregate")[0] == 1


def _nested_groups(levels):
    """`g1`..`g<levels>`, each grouping by every column `c` of the last after
    `c + 1`, from `rhs`'s `x1` and `x2`."""
    text, columns, previous = "", ("x1", "x2"), "rhs"
    for level in range(1, levels + 1):
        items = tuple(n for c in columns for n in (f"{c}_{level}", c))
        listed = "".join(f"        {n}\n" for n in items)
        text += (
            f"query g{level}:\n    from {previous}\n"
            + "".join(f"    let {c}_{level} = {c} + 1\n" for c in columns)
            + f"    group by:\n{listed}    select:\n{listed}        n = count()\n"
        )
        columns, previous = items, f"g{level}"
    return text


@pytest.mark.parametrize(
    ("key", "body", "counts"),
    (
        (
            "x1",
            "query w:\n    from rhs\n"
            + "".join(f"    let f{k} = x1 + {k}\n" for k in range(1, 17))
            + "    group by:\n"
            + "".join(f"        f{k}\n" for k in range(1, 17))
            + "        x1\n    select:\n"
            + "".join(f"        f{k}\n" for k in range(1, 17))
            + "        x1\n        n = count()\n",
            (2,),
        ),
        (
            "x1, x2",
            _nested_groups(5)
            + "query w:\n    from g5\n    select:\n        x1\n        x2\n        n\n",
            (4, 16, 2, 6, 20),
        ),
    ),
    ids=("closed_forms_first", "nested"),
)
def test_wide_and_nested_groups_replay_the_keys_main_gave(tmp_path, key, body, counts):
    """`w` groups by 16 forms of `x1` before `x1`, or reads five nested
    groupings, each by every column `c` of the last after `c + 1`, and
    `result` JOINs it: the live and the compiled law, and both verifiers,
    keep the key that `main` gave, by the field itself, past 16 choices and
    past 64 choices of a grouping (before: only the key by `x1 + 1`, and
    4**5 keys)."""
    names = ("x1", "x2")
    item = emission.join_witness(
        "postgres",
        {
            "main.pietto": "shape Row:\n    id: Int\n    key: Int | None\n"
            "    x1: Int\n    x2: Int\n"
            f"    row_key = unique(id)\n    x_key = unique({key})\n"
            'source lhs: Row = postgres.table("lhs")\n'
            'source rhs: Row = postgres.table("rhs")\n'
            + body
            + "query result:\n    from lhs\n    let a = w\n"
            "    inner join a on a.n == lhs.key\n    select:\n        k = lhs.id\n"
        },
    )
    contract = json.loads(item["contract"])
    for source in contract["sources"]:
        identity = source["fields"][0]
        source["fields"].extend(
            identity | {"ordinal": i, "name": name, "column": name}
            for i, name in enumerate(names, 2)
        )
    item |= {"contract": emission.encoded(contract).decode()}
    assert _replayed_keys(tmp_path, item, "aggregate") == counts


# `w` groups by two pairs `yi`, `ji = yi + 1`, or keeps the key `id` of `g`,
# which groups by `j = id + 1` first and `id`.
_PAIRED_GROUP = (
    "query w:\n    from rhs\n    let j1 = y1 + 1\n    let j2 = y2 + 1\n"
    "    group by:\n        y1\n        j1\n        y2\n        j2\n"
    "    select:\n        y1\n        j1\n        y2\n        j2\n        n = count()\n"
)
_KEPT_IMAGE = (
    "query g:\n    from rhs\n    let j = id + 1\n    group by:\n        j\n"
    "        id\n    select:\n        j\n        id\n        n = count()\n"
    "query w:\n    from g\n    select:\n        id\n        n\n"
)


@pytest.mark.parametrize(
    ("body", "counts"),
    ((_PAIRED_GROUP, (12, 36, 27, 81)), (_KEPT_IMAGE, (3, 9, 27, 81))),
    ids=("paired_group", "kept_image"),
)
def test_joins_onto_keys_that_determine_each_other_replay_a_bounded_product(
    tmp_path, body, counts
):
    """`result` JOINs `w` and then `rhs`, with three keys, three times, on a
    column that no key holds: the live and the compiled law, and the compiled
    verifier, pair every key while the pairs number at most 64 and past that
    only the keys that `main` gave, `w`'s groups by `y1` and `y2` (before:
    12, 36, 108 and 324 keys) or the key `id` that `w` keeps."""
    names = ("x1", "x2", "y1", "y2")
    item = emission.join_witness(
        "postgres",
        {
            "main.pietto": "shape Row:\n    id: Int\n    key: Int | None\n"
            + "".join(f"    {name}: Int\n" for name in names)
            + "    row_key = unique(id)\n    x1_key = unique(x1)\n"
            "    x2_key = unique(x2)\n"
            'source lhs: Row = postgres.table("lhs")\n'
            'source rhs: Row = postgres.table("rhs")\n'
            + body
            + "query result:\n    from lhs\n    let a = w\n"
            "    inner join a on a.n == lhs.key\n"
            + "".join(
                f"    let {b} = rhs\n    inner join {b} on {b}.key == lhs.key\n"
                for b in "bcd"
            )
            + "    select:\n        k = lhs.id\n        m = a.n\n"
        },
    )
    contract = json.loads(item["contract"])
    for source in contract["sources"]:
        identity = source["fields"][0]
        source["fields"].extend(
            identity | {"ordinal": i, "name": name, "column": name}
            for i, name in enumerate(names, 2)
        )
    item |= {"contract": emission.encoded(contract).decode()}
    assert _replayed_keys(tmp_path, item, "join") == counts


@pytest.mark.parametrize("reader", ("join", "plain", None))
def test_a_binding_keeps_the_group_key_its_literal_proves(tmp_path, reader):
    """Bind-safe makes the `2` of `per_image`'s `3 - -id * 2` a slot, and
    that `2` proves the GROUP BY key one to one, which proves
    `computed_image_counts`. A binding derives the key's links again: 0
    voids the proof, so it is BINDING_INVALID through the live and the
    compiled template, while another value of the `3`, or another non-zero
    one of the `2`, binds to the template's SQL. A JOIN onto `per_image`
    without an aggregate, and such a grouped query executed itself, read no
    proof of its keys, and 0 binds, as on `main`."""
    if reader is not None:
        item = emission.join_witness(
            "postgres",
            {
                "main.pietto": DERIVED_INPUT_HEADER.format(target="postgres")
                + _RELATED_INPUT
                + (
                    _derived_result("computed_image_counts")
                    if reader == "join"
                    else "query result:\n    from lhs\n    let g = per_image\n"
                    "    left join g on g.k == lhs.key\n"
                    + _DERIVED_SELECT.format("g.n")
                )
            },
            policy="bind_safe_literals",
        )
        source = item["source"]
    else:
        item = emission.fixture("postgres", "T_row_direct", "query_bind")
        source = item["source"].split("query result:", 1)[0] + (
            "query result:\n    from rows\n    let k = 3 - -id * 2\n"
            "    group by:\n        k\n        flag\n"
            "    select:\n        k\n        flag\n        n = count()\n"
        )
    _, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert original.status == "VERIFIED", original.blockers
    assert original.artifact is not None
    assert tuple(v.value for v in original.artifact.fixed_values) == (3, 2)
    built = build_compiled(original.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    for template in (
        prepare_live_template(original.artifact),
        prepare_compiled_template(loaded),
    ):
        for values in ((0, -5), (7, 1), *(() if reader == "join" else ((3, 0),))):
            bound = bind_values(template, tuple(zip(template.slots, values)))
            assert bound.artifact.rendered.sql == original.artifact.rendered.sql
        if reader == "join":
            with pytest.raises(BindingError, match="^BINDING_INVALID$"):
                bind_values(template, tuple(zip(template.slots, (3, 0))))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_an_aggregate_over_a_query_over_a_grouped_one_replays_beside_it(
    tmp_path, target, monkeypatch
):
    """Beside a query that joins `per_id` itself, `compile_query` compiles an
    aggregate over a JOIN onto `over_id`, and its bundle loads with the
    emitted SQL (before: PIE-R1999, as its replay raised `ValueError`)."""
    python_route(monkeypatch)
    from pietto.execution import compile_query, export_bundle, load_bundle

    item = emission.join_witness(
        target,
        {
            "main.pietto": DERIVED_INPUT_HEADER.format(target=target)
            + "query direct:\n    from lhs\n    let g = per_id\n"
            "    inner join g on g.id == lhs.key\n"
            + _DERIVED_SELECT.format("g.n")
            + _derived_result("over_grouped_inner_counts")
        },
    )
    _, original = emission.build_case(
        tmp_path / "build", item["source"], item["contract"], item["policy"]
    )
    assert original.status == "VERIFIED", original.blockers
    assert original.artifact is not None
    directory = tmp_path / "project"
    directory.mkdir()
    (directory / "pietto.toml").write_text(emission.CONFIG, encoding="utf-8")
    for name, text in item["source"].items():
        (directory / name).write_text(text, encoding="utf-8")
    (directory / "contract.json").write_text(item["contract"], encoding="utf-8")
    bundle = export_bundle(
        compile_query(
            directory,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=target,
            emission_contract="contract.json",
        )
    )
    loaded = load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert loaded._template.artifact.rendered.sql == original.artifact.rendered.sql


# Single matches onto inputs whose WHERE fixes `id` as `Float(id) == c` or
# `not (id != c)`: the refinement reads no NOT and no cast
# (REFINEMENT_NATIVE_SQL), so these replay here only.
_FIXED_MATCHES = {
    f"{name}_match": f"query result:\n    from lhs\n    let g = {name}\n"
    "    inner join g on g.k == lhs.id\n" + _DERIVED_SELECT.format("g.n")
    for name in ("per_float_fixed", "per_not_fixed", "reader_not_fixed")
}
# A `Text` key fixed by WHERE or HAVING, which every target compares under its
# binary collation, in the grouped query or in a reader of it.
_TEXT_FIXED = {
    f"text_{name}": text + "query result:\n    from lhs\n    let g = fixed\n"
    "    inner join g on g.id == lhs.id\n" + _DERIVED_SELECT.format("g.n")
    for name, text in (
        (
            "fixed",
            'query fixed:\n    from rhs\n    where key == "a"\n    group by:\n'
            "        key\n        id\n    select:\n        k = key\n        id\n"
            "        n = count()\n",
        ),
        (
            "reader_fixed",
            "query per_text:\n    from rhs\n    group by:\n        key\n"
            "        id\n    select:\n        k = key\n        id\n"
            '        n = count()\nquery fixed:\n    from per_text\n    where k == "a"\n'
            "    select:\n        k\n        id\n        n\n",
        ),
        (
            "having_fixed",
            "query fixed:\n    from rhs\n    group by:\n        key\n        id\n"
            "    select:\n        k = key\n        id\n        n = count()\n"
            '    having:\n        k == "a"\n',
        ),
    )
}


# Near misses, unproved live and so in the replay: from 2**53 on two `Int`
# values cast to one double, a `Float` key is never fixed, a capturing let's
# WHERE runs once for each lhs row, and a JOIN body's WHERE is not read (the
# last two read rhs keyed by `id`).
_UNFIXED_MATCHES = {
    "join_body_match": (
        "query p:\n    from rhs\n    group by:\n        key\n        id\n"
        "    select:\n        k = key\n        id\n        n = count()\n"
        "query j:\n    from p\n    let r = rhs\n    inner join r on r.id == p.n\n"
        "    where p.id == 2\n    select:\n        k = p.k\n        n = p.n\n"
        "query result:\n    from lhs\n    let g = j\n"
        "    inner join g on g.k == lhs.id\n" + _DERIVED_SELECT.format("g.n")
    ),
    "capturing_let_match": (
        "query result:\n    let m:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key and id == 2\n        select:\n"
        "            id\n            key\n    from lhs\n    let x = m\n"
        "    inner join x on x.key == lhs.key\n" + _DERIVED_SELECT.format("x.id")
    ),
    **{
        f"{name}_match": "query unfixed:\n    from rhs\n"
        + where
        + f"    group by:\n        key\n        {key}\n    select:\n        k = key\n"
        "        n = count()\nquery result:\n    from lhs\n    let g = unfixed\n"
        "    inner join g on g.k == lhs.id\n" + _DERIVED_SELECT.format("g.n")
        for name, where, key in (
            (
                "float_beyond_doubles",
                "    where Float(id) == 9007199254740992.0\n",
                "id",
            ),
            ("float_key", "    let f = Float(id)\n    where f == 2.0\n", "f"),
        )
    },
}


@pytest.mark.parametrize(
    "target,name",
    [
        (target, name)
        for target in ("postgres", "mysql")
        for name in (
            "grouped_inner",
            "grouped_unique",
            "over_grouped",
            "chain_local",
            "any_query",
            "computed_regroup",
            "reader_fixed_match",
            "reader_null_fixed_match",
            "rows_fixed_match",
            "let_rows_fixed_match",
            *_FIXED_MATCHES,
            *_TEXT_FIXED,
            *_UNFIXED_MATCHES,
        )
        # MySQL emits no computed GROUP BY key and no `Float` cast here.
        if target == "postgres"
        or name
        not in (
            "computed_regroup",
            "per_float_fixed_match",
            "float_beyond_doubles_match",
            "float_key_match",
        )
    ],
)
def test_a_join_onto_a_materialized_input_replays_its_single_match_as_live(
    tmp_path, target, name
):
    """A requested single match onto a grouped query's GROUP BY key, onto a
    query read from one, onto either key of a query that regroups a computed
    key, onto a key of a query that WHERE filters with `any(...)` or onto a
    key that a WHERE fixing its other column leaves is proved live, as
    `key_matches` reads a completed input's keys (PL.61 (1)), so its replay
    proves it too and needs no guard; a later JOIN that matches no key stays
    unproved and guarded."""
    from _pietto_execution_guard_cases import planned
    from pietto._project.project_guard_preparation import prepare_guarded

    # The witness header declares lhs and rhs without a key; `any_query`,
    # `rows_fixed` and the capturing let read rhs with its key `id`, which
    # its `on` matches or WHERE fixes; `_TEXT_FIXED` reads a `Text` key.
    queries = DERIVED_INPUT_HEADER.format(target=target).split(
        f'source rhs: Row = {target}.table("rhs")\n', 1
    )[1]
    verified, contract = planned(
        tmp_path / name,
        target,
        _TEXT_FIXED.get(name)
        or _UNFIXED_MATCHES.get(name)
        or queries + (_FIXED_MATCHES.get(name) or _derived_result(name)),
        right_unique=name
        in (
            "any_query",
            "rows_fixed_match",
            "let_rows_fixed_match",
            "capturing_let_match",
            "join_body_match",
        ),
        wide_text=name in _TEXT_FIXED,
    )
    guarded = prepare_guarded(verified, contract)
    built = build_compiled(guarded.artifact, guarded=guarded)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    candidate = emit_compiled(loaded, ())
    assert candidate.rendered.sql == guarded.artifact.rendered.sql

    def states(plan):
        return tuple(
            (
                item.assessment.state.value,
                len(item.assessment.proofs),
                item.downstream_enforcement_required,
            )
            for item in plan.single_matches
        )

    expected = states(guarded.artifact.request.plan)
    if name in _UNFIXED_MATCHES:
        assert expected[-1] == ("legal_unproved", 0, True)
    else:
        assert expected == (("proved", 1, False),) + (
            (("legal_unproved", 0, True),) if name == "chain_local" else ()
        )
    assert states(candidate.request.plan) == expected
    _compare_requirements(guarded.artifact, candidate)


@pytest.mark.parametrize("where", ("key is None", "key == 1"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_nullable_unique_key_keeps_a_column_that_where_tests_for_none(
    tmp_path, target, where
):
    """A nullable unique key says nothing of rows with a NULL: WHERE `key is
    None` leaves the key (`key`, `id`) of rhs as it is, while `key == 1`
    leaves `id` its key, in the query-block IR and in the replay alike."""
    body = (
        f"query m:\n    from rhs\n    where {where}\n    select:\n        k = id\n"
        "        n = key\nquery result:\n    from lhs\n    let g = m\n"
        "    left join g on g.k == lhs.id\n" + _DERIVED_SELECT.format("g.n")
    )
    item = emission.join_witness(target, body)
    source = item["source"].replace(
        "source lhs:",
        "shape LaxRow:\n    id: Int\n    key: Int | None\n"
        "    lax_key = unique(key, id)\nsource lhs:",
        1,
    )
    _, original = emission.build_case(
        tmp_path,
        source.replace("source rhs: Row", "source rhs: LaxRow"),
        item["contract"],
        item["policy"],
    )
    assert original.status == "VERIFIED", original.blockers
    _compare(original.artifact)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_replayed_join_onto_a_grouped_input_refuses_facts_beyond_its_law(
    tmp_path, target
):
    """A compiled JOIN onto a query grouped by a key, its `on` matching the
    groups' key, replays the facts of its law: each lhs row matches at most
    one group (lhs -> groups, as `key_matches` reads the grouped input's key,
    PL.61 (1)), while the groups determine their source rows only inside the
    grouped query (PL.62 (3)). A forged dependency of the groups on their
    rows, a dropped lhs -> groups dependency and a forged key are refused."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import CompiledError
    from pietto._project.project_grain import ProjectGrainDependencyFact
    from pietto._project.project_ir_relational_properties import (
        ProjectIROutputCandidateKey,
        _frontier,
    )
    from pietto._project.project_query_block_ir_verification import (
        verify_compiled_join_grain,
        verify_compiled_property_laws,
    )

    artifact = _derived_artifact(tmp_path, target, "grouped_unique")
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    ir = emit_compiled(loaded, ()).request.plan.ir
    verify_compiled_property_laws(ir)
    (operator,) = tuple(o for o in ir.operators if o.kind == "join")
    parents = {item.record.address: item for item in ir.operators}
    verify_compiled_join_grain(ir, operator, parents)
    properties = operator.properties.relational
    grain = properties.grain
    # lhs, rhs and the groups of per_id.
    lhs, rows, groups = (factor.identity for factor in grain.factors)
    assert grain.active == (lhs, groups)
    bound = ProjectGrainDependencyFact(determinants=(lhs,), dependents=(groups,))
    assert bound in grain.dependencies
    for dependencies in (
        (
            *grain.dependencies,
            ProjectGrainDependencyFact(determinants=(groups,), dependents=(rows,)),
        ),
        tuple(item for item in grain.dependencies if item != bound),
    ):
        forged = replace(
            operator,
            properties=replace(
                operator.properties,
                relational=replace(
                    properties, grain=replace(grain, dependencies=dependencies)
                ),
            ),
        )
        with pytest.raises(
            CompiledError, match="^COMPILED_PROPERTY_JOIN_DEPENDENCIES$"
        ):
            verify_compiled_join_grain(ir, forged, parents)
    (left_key,) = properties.keys
    (other,) = tuple(
        item for item in properties.value_classes if item not in left_key.determinants
    )[-1:]
    wide = ProjectIROutputCandidateKey(
        output=left_key.output,
        determinants=(other,),
        strength=left_key.strength,
        supports=left_key.supports,
    )
    forged = replace(
        operator,
        properties=replace(
            operator.properties,
            relational=replace(properties, keys=_frontier((left_key, wide))),
        ),
    )
    with pytest.raises(CompiledError, match="^COMPILED_PROPERTY_KEY_FD_DERIVATION$"):
        verify_compiled_property_laws(
            replace(
                ir,
                operators=tuple(
                    forged if item is operator else item for item in ir.operators
                ),
            )
        )


@pytest.mark.parametrize(
    ("tags", "matched"),
    (
        (("Int", "Int"), True),
        (("Decimal", "Int"), True),
        (("Float", "Int"), False),
        (("Int", "Float"), False),
        (("Float", "Decimal"), False),
        (("Any", "Any"), False),
    ),
)
def test_a_replayed_on_equality_matches_a_key_only_where_it_keeps_distinctions(
    tmp_path, tags, matched
):
    """A compiled JOIN whose `on` matches the GROUP BY key of a grouped
    query replays that match only while its operands' types keep the key's
    distinctions (PL.134), as live: a Float against an Int or a Decimal,
    which makes the Float 2**53 equal both keys 2**53 and 2**53 + 1, or two
    `Any`, either of which may hold such a Float, gives no positive equality
    and no forward bound; Int with Decimal keeps both."""
    from pietto._project.project_compiled_schema import FIELDS, Record
    from pietto._project.project_current_joins import (
        compiled_forward_at_most_one,
        compiled_grouped_key_match,
    )

    built = build_compiled(_derived_artifact(tmp_path, "postgres", "grouped_unique"))
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    ir = emit_compiled(loaded, ()).request.plan.ir
    records = dict(ir.completed.root.records)
    (operator,) = tuple(o for o in ir.operators if o.kind == "join")
    join = operator.record
    right = next(
        item.properties.relational
        for item in ir.operators
        if item.record.address == records[join.get("inputs")[1]].get("producer")
    )
    equalities = compiled_schema.predicate_equalities(records, join)
    assert len(equalities) == 1
    at = FIELDS["port"].index("logical")
    for read, tag in zip(equalities[0].get("operands"), tags, strict=True):
        port = records[read].get("port")
        values = list(records[port].values)
        values[at] = (tag, values[at][1])
        records[port] = Record(port, tuple(values))
    assert compiled_schema.predicate_equalities(records, join) == (
        equalities if matched else ()
    )
    assert compiled_forward_at_most_one(records, join, right) is matched
    assert compiled_grouped_key_match(records, join, right) is matched


@pytest.mark.parametrize(
    ("tags", "pinned"),
    (
        (("Int", "Int"), True),
        (("Decimal", "Int"), True),
        (("Timestamp", "Date"), True),
        (("Float", "Int"), False),
        (("Int", "Float"), False),
        (("Any", "Int"), False),
    ),
)
def test_a_replayed_left_join_pins_an_earlier_key_only_where_it_keeps_distinctions(
    tmp_path, tags, pinned
):
    """A LEFT JOIN whose `on` matches the key of its earlier input pins it,
    so the aggregate over its right input gets that input's dependency
    back, live and replayed alike; the replay finds the pin only while the
    operands' types keep the key's distinctions (PL.134), so a Float tag,
    which makes the Float 2**53 equal both keys 2**53 and 2**53 + 1, or an
    `Any` one leaves no dependency."""
    from types import MappingProxyType

    from pietto._project.project_compiled_schema import FIELDS, Record
    from pietto._project.project_joined_aggregation import (
        ProjectConcreteJoinedAggregation,
        compiled_orphan_free_dependencies,
        orphan_free_dependencies,
    )

    item = emission.fixture("postgres", "Y_aggregate_satisfying", "retained")
    source = emission.AGGREGATE_HEADER.format(target="postgres") + (
        "query result:\n    from agg\n    let r = agg\n"
        "    left join r on r.key == agg.rid\n    group by agg.label\n"
        "    select:\n        n = count(r.rid)\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED", original.blockers
    artifact = original.artifact
    assert artifact is not None
    replay = _compare(artifact)
    (aggregate,) = (
        a.authority.source
        for a in artifact.request.plan.aggregations
        if type(a.authority.source) is ProjectConcreteJoinedAggregation
    )
    (occurrence,) = aggregate.aggregates
    (evidence,) = replay.request.plan.aggregate_evidence
    (value,) = evidence.stage.record.get("values")
    root = replay.request.plan.ir.completed.root
    records = dict(root.records)
    (join,) = (o.record for o in replay.request.plan.ir.operators if o.kind == "join")
    equalities = compiled_schema.predicate_equalities(records, join)
    assert len(equalities) == 1
    at = FIELDS["port"].index("logical")
    for read, tag in zip(equalities[0].get("operands"), tags, strict=True):
        port = records[read].get("port")
        values = list(records[port].values)
        values[at] = (tag, values[at][1])
        records[port] = Record(port, tuple(values))
    # The replay's own records, retagged; nothing else reads them.
    object.__setattr__(root, "records", MappingProxyType(records))
    replayed = compiled_orphan_free_dependencies(
        replay.request.plan.ir,
        evidence.region,
        evidence.stage,
        records[value].get("arguments"),
    )
    assert len(orphan_free_dependencies(occurrence)) == 1
    assert len(replayed) == (1 if pinned else 0)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_joined_single_read_computed_key_replays_as_computed(tmp_path, target):
    """`r.rid + 0` reads one field through an operation: replay keeps it a
    computed key recorded on the right side, never a direct key seeding that
    side's class, and forged records are refused."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import CompiledError
    from pietto._project.project_joined_aggregation import (
        verify_compiled_aggregate_evidence,
    )

    item = emission.fixture(target, "Y_aggregate_satisfying", "retained")
    source = emission.AGGREGATE_HEADER.format(target=target) + (
        "query result:\n    from agg\n    let r = agg\n"
        "    inner join r on agg.key == r.key\n    let k = r.rid + 0\n"
        "    group by:\n        k\n        agg.rid\n    select:\n        k\n"
        "        rid = agg.rid\n        total = count()\n"
    )
    checked, original = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    assert original.artifact is not None
    _compare(original.artifact)
    plan = emit_compiled(
        build_compiled(original.artifact).root,
        tuple(v.value for v in original.artifact.fixed_values),
    ).request.plan
    (evidence,) = plan.aggregate_evidence
    right, left = evidence.group_protections
    assert right.group_keys == () and len(right.computed_keys) == 1
    assert len(left.group_keys) == 1 and left.computed_keys == ()
    assert not right.protected_factors and left.protected_factors
    for forged in (
        (replace(right, group_keys=right.computed_keys, computed_keys=()), left),
        (
            replace(right, computed_keys=()),
            replace(left, computed_keys=right.computed_keys),
        ),
    ):
        with pytest.raises(CompiledError, match="^COMPILED_GROUP_PROTECTION_ROOT$"):
            verify_compiled_aggregate_evidence(
                plan.ir, (replace(evidence, group_protections=forged),)
            )
    (linkage,) = evidence.grain_linkages
    assert linkage.computed_key_factors
    assert linkage.computed_key_factors != linkage.group_protection_factors
    for factors in ((), linkage.group_protection_factors):
        with pytest.raises(CompiledError, match="^COMPILED_AGGREGATE_LINKAGE_ROOT$"):
            verify_compiled_aggregate_evidence(
                plan.ir,
                (
                    replace(
                        evidence,
                        grain_linkages=(
                            replace(linkage, computed_key_factors=factors),
                        ),
                    ),
                ),
            )


def _compare(artifact, *, refinement=True, built: CompiledBuild | None = None):
    assert artifact is not None
    reference = prepare_output(artifact)
    if built is None:
        built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    values = tuple(v.value for v in artifact.fixed_values)
    candidate = emit_compiled(loaded, values)
    observed = prepare_output(candidate)
    assert candidate.rendered.sql == artifact.rendered.sql
    assert tuple(
        (
            c.ordinal,
            c.label,
            c.realization.tag,
            c.realization.storage,
            c.realization.nullable,
            c.realization.domain,
        )
        for c in observed.columns
    ) == tuple(
        (
            c.ordinal,
            c.label,
            c.realization.tag,
            c.realization.storage,
            c.realization.nullable,
            c.realization.domain,
        )
        for c in reference.columns
    )
    assert tuple(
        (
            f.ordinal,
            f.label,
            f.shape.canonical.name,
            f.shape.canonical.kind,
            f.nullability.value,
            None if f.meaning is None else f.meaning.law,
        )
        for f in observed.contract.shape.fields
    ) == tuple(
        (
            f.ordinal,
            f.label,
            f.shape.canonical.name,
            f.shape.canonical.kind,
            f.nullability.value,
            None if f.meaning is None else f.meaning.law,
        )
        for f in reference.contract.shape.fields
    )
    from pietto._project.project_query_block_ir_verification import (
        _class_signatures,
        _actual_key_signatures,
        _actual_fd_signatures,
    )

    original_properties = next(
        d.entry.active_properties.relational
        for d in artifact.request.plan.bindings.definitions
        if d.entry.owner is artifact.request.verification.selected_owner
    )
    loaded_properties = candidate.request.plan.ir.selected.properties.relational
    for signature in (_class_signatures, _actual_key_signatures, _actual_fd_signatures):
        assert signature(loaded_properties) == signature(original_properties)

    def grain_signature(grain):
        positions = {factor.identity: i for i, factor in enumerate(grain.factors)}
        return (
            grain.state.value,
            tuple(f.identity.kind.value for f in grain.factors),
            tuple(positions[f] for f in grain.active),
            tuple(
                (
                    tuple(positions[f] for f in d.determinants),
                    tuple(positions[f] for f in d.dependents),
                )
                for d in grain.dependencies
            ),
        )

    assert grain_signature(loaded_properties.grain) == grain_signature(
        original_properties.grain
    )
    _compare_requirements(artifact, candidate)
    _compare_aggregate_evidence(artifact.request.plan, candidate.request.plan)
    if refinement:
        _compare_refinement(artifact)
    assert len(candidate.parameter_uses) == len(artifact.parameter_uses)
    assert all(
        new is not old
        for new, old in zip(
            candidate.request.sources, artifact.request.sources, strict=True
        )
    )
    return candidate


def _live(artifact):
    """The live template renders the emitted SQL, and binding the emitted
    literal values renders it again and sends the emission's arguments."""
    from pietto._project.project_execution_binding_verification import (
        native_arguments,
    )

    template = prepare_live_template(artifact)
    assert template.artifact.rendered.sql == artifact.rendered.sql
    values = tuple(v.value for v in artifact.fixed_values)
    bound = bind_values(template, tuple(zip(template.slots, values, strict=True)))
    assert bound.artifact.rendered.sql == artifact.rendered.sql
    assert bound.arguments == native_arguments(artifact, values)
    return bound


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_original_maximum_static_limit_round_trip(tmp_path, target):
    import _pietto_sql_emission as emission
    from pietto.semantic.relation_limits import MAX_RELATION_LIMIT

    fixture = emission.fixture(target, "O_result_limit", "zero")
    source = fixture["source"]
    assert "limit 0" in source
    source = source.replace("limit 0", "limit " + str(MAX_RELATION_LIMIT))
    checked, outcome = emission.build_case(
        tmp_path, source, fixture["contract"], "preserve_literals"
    )
    assert checked.verified and outcome.status == "VERIFIED"
    _compare(outcome.artifact)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "precision,state", [(p, s) for p in (39, 65) for s in ("values", "empty", "null")]
)
def test_original_seven_scalar_templates(tmp_path, target, precision, state):
    from _pietto_execution_rows_cases import seven_artifact

    original = seven_artifact(
        tmp_path / "seven-build", target, precision=precision, state=state
    )
    _compare(original)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "case,left_key,right_key,kind,match,expected",
    (
        ("forward", False, True, "inner", "call", (((0,), (1,)),)),
        ("reverse", True, False, "inner", "call", (((1,), (0,)),)),
        ("both", True, True, "inner", "call", (((0,), (1,)), ((1,), (0,)))),
        ("swapped", True, True, "inner", "swapped", (((0,), (1,)), ((1,), (0,)))),
        ("left", True, True, "left", "call", (((0,), (1,)),)),
        ("right", True, True, "right", "call", (((1,), (0,)),)),
        # Hand-written ON equalities prove what the call proves.
        (
            "handwritten",
            True,
            True,
            "inner",
            "handwritten",
            (((0,), (1,)), ((1,), (0,))),
        ),
        ("nonmandatory", True, True, "inner", "or", ()),
        ("same_side", True, True, "inner", "same_side", ()),
        (
            "chain",
            True,
            True,
            "inner",
            "call",
            (((0,), (1,)), ((1,), (0,)), ((0, 1), (2,)), ((2,), (0, 1))),
        ),
    ),
    ids=(
        "forward",
        "reverse",
        "both",
        "swapped",
        "left",
        "right",
        "handwritten",
        "nonmandatory",
        "same_side",
        "chain",
    ),
)
def test_compiled_predicate_keys_preserve_complete_grain_dependencies(
    tmp_path, target, case, left_key, right_key, kind, match, expected
):
    from dataclasses import replace
    from pietto._project.project_compiled_schema import CompiledError
    from pietto._project.project_grain import ProjectGrainDependencyFact
    from pietto._project.project_query_block_ir import build_compiled_query_block_ir
    from pietto._project.project_query_block_ir_verification import (
        verify_compiled_join_grain,
    )

    key = "    row_id = unique(id)\n"
    equality = (
        "r.id == l.id and r.key == l.key"
        if match == "swapped"
        else "l.id == r.id and l.key == r.key"
    )
    predicate = (
        "lhs.id == r.id and lhs.key == r.key"
        if match == "handwritten"
        else "Link(lhs, r) or True"
        if match == "or"
        else "LeftOnly(lhs) and r.id > 0"
        if match == "same_side"
        else "Link(lhs, r)"
    )
    later = (
        "    let again = rhs\n    inner join again on Link(lhs, again)\n"
        if case == "chain"
        else ""
    )
    source = f"""shape LeftRow:
    id: Int
    key: Int | None
{key if left_key else ""}shape RightRow:
    id: Int
    key: Int | None
{key if right_key else ""}source lhs: LeftRow = {target}.table("lhs")
source rhs: RightRow = {target}.table("rhs")
relationship Link(l: LeftRow, r: RightRow):
    {equality}
relationship LeftOnly(l: LeftRow):
    l.id == l.id
query result:
    from lhs
    let r = rhs
    {kind} join r on {predicate}
{later}    select:
        left_id = lhs.id
        right_key = r.key
"""
    fixture = emission.join_witness(target, "")
    verified, outcome = emission.build_case(
        tmp_path / case, source, fixture["contract"]
    )
    assert verified.verified and outcome.status == "VERIFIED"
    assert outcome.artifact is not None
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    replay = emit_compiled(loaded, ())
    assert replay.rendered.sql == outcome.artifact.rendered.sql
    ir = replay.request.plan.ir
    joins = tuple(operator for operator in ir.operators if operator.kind == "join")
    operator = joins[-1]
    properties = operator.properties.relational
    grain = properties.grain
    positions = {factor.identity: i for i, factor in enumerate(grain.factors)}
    observed = tuple(
        (
            tuple(positions[f] for f in d.determinants),
            tuple(positions[f] for f in d.dependents),
        )
        for d in grain.dependencies
    )
    assert observed == expected
    assert operator.record.get("equalities") == ()
    parents = {item.record.address: item for item in ir.operators}
    verify_compiled_join_grain(ir, operator, parents)
    extra = ProjectGrainDependencyFact(
        determinants=(grain.active[0],), dependents=(grain.active[-1],)
    )
    damages = [(*grain.dependencies, extra)]
    if grain.dependencies:
        first = grain.dependencies[0]
        damages.extend(
            (
                grain.dependencies[1:],
                (*grain.dependencies, first),
                (
                    replace(
                        first,
                        determinants=first.dependents,
                        dependents=first.determinants,
                    ),
                    *grain.dependencies[1:],
                ),
            )
        )
        foreign = build_compiled_query_block_ir(ir.completed)
        foreign_operator = next(
            item
            for item in foreign.operators
            if item.record.address == operator.record.address
        )
        foreign_first = foreign_operator.properties.relational.grain.dependencies[0]
        damages.append((foreign_first, *grain.dependencies[1:]))
    if len(grain.dependencies) > 1:
        damages.append(tuple(reversed(grain.dependencies)))
    for dependencies in damages:
        forged = replace(
            operator,
            properties=replace(
                operator.properties,
                relational=replace(
                    properties, grain=replace(grain, dependencies=dependencies)
                ),
            ),
        )
        with pytest.raises(
            CompiledError, match="^COMPILED_PROPERTY_JOIN_DEPENDENCIES$"
        ):
            verify_compiled_join_grain(ir, forged, parents)


@pytest.mark.parametrize(
    "target,case,kind,predicate,local_factors",
    [
        pytest.param(target, case, kind, predicate, factors, id=f"{target}-{case}")
        for target in ("postgres", "mysql")
        for case, kind, predicate, factors in (
            ("inner", "inner", "Many(dimension, signal)", (1,)),
            ("right", "right", "Many(dimension, signal)", (1,)),
            ("left", "left", "Many(dimension, signal)", ()),
            ("full", "full", "Many(dimension, signal)", ()),
            ("or", "inner", "Many(dimension, signal) or True", ()),
            ("not", "inner", "not Many(dimension, signal)", ()),
            ("missing_composite", "inner", "Partial(dimension, signal)", ()),
            (
                "multiple_bindings",
                "inner",
                "Many(dimension, signal) and Many(agg, signal)",
                (0, 1),
            ),
        )
        if target == "postgres" or kind != "full"
    ],
)
def test_compiled_local_key_grain_does_not_bound_accumulated_left(
    tmp_path, target, case, kind, predicate, local_factors
):
    """An event-expanded left row keeps each independently proved local edge."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import CompiledError
    from pietto._project.project_current_joins import ProjectCurrentBinaryJoin
    from pietto._project.project_grain import (
        CompiledGrainFactorIdentity,
        ProjectGrainDependencyFact,
        ProjectJoinGrainFactorIdentity,
    )
    from pietto._project.project_query_block_ir_verification import (
        verify_compiled_join_grain,
    )

    item = emission.fixture(target, "Y_aggregate_satisfying", "retained")
    header = emission.AGGREGATE_HEADER.format(target=target)
    composite = case == "missing_composite"
    suffix = " and a.label == b.label" if composite else ""
    if composite:
        header = header.replace("unique(rid)", "unique(rid, label)")
    source = header + (
        f"relationship Same(a: Agg, b: Agg):\n    a.rid == b.rid{suffix}\n"
        f"relationship Many(a: Agg, b: Agg):\n    a.rid == b.key{suffix}\n"
        "relationship Partial(a: Agg, b: Agg):\n    a.rid == b.key\n"
        "query result:\n    from agg\n    let dimension = agg\n"
        "    inner join dimension on Same(agg, dimension)\n"
        "    let event = agg\n    inner join event on Many(agg, event)\n"
        f"    let signal = agg\n    {kind} join signal on {predicate}\n"
        "    select:\n        account_id = agg.rid\n"
        "        dimension_id = dimension.rid\n        event_id = event.rid\n"
        "        signal_id = signal.rid\n"
    )
    checked, outcome = emission.build_case(
        tmp_path, source, item["contract"], item["policy"]
    )
    assert checked.verified and outcome.status == "VERIFIED"
    artifact = outcome.artifact
    assert artifact is not None
    replay = _compare(artifact, refinement=False)
    (region,) = (
        artifact.request.verification.completed.effective_outputs.current_regions
    )
    original = region.joins[-1]
    assert isinstance(original, ProjectCurrentBinaryJoin)
    ir = replay.request.plan.ir
    joins = tuple(item for item in ir.operators if item.kind == "join")
    operator = joins[-1]
    properties = operator.properties.relational
    grain = properties.grain
    parents = {item.record.address: item for item in ir.operators}
    left_use = ir.completed.root.records[operator.record.get("inputs")[0]]
    left = parents[left_use.get("producer")].properties.relational
    expected = (
        ((0,), (1,)),
        ((1,), (0,)),
        ((2,), (0, 1)),
        *(((3,), (factor,)) for factor in local_factors),
    )
    columns = tuple(name for name, _ in emission.AGGREGATE_COLUMNS)
    key = tuple(
        i
        for i, name in enumerate(columns)
        if name == "rid" or composite and name == "label"
    )
    event_key = tuple(2 * len(columns) + i for i in key)
    signal_key = tuple(3 * len(columns) + i for i in key)
    for incoming, current, node, introductions in (
        (
            original.left_input,
            original.properties.relational,
            original.node.ref,
            (
                region.joins[0].input_uses[0].ref,
                *(join.input_uses[1].ref for join in region.joins),
            ),
        ),
        (
            left,
            properties,
            operator.ref,
            (
                ir.references[joins[0].record.get("inputs")[0]],
                *(ir.references[j.record.get("inputs")[1]] for j in joins),
            ),
        ),
    ):
        # The only accumulated key belongs to event, not the matched dimension.
        for value, positions in (
            (incoming, event_key),
            (current, (*event_key, *signal_key)),
        ):
            assert tuple(
                tuple(m.field_position for c in k.determinants for m in c.members)
                for k in value.keys
            ) == (positions,)
        current_grain = current.grain
        positions = {f.identity: i for i, f in enumerate(current_grain.factors)}
        assert (
            tuple(
                (
                    tuple(positions[f] for f in d.determinants),
                    tuple(positions[f] for f in d.dependents),
                )
                for d in current_grain.dependencies
            )
            == expected
        )
        identities = tuple(
            f.identity
            for f in current_grain.factors
            if isinstance(
                f.identity,
                (ProjectJoinGrainFactorIdentity, CompiledGrainFactorIdentity),
            )
        )
        assert len(identities) == len(current_grain.factors)
        assert len({f.base for f in identities}) == 1
        assert len({f.introduction_use for f in identities}) == 4
        assert tuple(positions[f] for f in current_grain.active) == (0, 1, 2, 3)
        for factor, use in zip(current_grain.active, introductions, strict=True):
            assert isinstance(
                factor, (ProjectJoinGrainFactorIdentity, CompiledGrainFactorIdentity)
            )
            assert factor.introduction_use is use
            assert factor.kind.value == "source_domain"
        left_nulling = (node,) if kind in {"right", "full"} else ()
        right_nulling = (node,) if kind in {"left", "full"} else ()
        assert tuple(f.nulling_joins for f in identities) == (
            left_nulling,
            left_nulling,
            left_nulling,
            right_nulling,
        )
    verify_compiled_join_grain(ir, operator, parents)
    # A local match cannot determine the unmatched event or the whole left row.
    damages = []
    for dependents in ((grain.active[2],), grain.active[:3]):
        extra = ProjectGrainDependencyFact(
            determinants=(grain.active[3],), dependents=dependents
        )
        damages.append((*grain.dependencies, extra))
    if case == "multiple_bindings":
        prefix = grain.dependencies[:-2]
        account, dimension = grain.dependencies[-2:]
        damages.extend(
            (
                (*prefix, dimension),
                (*prefix, account),
                (*prefix, dimension, account),
            )
        )
    for dependencies in damages:
        forged = replace(
            operator,
            properties=replace(
                operator.properties,
                relational=replace(
                    properties,
                    grain=replace(grain, dependencies=dependencies),
                ),
            ),
        )
        with pytest.raises(
            CompiledError, match="^COMPILED_PROPERTY_JOIN_DEPENDENCIES$"
        ):
            verify_compiled_join_grain(ir, forged, parents)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("right_unique", (False, True))
def test_original_relationship_property_laws(tmp_path, target, right_unique):
    from _pietto_execution_guard_cases import planned, DIRECT
    from pietto._project.project_sql_emission import emit_project_sql

    body = DIRECT.replace("        on lhs.id == r.id\n", "        via link: l -> r\n")
    verified, contract = planned(
        tmp_path / "relationship",
        target,
        body,
        requested=False,
        link=True,
        right_unique=right_unique,
    )
    outcome = emit_project_sql(verified, contract)
    assert outcome.status == "VERIFIED"
    _compare(outcome.artifact)


@pytest.mark.parametrize(
    "target,case",
    [
        (target, case)
        for target in ("postgres", "mysql")
        for case in manifest()
        if target == "postgres" or not case["options"].get("postgres_only", False)
    ],
    ids=lambda value: value["name"] if isinstance(value, dict) else value,
)
def test_original_guard_preparation_closure(tmp_path, target, case):
    from pietto._project.project_guard_preparation import (
        prepare_compiled_guarded,
        prepare_guarded_template,
    )
    from pietto._project.project_guard_program import (
        prepare_program,
        pure_static_proofs,
    )
    from pietto._project.project_execution_template import bind_values

    original = case_preparation(tmp_path / "guard-source", target, case)
    source_refinement = None
    if case["options"].get("refined", False):
        from pietto._project.project_guard_preparation import prepare_guarded_output
        from pietto._project.project_refinement import prepare_refinement, TieRefinement

        source_refinement = prepare_refinement(
            original.artifact,
            capabilities(original.artifact),
            policy=TieRefinement(),
            output=prepare_guarded_output(original),
        )
    built = build_compiled(
        original.artifact, guarded=original, refinement=source_refinement
    )
    root = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    artifact = emit_compiled(
        root, tuple(v.value for v in original.artifact.fixed_values)
    )
    candidate = prepare_compiled_guarded(artifact)
    reference, observed = prepare_program(original), prepare_program(candidate)
    assert artifact.rendered.sql == original.artifact.rendered.sql
    assert len(observed.subjects) == len(reference.subjects)
    assert tuple(
        len(pure_static_proofs(observed, s)) for s in observed.subjects
    ) == tuple(len(pure_static_proofs(reference, s)) for s in reference.subjects)
    assert tuple(
        (o.request.scope.value, o.assessment.state.value, len(o.proofs), len(o.joins))
        for o in candidate.scope.obligations
    ) == tuple(
        (o.request.scope.value, o.assessment.state.value, len(o.proofs), len(o.joins))
        for o in original.scope.obligations
    )
    template = prepare_guarded_template(candidate)
    values = tuple(v.value for v in original.artifact.fixed_values)
    rebound = bind_values(template, tuple(zip(template.slots, values, strict=True)))
    assert rebound.guarded is not None
    assert rebound.artifact.rendered.sql == artifact.rendered.sql
    assert len(prepare_program(rebound.guarded, binding=rebound).subjects) == len(
        reference.subjects
    )
    from pietto._project.project_guard_program import statement_for
    from pietto._project.project_guard_rendering import render_guard
    from pietto._project.project_guard_verification import verify_native_guard

    if source_refinement is not None:
        from pietto._project.project_refinement import prepare_compiled_refinement

        refined = prepare_compiled_refinement(
            rebound.artifact, binding=rebound, guarded=rebound.guarded
        )
        _compare_refined_structure(source_refinement, refined)
        observed = prepare_program(rebound.guarded, binding=rebound, refinement=refined)
    if any(not pure_static_proofs(observed, subject) for subject in observed.subjects):
        native = render_guard(statement_for(observed, "guard"))
        verify_native_guard(native)


def test_compiled_requirement_correspondence_rejects_coordinated_damage(tmp_path):
    from dataclasses import replace
    from types import MappingProxyType
    from _pietto_execution_postgres_rows_probe import template
    from pietto._project.project_sql_plan_requirements import (
        verify_compiled_requirement_report,
        build_project_sql_requirement_report,
    )
    from pietto._project.project_compiled_verification import verify_compiled_emission

    source = template(tmp_path / "requirements-source")
    built = build_compiled(source.artifact)
    artifact = emit_compiled(
        built.root, tuple(v.value for v in source.artifact.fixed_values)
    )
    report = artifact.request.report
    assert artifact.original_requirements and artifact.generated_requirements
    assert (
        verify_compiled_requirement_report(report, artifact.request.verification)
        is report
    )
    with pytest.raises(
        ValueError,
        match=r"^Requirement report construction requires complete current plan evidence\.$",
    ):
        build_project_sql_requirement_report(artifact.request.verification)
    damaged = (
        replace(report, entries=()),
        replace(report, entries=report.entries[::-1]),
        replace(report, entries=(*report.entries, report.entries[-1])),
        replace(
            report,
            entries=(),
            links=(),
            by_family=MappingProxyType({}),
            by_subject=MappingProxyType({}),
            by_definition=MappingProxyType({}),
            by_stage=MappingProxyType({}),
            by_input_use=MappingProxyType({}),
            proved=(),
            enforcement_required=(),
        ),
        replace(
            report,
            entries=(
                replace(report.entries[0], origin=report.entries[-1].origin),
                *report.entries[1:],
            ),
        ),
    )
    codes = ("INVENTORY", "ENTRY", "INVENTORY", "INVENTORY", "ENTRY")
    for candidate, code in zip(damaged, codes, strict=True):
        with pytest.raises(ValueError, match="^COMPILED_REQUIREMENT_%s$" % code):
            verify_compiled_requirement_report(candidate, artifact.request.verification)
    for candidate, code in (
        (replace(artifact, original_requirements=()), "ORIGINAL"),
        (replace(artifact, generated_requirements=()), "GENERATED"),
        (
            replace(
                artifact, generated_requirements=artifact.generated_requirements[::-1]
            ),
            "GENERATED",
        ),
    ):
        with pytest.raises(
            ValueError, match="^COMPILED_EMISSION_%s_REQUIREMENTS$" % code
        ):
            verify_compiled_emission(candidate, artifact.request)


def _compare_aggregate_evidence(source, candidate):
    from dataclasses import replace
    from pietto._project.project_joined_aggregation import (
        ProjectConcreteJoinedAggregation,
    )
    from pietto._project.project_sql_plan_verification import verify_compiled_sql_plan

    original = tuple(
        a.authority.source
        for a in source.aggregations
        if type(a.authority.source) is ProjectConcreteJoinedAggregation
    )
    assert len(candidate.aggregate_evidence) == len(original)
    assert len(candidate.aggregate_risks) == len(source.aggregate_risks)
    for observed, expected in zip(candidate.aggregate_evidence, original, strict=True):
        old_region = expected.input_filter.joined_semantics.multifact_region
        new_region = observed.region
        old_grain = old_region.final_properties.relational.grain
        new_grain = new_region.final_properties.grain
        old_factors = {f.identity: i for i, f in enumerate(old_grain.factors)}
        new_factors = {f.identity: i for i, f in enumerate(new_grain.factors)}
        old_uses = {
            use.ref: (i, j)
            for i, join in enumerate(old_region.region.joins)
            for j, use in enumerate(join.input_uses)
        }
        new_uses = {
            candidate.references[a]: (i, j)
            for i, join in enumerate(new_region.joins)
            for j, a in enumerate(join.record.get("inputs"))
        }
        assert tuple(f.kind.value for f in old_grain.active) == tuple(
            f.kind.value for f in new_grain.active
        )

        def classes(values):
            return tuple(tuple(f.field_position for f in c.members) for c in values)

        new_keys = {
            candidate.references[a]: i
            for i, a in enumerate(observed.stage.record.get("keys"))
        }

        def protection(value, factors, uses, ordinal):
            return (
                uses[value.introduction_use.ref],
                len(value.group_keys),
                tuple(ordinal(k) for k in value.computed_keys),
                classes(value.seed.classes),
                tuple(
                    (classes(k.determinants), k.strength.value, len(k.supports))
                    for k in value.strict_keys
                ),
                tuple(
                    (
                        d.status.value,
                        classes(d.seed.classes),
                        classes(d.requested.classes),
                        classes(d.closure.classes.classes),
                        tuple(classes(step.derived) for step in d.closure.witness),
                    )
                    for d in value.determinations
                ),
                tuple(factors[f] for f in value.protected_factors),
            )

        assert tuple(
            protection(p, new_factors, new_uses, new_keys.__getitem__)
            for p in observed.group_protections
        ) == tuple(
            protection(p, old_factors, old_uses, lambda k: k.source_ordinal)
            for p in expected.group_protections
        )

        def direction(value, factors):
            return (
                value.status.value,
                tuple(factors[f] for f in value.seed.factors),
                tuple(factors[f] for f in value.requested.factors),
                tuple(factors[f] for f in value.closure.factors),
            )

        def comparison(value, factors):
            return (
                value.status.value,
                direction(value.left_to_right, factors),
                direction(value.right_to_left, factors),
            )

        def linkage(value, factors):
            return (
                tuple(factors[f] for f in value.argument_factors),
                tuple(factors[f] for f in value.group_protection_factors),
                tuple(factors[f] for f in value.computed_key_factors),
                tuple(factors[f] for f in value.combined_seed.factors),
                tuple(factors[f] for f in value.closure.factors),
                value.contextual_grain.state.value,
                comparison(value.final_comparison, factors),
                tuple(
                    tuple(factors[f] for f in e.factor_additions)
                    for e in value.multiplicity_exposures
                ),
                tuple(r.value for r in value.multiplicity_risks),
                tuple(r.value for r in value.requirements),
            )

        assert tuple(linkage(v, new_factors) for v in observed.grain_linkages) == tuple(
            linkage(v, old_factors) for v in expected.grain_linkages
        )
        assert tuple(
            (
                v.function,
                len(v.arguments),
                tuple(
                    (new_uses[d.introduction_use.ref], d.input_field.field_position)
                    for d in v.field_dependencies
                ),
            )
            for v in observed.aggregates
        ) == tuple(
            (
                # Compiled input names a distinct-tuple count by its identity.
                "count_distinct_tuple"
                if v.function_name == "count_distinct" and len(v.call.arguments) > 1
                else v.function_name,
                len(v.call.arguments),
                tuple(
                    (
                        old_uses[d.field_semantics.introduction_use.ref],
                        d.field_semantics.input_field.field_position,
                    )
                    for d in v.field_dependencies
                ),
            )
            for v in expected.aggregates
        )

        def candidates(values, factors):
            return tuple(
                (
                    tuple(factors[f] for f in c.factors.factors),
                    tuple(a.kind.value for a in c.authorities),
                )
                for c in values
            )

        assert candidates(new_region.actual_candidates, new_factors) == candidates(
            old_region.actual_candidates, old_factors
        )

        def pair(value, factors, linkages):
            common = value.common_grain
            return (
                linkages.index(value.left),
                linkages.index(value.right),
                comparison(value.grain_comparison, factors),
                common.status.value,
                candidates(common.actual_candidates, factors),
                tuple(
                    tuple(factors[f] for f in item.candidate.factors.factors)
                    for item in common.common_candidates
                ),
                tuple(
                    tuple(factors[f] for f in item.candidate.factors.factors)
                    for item in common.candidates
                ),
                tuple(
                    tuple(factors[f] for f in item.candidate.factors.factors)
                    for item in value.chasm_candidates
                ),
                value.structural.value,
                None if value.finer is None else linkages.index(value.finer),
                tuple(r.value for r in value.multiplicity_risks),
                tuple(r.value for r in value.requirements),
            )

        assert tuple(
            pair(v, new_factors, observed.grain_linkages)
            for v in observed.pair_linkages
        ) == tuple(
            pair(v, old_factors, expected.grain_linkages)
            for v in expected.pair_linkages
        )
    if original:
        with pytest.raises(ValueError):
            verify_compiled_sql_plan(replace(candidate, aggregate_evidence=()))
        with pytest.raises(ValueError):
            verify_compiled_sql_plan(
                replace(candidate, aggregate_risks=candidate.aggregate_risks[:-1])
            )


def _compare_refinement(artifact):
    from pietto._project.project_refinement import (
        TieRefinement,
        prepare_refinement,
        prepare_compiled_refinement,
    )

    reference = prepare_refinement(
        artifact, capabilities(artifact), policy=TieRefinement()
    )
    built = build_compiled(artifact, refinement=reference)
    root = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    candidate = emit_compiled(root, tuple(v.value for v in artifact.fixed_values))
    observed = prepare_compiled_refinement(candidate)
    _compare_refined_structure(reference, observed)


def _compare_refined_structure(reference, observed):
    from pietto._project.project_refinement_rendering import render
    from pietto._project.project_refinement_verification import verify_native
    from pietto._project.project_execution_source import requirement_state

    def descriptor(source):
        state = requirement_state(source)
        assert state is not None
        return state[1:]

    assert tuple(descriptor(s) for s in observed.sources) == tuple(
        descriptor(s) for s in reference.sources
    )
    assert len(observed.units) == len(reference.units)
    assert tuple(
        (
            u.address,
            u.dependencies,
            u.coordinates,
            u.order_coordinates,
            u.directions,
            u.capacity,
        )
        for u in observed.units
    ) == tuple(
        (
            u.address,
            u.dependencies,
            u.coordinates,
            u.order_coordinates,
            u.directions,
            u.capacity,
        )
        for u in reference.units
    )
    assert tuple(
        (
            c.ordinal,
            c.label,
            c.realization.tag,
            c.realization.storage,
            c.realization.domain,
            c.realization.nullable,
        )
        for c in observed.output.columns
    ) == tuple(
        (
            c.ordinal,
            c.label,
            c.realization.tag,
            c.realization.storage,
            c.realization.domain,
            c.realization.nullable,
        )
        for c in reference.output.columns
    )
    assert tuple(i for i, _ in observed.erasure) == tuple(
        i for i, _ in reference.erasure
    )
    native = render(observed.statement, observed.original)
    assert verify_native(native, observed) == ()


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "case,variant",
    (("R2_mixed", "joint"), ("R2_repeated", "tied_limit"), ("R2_bound", "range")),
)
def test_additional_original_refinement_families(tmp_path, target, case, variant):
    from _pietto_execution_source_assurance_cases import original

    _compare(original(tmp_path / "refinement-source", target, case, variant))


def _compare_requirements(reference, observed):
    source = reference.request.report.report
    target = observed.request.report

    def source_ref(value):
        return (
            ("scope", 0)
            if value is reference.request.plan.scope
            else (value.kind.value, value.position)
        )

    def compiled_ref(value):
        return value.kind, value.position

    def owner_key(owner):
        return owner.module_position, owner.declaration_position

    expected = tuple(
        (
            entry.position,
            entry.family.value,
            None if entry.subkind is None else entry.subkind.value,
            source_ref(entry.ref),
            source_ref(entry.subject),
            source_ref(entry.scope.definition),
            tuple(source_ref(r) for r in entry.scope.stages),
            tuple(source_ref(r) for r in entry.scope.input_uses),
            source_ref(entry.origin.ref),
            source_ref(entry.origin.subject),
            entry.origin.role.value,
            entry.origin.provenance.value,
            owner_key(entry.origin.owner),
            tuple(source_ref(r) for r in entry.origin.antecedents),
            (
                entry.origin.cause.span.path,
                entry.origin.cause.span.line,
                entry.origin.cause.span.column,
                entry.origin.cause.span.end_line,
                entry.origin.cause.span.end_column,
            ),
        )
        for entry in source.entries
    )
    actual = tuple(
        (
            entry.position,
            entry.family.value,
            None if entry.subkind is None else entry.subkind.value,
            compiled_ref(entry.ref),
            compiled_ref(entry.subject),
            compiled_ref(entry.scope.definition),
            tuple(compiled_ref(r) for r in entry.scope.stages),
            tuple(compiled_ref(r) for r in entry.scope.input_uses),
            compiled_ref(entry.origin.ref),
            compiled_ref(entry.origin.subject),
            entry.origin.role.value,
            entry.origin.provenance.value,
            owner_key(entry.origin.owner),
            tuple(compiled_ref(r) for r in entry.origin.antecedents),
            entry.origin.location,
        )
        for entry in target.entries
    )
    assert actual == expected
    assert tuple(
        (e.position, e.kind.value, e.source.position, e.target.position)
        for e in target.links
    ) == tuple(
        (e.position, e.kind.value, e.source.position, e.target.position)
        for e in source.links
    )
    assert tuple(r.rule for r in observed.original_requirements) == tuple(
        r.rule for r in reference.original_requirements
    )


@pytest.mark.parametrize("retained", (True, "let", "capture"))
def test_retained_unselected_requests_rederive_without_execution_or_source(
    tmp_path, monkeypatch, retained
):
    from pietto._project.project_execution_template import prepare_template, bind_values
    from pietto._project import project_execution_template

    # With "let" the retained request owner is a let of the unselected query,
    # and the compiled closure carries that let without its block. With
    # "capture" the unselected query reads a capturing let by EXISTS.
    source = proof_artifact(tmp_path / "retained-source", retained=retained).artifact
    assert source is not None
    original = prepare_template(source)
    assert len(original.slots) == 1
    expected = []
    for value in (1, 2, 1):
        bound = bind_values(original, ((original.slots[0], value),))
        expected.append(
            tuple(
                (
                    r.request.owner.declaration_position,
                    r.request.scope.value,
                    r.state.value,
                    tuple(p.kind.value for p in r.proofs),
                )
                for r in bound.artifact.request.verification.completed.single_matches.entries
            )
        )
    built = build_compiled(source)
    root = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    if retained == "capture":
        import dataclasses
        from pietto._project.project_compiled_schema import CompiledError, Record
        from pietto._project.project_compiled_verification import (
            verify_description,
        )

        # The retained owner's let is inline at its read, and its one capture
        # record is the FROM input row of that owner's reading body.
        description = root.description
        records = {r.address: r for r in description.records}
        (capture,) = (r for r in description.records if r.address.kind == "capture_use")
        block = records[capture.get("read")]
        reader = records[block.get("consumer")]
        assert records[reader.get("owner")].get("label") == "unused"
        assert records[block.get("producer")].get("layout") == (
            None,
            (),
            "s0",
            False,
            None,
        )
        (use,) = (
            r
            for r in description.records
            if r.address.kind == "use" and r.get("consumer") == reader.address
        )
        assert capture.get("ordinal") == 0
        assert capture.get("ports") == use.get("ports")[:2]
        forged = dataclasses.replace(
            description,
            members=tuple(
                (
                    name,
                    tuple(
                        Record(r.address, (r.values[0], 7, r.values[2]))
                        if r.address == capture.address
                        else r
                        for r in group
                    ),
                )
                for name, group in description.members
            ),
        )
        with pytest.raises(CompiledError, match="CAPTURE_ORDINALS"):
            verify_description(forged)
    if retained == "let":
        import dataclasses
        from pietto._project.project_compiled_schema import (
            FIELDS,
            CompiledError,
            Record,
        )
        from pietto._project.project_compiled_verification import (
            verify_description,
        )

        # Moved under the selected query, whose closure never reads it, the
        # retained let is refused: a block reads every let of it.
        description = built.root.description
        names = FIELDS["declaration"]
        (result,) = (
            r
            for r in description.records
            if r.address.kind == "declaration" and r.get("label") == "result"
        )

        def moved(record):
            if record.address.kind != "declaration" or record.get("label") != "j":
                return record
            values = dict(zip(names, record.values, strict=True)) | {
                n: result.get(n) for n in ("module", "module_position", "position")
            }
            return Record(record.address, tuple(values[n] for n in names))

        forged = dataclasses.replace(
            description,
            members=tuple(
                (name, tuple(moved(r) for r in records))
                for name, records in description.members
            ),
        )
        assert forged != description
        with pytest.raises(CompiledError, match="DECLARATION"):
            verify_description(forged)

    def forbidden(*args, **kwargs):
        raise AssertionError("source specialization must not run for a compiled bind")

    monkeypatch.setattr(project_execution_template, "_specialize", forbidden)
    artifact = emit_compiled(root, (1,))
    assert artifact.rendered.sql == source.rendered.sql
    assert len(artifact.request.plan.single_matches) == 1
    assert len(artifact.request.plan.all_single_matches) == 2
    template = prepare_template(artifact)
    assert len(template.slots) == 1
    for value, signatures in zip((1, 2, 1), expected, strict=True):
        bound = bind_values(template, ((template.slots[0], value),))
        plan = bound.artifact.request.plan
        assert len(plan.single_matches) == 1 and len(plan.all_single_matches) == 2
        assert (
            tuple(
                (
                    o.request.owner.declaration_position,
                    o.request.scope.value,
                    o.assessment.state.value,
                    tuple(p.kind.value for p in o.assessment.proofs),
                )
                for o in plan.all_single_matches
            )
            == signatures
        )
        assert bound.artifact.rendered.sql == source.rendered.sql
        assert len(bound.arguments) == 1


def test_a_retained_lateral_join_of_a_capturing_let_is_refused(tmp_path):
    from pietto._project.project_compiled_schema import CompiledError

    # An unselected request owner that joins a capturing let LATERAL has no
    # retained compiled form yet: the build refuses it, never a lookup error.
    source = proof_artifact(tmp_path / "retained-source", retained="lateral").artifact
    assert source is not None
    with pytest.raises(CompiledError, match="COMPILED_RETAINED_CAPTURE"):
        build_compiled(source)


def test_a_retained_collect_read_is_refused(tmp_path):
    from pietto._project.project_compiled_schema import CompiledError

    # D-S09-8: an unselected request owner's Collect read has no retained
    # compiled form (no guarded or R2 owner admits a nested value); the build
    # refuses it before its export, never with a lookup error.
    source = proof_artifact(tmp_path / "retained-source", retained="collect").artifact
    assert source is not None and not source.request.plan.collects
    with pytest.raises(CompiledError, match="COMPILED_RETAINED_COLLECT"):
        build_compiled(source)


def test_a_retained_order_with_a_hidden_key_is_refused(tmp_path):
    from pietto._project.project_compiled_schema import CompiledError

    # An unselected request owner's ORDER BY without DISTINCT carries its key
    # beside the projection, which has no retained compiled form yet: the
    # build refuses it, never a zip error.
    source = proof_artifact(tmp_path / "retained-source", retained="ordered").artifact
    assert source is not None
    with pytest.raises(CompiledError, match="^COMPILED_RETAINED_ORDER$"):
        build_compiled(source)


@pytest.mark.parametrize("shared_reads", (False, True))
def test_retained_unselected_relation_reads_export_and_verify(
    tmp_path, monkeypatch, shared_reads
):
    """An unselected request owner's NOT IN, EXISTS and scalar reads export and
    verify like the selected path's: each operation names one block use of its actual
    producer, a producer reached only through such a read is retained, a read
    of a relation shared with the selected statement stays one block use, and
    the loaded replay is the source statement."""
    from dataclasses import replace
    from pietto._project import project_compiled_verification as verification
    from pietto._project.project_compiled_schema import CompiledError, Record

    original = emission.join_witness
    projection = "    select:\n        value = lhs.id\n"

    def with_reads(target, body, **options):
        selected, unused = body.split("query unused:", 1)
        if shared_reads:
            selected = selected.replace(
                projection, "    where lhs.id in ranked_ids\n" + projection
            ).replace(
                "    from rhs\n", "    from rhs\n    where id not in ranked_ids\n", 1
            )
        unused = unused.replace(
            projection,
            "    where lhs.id not in ranked_ids\n"
            + projection
            + "        seen = exists ranked_ids\n"
            + "        top = scalar ranked_ids.id\n",
        )
        return original(
            target,
            "query ranked_ids:\n    from rhs\n    select:\n        id\n"
            + selected
            + "query unused:"
            + unused,
            **options,
        )

    captured = []
    checker = verification.verify_logical_export

    def capture(description, checked, references):
        checker(description, checked, references)
        captured.append((description, checked, references))

    monkeypatch.setattr(emission, "join_witness", with_reads)
    monkeypatch.setattr(verification, "verify_logical_export", capture)
    source = proof_artifact(tmp_path / "retained-reads", retained=True).artifact
    assert source is not None
    built = build_compiled(source)
    records = built.root.records

    def label(address):
        return records[records[address].get("owner")].get("label")

    assert [
        (
            records[r.get("operation")].get("operator"),
            r.get("column"),
            label(r.get("producer")),
            label(r.get("consumer")),
        )
        for r in records.values()
        if r.address.kind == "expression_block_use"
    ] == [
        *(
            [
                (("relation_membership", "not_in"), 0, "ranked_ids", "ranked"),
                (("relation_membership", "in"), 0, "ranked_ids", "result"),
            ]
            * shared_reads
        ),
        (("relation_membership", "not_in"), 0, "ranked_ids", "unused"),
        (("exists", "exists"), None, "ranked_ids", "unused"),
        (("scalar", "scalar"), 0, "ranked_ids", "unused"),
    ]
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    replay = emit_compiled(loaded, tuple(v.value for v in source.fixed_values))
    assert replay.rendered.sql == source.rendered.sql
    # The retained component is re-derived from its own plan: another
    # operator or another producer for its membership read, and another
    # operator or no column for its scalar read, are refused.
    ((child, checked, references),) = captured
    described = {r.address: r for r in child.records}
    membership, scalar_read = (
        r
        for r in described.values()
        if r.address.kind == "expression_block_use"
        and r.get("column") == 0
        and described[described[r.get("consumer")].get("owner")].get("label")
        == "unused"
    )
    operation = described[membership.get("operation")]
    scalar_operation = described[scalar_read.get("operation")]
    assert scalar_operation.get("operator") == ("scalar", "scalar")
    for changed, word in (
        (
            Record(
                operation.address,
                (("relation_membership", "in"), *operation.values[1:]),
            ),
            "EXPRESSION",
        ),
        (
            Record(
                membership.address,
                (*membership.values[:2], membership.get("consumer"), 0),
            ),
            "BLOCK_READ",
        ),
        (
            Record(
                scalar_operation.address,
                (("exists", "exists"), *scalar_operation.values[1:]),
            ),
            "EXPRESSION",
        ),
        (Record(scalar_read.address, (*scalar_read.values[:3], None)), "BLOCK_READ"),
    ):
        forged = replace(
            child,
            members=tuple(
                (
                    name,
                    tuple(
                        changed if r.address == changed.address else r for r in group
                    ),
                )
                for name, group in child.members
            ),
        )
        with pytest.raises(CompiledError, match=f"^COMPILED_RETAINED_{word}$"):
            checker(forged, checked, references)


def test_embedded_json_depth_is_checked_before_decoder_recursion(tmp_path):
    from dataclasses import replace
    from _pietto_execution_postgres_rows_probe import template
    from pietto._project.project_compiled_schema import (
        Record,
        MAX_DEPTH,
        encode,
        content_pin,
        CompiledError,
    )

    source = template(tmp_path / "bounded-source")
    built = build_compiled(source.artifact)
    for kind, field in (
        ("field", "physical"),
        ("target", "contract"),
        ("premise", "value"),
    ):
        target = next(
            r for r in built.root.description.records if r.address.kind == kind
        )
        values = list(target.values)
        from pietto._project.project_compiled_schema import FIELDS

        values[FIELDS[kind].index(field)] = (
            "[" * (MAX_DEPTH + 1) + "0" + "]" * (MAX_DEPTH + 1)
        )
        damaged = Record(target.address, tuple(values))
        description = replace(
            built.root.description,
            members=tuple(
                (
                    name,
                    tuple(
                        damaged if r.address == target.address else r for r in records
                    ),
                )
                for name, records in built.root.description.members
            ),
        )
        raw = encode(description)
        with pytest.raises(CompiledError, match="^COMPILED_DEPTH_LIMIT$"):
            load_compiled(
                raw,
                expected_pin=content_pin(raw),
                accepted_producer=built.producer,
                accepted_compatibility=built.compatibility,
            )


def test_repinned_slot_and_requirement_damage_refuses(tmp_path):
    from dataclasses import replace
    from _pietto_execution_postgres_rows_probe import template
    import _pietto_results_product as product
    from pietto._project.project_compiled_schema import (
        FIELDS,
        Record,
        encode,
        content_pin,
    )

    source = template(
        tmp_path / "damage-source",
        product.source("postgres").replace(
            "renamed = id", "renamed = 1\n        another = 1"
        ),
    )
    built = build_compiled(source.artifact)
    records = built.root.description.records
    slots = tuple(r for r in records if r.address.kind == "slot")
    assert len(slots) == 2
    first_site = built.root.records[slots[0].get("site")]

    def altered(record, **changes):
        values = list(record.values)
        for name, value in changes.items():
            values[FIELDS[record.address.kind].index(name)] = value
        return Record(record.address, tuple(values))

    damages = (
        altered(first_site, role="limit"),
        altered(first_site, ancestry=(("unary", 0),)),
        altered(slots[1], site=slots[0].get("site"), literal=slots[0].get("literal")),
        altered(
            next(r for r in records if r.address.kind == "requirement"), family="window"
        ),
        altered(
            next(r for r in records if r.address.kind == "target"),
            profile="finite_mysql_v1",
        ),
    )
    codes = (
        "SLOT_ELIGIBILITY",
        "SLOT_ANCESTRY",
        "SLOT_ALIAS",
        "REQUIREMENT_SUBKIND",
        "PROFILE",
    )
    for damaged, code in zip(damages, codes, strict=True):
        description = replace(
            built.root.description,
            members=tuple(
                (
                    name,
                    tuple(
                        damaged if r.address == damaged.address else r for r in members
                    ),
                )
                for name, members in built.root.description.members
            ),
        )
        raw = encode(description)
        with pytest.raises(ValueError, match="^COMPILED_%s$" % code):
            load_compiled(
                raw,
                expected_pin=content_pin(raw),
                accepted_producer=built.producer,
                accepted_compatibility=built.compatibility,
            )


def test_repinned_cross_family_comparison_refuses_derivation_and_verification(
    tmp_path, monkeypatch
):
    from dataclasses import replace
    from _pietto_execution_postgres_rows_probe import template
    from pietto._project import project_sql_emission_rows as physical
    from pietto._project.project_completed_semantics import (
        derive_compiled_semantics,
        verify_compiled_semantics,
    )
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Record,
        Scalar,
        content_pin,
        encode,
    )
    from pietto.semantic import expressions
    from pietto.semantic.model import (
        EffectiveNullability,
        ResolvedType,
        TypeKind,
        ValueType,
    )

    # The default template filters `id > 1` with the literal bound to an Int slot.
    built = build_compiled(template(tmp_path / "comparison-source").artifact)
    records = built.root.description.records
    slot = next(r for r in records if r.address.kind == "slot")
    literal = built.root.records[slot.get("literal")]

    def altered(record, **changes):
        values = list(record.values)
        for name, value in changes.items():
            values[FIELDS[record.address.kind].index(name)] = value
        return Record(record.address, tuple(values))

    damaged = {
        r.address: r
        for r in (
            altered(literal, tag="Text", value=Scalar("Text", "1")),
            altered(slot, tag="Text"),
        )
    }
    description = replace(
        built.root.description,
        members=tuple(
            (name, tuple(damaged.get(r.address, r) for r in members))
            for name, members in built.root.description.members
        ),
    )
    raw = encode(description)
    root = load_compiled(
        raw,
        expected_pin=content_pin(raw),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    # The shared comparison law refuses Int > Text before any physical check.
    with pytest.raises(CompiledError, match="^COMPILED_OPERATOR_TYPE$"):
        derive_compiled_semantics(root, ("1",))

    # A derivation forged past the law and the physical comparison check is
    # still refused by the independent verifier.
    with monkeypatch.context() as patch:
        unchecked = (
            ValueType(
                ResolvedType("Bool", TypeKind.BUILTIN), EffectiveNullability.UNKNOWN
            ),
            None,
        )
        patch.setattr(
            expressions, "resolved_comparison_value_type", lambda *_: unchecked
        )
        patch.setattr(
            physical,
            "resolved_comparison_realization",
            lambda family, tag, nullable, left, right, **_: (
                physical._bool(family, False),
                None,
            ),
        )
        forged = derive_compiled_semantics(root, ("1",))
    with pytest.raises(CompiledError, match="^COMPILED_SEMANTIC_TYPE$"):
        verify_compiled_semantics(forged)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_compiled_premises_preserve_original_admission(tmp_path, target):
    """A correct external test pin must not hide invalid semantic premises."""
    import copy
    import json
    from dataclasses import replace
    from pietto._project.project_compiled_schema import (
        Address,
        Record,
        encode,
        content_pin,
    )
    from pietto._project.project_sql_emission import emit_project_sql
    from pietto._project.project_sql_emission_contract import canonical

    source = build(
        tmp_path / "premise-source", target, "S_fixed_named", "imported_bind"
    ).artifact
    assert source is not None
    built = build_compiled(source)
    described = built.root.description
    original_contract = json.loads(source.request.accepted_bytes)
    original_premises = tuple(
        r for r in described.records if r.address.kind == "premise"
    )

    def load(contract, premises):
        target_record = built.root.records[Address("target", 0)]
        changed_target = Record(
            target_record.address,
            (
                *target_record.values[:2],
                canonical(contract).decode(),
                target_record.values[3],
            ),
        )
        changed_premises = tuple(
            Record(Address("premise", i), (i, *r.values[1:]))
            for i, r in enumerate(premises)
        )
        description = replace(
            described,
            members=tuple(
                (
                    name,
                    tuple(
                        changed_target if r.address.kind == "target" else r
                        for r in records
                        if r.address.kind != "premise"
                    )
                    + (changed_premises if name == "targets" else ()),
                )
                for name, records in described.members
            ),
        )
        raw = encode(description)
        return load_compiled(
            raw,
            expected_pin=content_pin(raw),
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )

    # Expected rejection comes from the original source emitter and its real roots.
    for key, value, code in (
        ("operator_environment", "unqualified_operators", "OPERATOR_PREMISE"),
        ("parameter_protocol", "interpolated_text", "OPERATOR_PREMISE"),
        ("identifier_case", "case_folded", "NAMING_PREMISE"),
        ("client_encoding", "LATIN1", "SOURCE_PREMISE"),
        ("row_domain_matches", False, "SOURCE_PREMISE"),
        ("read_only_object", False, "SOURCE_PREMISE"),
        ("row_domain_matches", 1, "PREMISE_VALUE"),
    ):
        contract = copy.deepcopy(original_contract)
        raw_premises = contract["environment"] + [
            p for s in contract["sources"] for p in s["premises"]
        ]
        assert any(p["key"] == key for p in raw_premises)
        for p in raw_premises:
            if p["key"] == key:
                p["value"] = value
        outcome = emit_project_sql(source.request.verification, canonical(contract))
        assert outcome.status in ("INPUT_REJECTED", "BLOCKED"), key
        premises = tuple(
            Record(r.address, (*r.values[:3], canonical(value).decode()))
            if r.get("key") == key
            else r
            for r in original_premises
        )
        with pytest.raises(ValueError, match="^COMPILED_%s$" % code):
            load(contract, premises)

    for key, code in (
        ("operator_environment", "OPERATOR"),
        ("parameter_protocol", "OPERATOR"),
        ("client_encoding", "SOURCE"),
        ("row_domain_matches", "SOURCE"),
        ("read_only_object", "SOURCE"),
    ):
        contract = copy.deepcopy(original_contract)
        contract["environment"] = [
            p for p in contract["environment"] if p["key"] != key
        ]
        for s in contract["sources"]:
            s["premises"] = [p for p in s["premises"] if p["key"] != key]
        outcome = emit_project_sql(source.request.verification, canonical(contract))
        assert outcome.status == "BLOCKED", key
        with pytest.raises(ValueError, match="^COMPILED_%s_PREMISE$" % code):
            load(contract, tuple(r for r in original_premises if r.get("key") != key))

    # Preserve the original distinction between equal repeats and conflicts.
    first = next(
        i
        for i, r in enumerate(original_premises)
        if r.get("key") == "operator_environment"
    )
    for value, accepted in (("builtin_only", True), ("unqualified_operators", False)):
        contract = copy.deepcopy(original_contract)
        index = next(
            i
            for i, p in enumerate(contract["environment"])
            if p["key"] == "operator_environment"
        )
        contract["environment"].insert(
            index + 1, dict(key="operator_environment", scope="statement", value=value)
        )
        extra = Record(
            original_premises[first].address,
            (*original_premises[first].values[:3], canonical(value).decode()),
        )
        premises = (
            *original_premises[: first + 1],
            extra,
            *original_premises[first + 1 :],
        )
        outcome = emit_project_sql(source.request.verification, canonical(contract))
        assert (outcome.status == "VERIFIED") is accepted
        if accepted:
            root = load(contract, premises)
            assert (
                emit_compiled(
                    root, tuple(v.value for v in source.fixed_values)
                ).rendered.sql
                == source.rendered.sql
            )
        else:
            with pytest.raises(ValueError, match="^COMPILED_PREMISE_CONFLICT$"):
                load(contract, premises)

    # The raw contract and resolved graph must agree independently and completely.
    for damage, code in (
        ("missing_record", "PREMISES"),
        ("extra_field", "SOURCE"),
        ("wrong_scan", "SOURCE"),
        ("bool_ordinal", "FIELD"),
        ("wrong_source_scope", "PREMISE_SCOPE"),
    ):
        contract = copy.deepcopy(original_contract)
        premises = original_premises
        if damage == "missing_record":
            premises = premises[:-1]
        elif damage == "extra_field":
            contract["sources"][0]["unexpected"] = True
        elif damage == "wrong_scan":
            contract["sources"][0]["scan"] = "raw_sql"
        elif damage == "bool_ordinal":
            contract["sources"][0]["fields"][0]["ordinal"] = False
        else:
            contract["sources"][0]["premises"][0]["scope"] = "statement"
        with pytest.raises(ValueError, match="^COMPILED_CONTRACT_%s$" % code):
            load(contract, premises)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "variant", ("limit", "global", "grouped", "window", "set", "ordered", "key")
)
def test_retained_unselected_request_does_not_require_execution_mapping(
    tmp_path, monkeypatch, target, variant
):
    from dataclasses import replace
    from pietto._project.project_execution_template import prepare_template, bind_values
    from pietto._project import project_compiled_verification as verification
    from pietto._project.project_compiled_schema import (
        Address,
        Record,
        FIELDS,
        encode,
        content_pin,
    )

    outcome = retained_unmapped_source(
        tmp_path / "unselected-unmapped", target, variant, monkeypatch
    )
    assert outcome.status == "VERIFIED", tuple(
        (b.code, b.detail) for b in outcome.blockers
    )
    source = outcome.artifact
    assert source is not None
    assert len(source.request.verification.completed.single_match_requests) == 2
    assert len(source.request.sources) == 2
    # The actual source binding route retains this request without admitting or
    # evaluating the unrelated physical source.
    reference = prepare_template(source)
    accepted = bind_values(reference, tuple((slot, 2) for slot in reference.slots))
    captured = []
    checker = verification.verify_logical_export

    def capture(description, checked, correspondence):
        checker(description, checked, correspondence)
        captured.append((description, checked, correspondence.copy()))

    monkeypatch.setattr(verification, "verify_logical_export", capture)
    built = build_compiled(source)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    template = prepare_template(
        emit_compiled(loaded, tuple(v.value for v in source.fixed_values))
    )
    bound = bind_values(template, tuple((slot, 2) for slot in template.slots))
    assert bound.artifact.rendered.sql == accepted.artifact.rendered.sql
    assert len(bound.artifact.request.plan.all_single_matches) == 2
    assert len(bound.artifact.request.plan.single_matches) == 1
    assert len(bound.artifact.request.sources) == 2
    assert tuple(
        (
            a.request.owner.declaration_position,
            a.request.scope.value,
            a.assessment.state.value,
            tuple(p.kind.value for p in a.assessment.proofs),
        )
        for a in bound.artifact.request.plan.all_single_matches
    ) == tuple(
        (
            a.request.owner.declaration_position,
            a.request.scope.value,
            a.state.value,
            tuple(p.kind.value for p in a.proofs),
        )
        for a in accepted.artifact.request.verification.completed.single_matches.entries
    )
    logical_sources = tuple(
        r
        for r in loaded.description.records
        if r.address.kind == "source" and r.get("namespace") is None
    )
    assert len(logical_sources) == 1
    assert all(
        loaded.records[f].get("physical") is None
        for f in logical_sources[0].get("fields")
    )

    assert len(captured) == 1
    description, checked, correspondence = captured[0]

    def changed_record(record, **changes):
        values = list(record.values)
        for name, value in changes.items():
            values[FIELDS[record.address.kind].index(name)] = value
        return Record(record.address, tuple(values))

    field = next(r for r in description.records if r.address.kind == "field")
    use = next(r for r in description.records if r.address.kind == "use")
    request = next(r for r in description.records if r.address.kind == "request")
    damages = [
        changed_record(field, logical=("Bool", "non_null")),
        changed_record(use, ordinal=99),
        changed_record(
            request, pairs=tuple(pair[::-1] for pair in request.get("pairs"))
        ),
    ]
    codes = ("SOURCE_FIELD", "USE_INPUT", "REQUEST_INPUTS")
    for damage, code in zip(damages, codes, strict=True):
        candidate = replace(
            description,
            members=tuple(
                (
                    name,
                    tuple(
                        damage if r.address == damage.address else r for r in records
                    ),
                )
                for name, records in description.members
            ),
        )
        with pytest.raises(ValueError, match="^COMPILED_RETAINED_%s$" % code):
            checker(candidate, checked, correspondence)
    removed = {"site"}
    if variant == "key":
        removed.add("source_unique")
    for kind in removed:
        assert any(r.address.kind == kind for r in description.records), kind
        candidate = replace(
            description,
            members=tuple(
                (name, tuple(r for r in records if r.address.kind != kind))
                for name, records in description.members
            ),
        )
        code = {"site": "LITERAL", "source_unique": "KEY"}[kind]
        with pytest.raises(ValueError, match="^COMPILED_RETAINED_%s_INVENTORY$" % code):
            checker(candidate, checked, correspondence)

    # A retained logical source cannot become an executable source by changing
    # the selected entry, even with a correct independent test pin.
    entry = loaded.records[loaded.description.query]
    terminal = loaded.records[entry.get("retained")[0]]
    changed = changed_record(
        entry,
        declaration=terminal.get("owner"),
        terminal=terminal.address,
        exports=terminal.get("outputs"),
        retained=(entry.get("terminal"),),
    )
    selected_outputs = tuple(
        Record(
            Address("output", i),
            (
                i,
                loaded.records[port].get("label"),
                port,
                loaded.records[port].get("logical"),
                None,
            ),
        )
        for i, port in enumerate(terminal.get("outputs"))
    )
    candidate = replace(
        loaded.description,
        members=tuple(
            (
                name,
                selected_outputs
                if name == "outputs"
                else tuple(
                    changed if r.address == entry.address else r for r in records
                ),
            )
            for name, records in loaded.description.members
        ),
    )
    raw = encode(candidate)
    with pytest.raises(ValueError, match="^COMPILED_SOURCE$"):
        load_compiled(
            raw,
            expected_pin=content_pin(raw),
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )


# Phase70 S12: a JOIN reads a let with capture lines LATERAL; the let compiles
# inline at that JOIN's right input and each capture_use record names that
# right input's use, its capturing read.
LATERAL_LET = """    let {name}:
        capture lhs
        from rhs
        where rhs.{field} == lhs.{field}
        select:
            id
{tail}    from lhs
"""
TWO_LATERAL = (
    "table a:\n"
    + LATERAL_LET.format(name="m", field="key", tail="")
    + "    let m1 = m\n    cross join m1\n"
    + "    select:\n        id = lhs.id\n        t = m1.id\n"
    + "table b:\n"
    + LATERAL_LET.format(name="n", field="id", tail="")
    + "    let n1 = n\n    inner join n1 on True\n"
    + "    select:\n        id = lhs.id\n        t = n1.id\n"
    + "query result:\n    from a\n    let y = b\n    cross join y\n"
    + "    select:\n        x = a.t\n        z = y.t\n"
)
TOP_K_LATERAL = (
    "query result:\n"
    + LATERAL_LET.format(
        name="m",
        field="key",
        tail="            v = rhs.key\n        order by:\n            key desc\n"
        "            id\n        limit 2\n",
    )
    + "    let m1 = m\n    {kind} join m1{on}\n"
    + "    select:\n        a = lhs.id\n        b = m1.v\n"
)


def _compiled_lateral(directory, target, source):
    """The verified source artifact, its compiled build and the loaded replay."""
    from pietto._project.project_compiled_schema import encode

    item = emission.join_witness(target, source, policy="bind_safe_literals")
    checked, original = emission.build_case(
        directory, item["source"], item["contract"], item["policy"]
    )
    assert checked.verified and original.status == "VERIFIED"
    artifact = original.artifact
    assert artifact is not None
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert encode(loaded.description) == built.payload
    candidate = emit_compiled(loaded, tuple(v.value for v in artifact.fixed_values))
    assert candidate.rendered.sql == artifact.rendered.sql
    return artifact, built, candidate


def _replaced(description, targets):
    """``description`` with the values of the records in ``targets`` replaced."""
    from dataclasses import replace
    from pietto._project.project_compiled_schema import Record

    return replace(
        description,
        members=tuple(
            (
                name,
                tuple(
                    Record(r.address, targets[r.address]) if r.address in targets else r
                    for r in records
                ),
            )
            for name, records in description.members
        ),
    )


def _load(raw, built):
    from pietto._project.project_compiled_schema import content_pin

    return load_compiled(
        raw,
        expected_pin=content_pin(raw),
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )


def _captured_references(query):
    """Every captured reference of a lowered statement, by its scope alias."""
    import dataclasses
    from pietto._project import project_sql_emission_rows as rows

    found, pending, seen = {}, list(query.bodies), set()
    while pending:
        value = pending.pop()
        if id(value) in seen:
            continue
        seen.add(id(value))
        if type(value) is rows.SQLCapturedReference:
            found.setdefault(value.scope.name, []).append(value)
        if type(value) is tuple:
            pending.extend(value)
        elif dataclasses.is_dataclass(value) and type(value).__module__.startswith(
            "pietto._project.project_sql_emission"
        ):
            pending.extend(getattr(value, f.name) for f in dataclasses.fields(value))
    return found


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_two_lateral_lets_capturing_one_source_replay_by_their_reads(tmp_path, target):
    from pietto._project.project_compiled_schema import CompiledError, encode
    from pietto._project.project_compiled_verification import (
        verify_compiled_emission,
        verify_description,
    )

    # Two tables each join their own let LATERAL over the same source lhs: the
    # two capture records name the same source ports through distinct reads.
    artifact, built, candidate = _compiled_lateral(tmp_path, target, TWO_LATERAL)
    description = built.root.description
    records = {r.address: r for r in description.records}
    first, second = (r for r in description.records if r.address.kind == "capture_use")
    assert first.get("ports") == second.get("ports")
    assert first.get("read") != second.get("read")
    for record in (first, second):
        right = records[record.get("read")]
        assert (right.address.kind, right.get("ordinal"), record.get("ordinal")) == (
            "use",
            1,
            0,
        )
        assert records[right.get("consumer")].address.kind == "join"
    # Each captured reference names the record of its own JOIN's read.
    captured = _captured_references(candidate.ast)
    assert {
        alias: [r.capture.ref.position for r in found]
        for alias, found in captured.items()
    } == {"m0": [0], "m2": [1]}
    # Swapped between the two reads, a valid record of the same port is refused
    # by the compiled emission verifier.
    (left,), (right,) = captured["m0"], captured["m2"]
    original = left.capture, right.capture
    object.__setattr__(left, "capture", original[1])
    object.__setattr__(right, "capture", original[0])
    try:
        with pytest.raises(CompiledError, match="^COMPILED_EMISSION_CAPTURE$"):
            verify_compiled_emission(candidate, candidate.request)
    finally:
        object.__setattr__(left, "capture", original[0])
        object.__setattr__(right, "capture", original[1])
    verify_compiled_emission(candidate, candidate.request)
    # Both records naming one read leave the other read without its let.
    with pytest.raises(CompiledError, match="^COMPILED_INLINE_INVENTORY$"):
        verify_description(
            _replaced(
                description, {second.address: (first.get("read"), *second.values[1:])}
            )
        )
    # The two records swapped whole are the same captures renumbered: each
    # read still finds its own record, and the replay is the same statement.
    swapped = _replaced(
        description, {first.address: second.values, second.address: first.values}
    )
    verify_description(swapped)
    replay = emit_compiled(
        _load(encode(swapped), built), tuple(v.value for v in artifact.fixed_values)
    )
    assert replay.rendered.sql == artifact.rendered.sql
    assert {
        alias: [r.capture.ref.position for r in found]
        for alias, found in _captured_references(replay.ast).items()
    } == {"m0": [1], "m2": [0]}


def test_a_lateral_lets_inline_units_name_no_input_of_its_join(tmp_path):
    # Its correlated references name the JOIN's left input: no unit of the
    # let, its ORDER BY and LIMIT included, takes a JOIN input's alias, and no
    # two of its units share one. Another unit's scope may repeat an alias.
    from pietto._project.project_compiled_schema import FIELDS, CompiledError, encode
    from pietto._project.project_compiled_verification import verify_description

    source = TOP_K_LATERAL.format(kind="cross", on="")
    _, built, _ = _compiled_lateral(tmp_path, "postgres", source)
    description = built.root.description
    (join,) = (r for r in description.records if r.address.kind == "join")
    inline = [
        r
        for r in description.records
        if "layout" in FIELDS[r.address.kind] and r.get("layout")[-1] is None
    ]
    assert [r.address.kind for r in inline] == ["row", "row", "result"]
    names = [r.get("layout")[2] for r in inline]
    assert join.get("layout")[2] == ("m0", "m1")

    def aliased(record, alias):
        values = list(record.values)
        at = FIELDS[record.address.kind].index("layout")
        layout = values[at]
        values[at] = (*layout[:2], alias, *layout[3:])
        return _replaced(description, {record.address: tuple(values)})

    forgeries = [aliased(unit, "m0") for unit in inline]
    forgeries += [aliased(join, ("m0", name)) for name in names]
    forgeries.append(aliased(inline[2], names[0]))
    for forged in forgeries:
        with pytest.raises(CompiledError, match="^COMPILED_ALIASES$"):
            verify_description(forged)
        with pytest.raises(CompiledError, match="^COMPILED_ALIASES$"):
            _load(encode(forged), built)


@pytest.mark.parametrize("kind", ("right", "full", "semi", "anti"))
def test_a_compiled_lateral_join_keeps_a_kind_that_extends_each_left_row(
    tmp_path, kind
):
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        encode,
    )
    from pietto._project.project_compiled_verification import verify_description

    source = TOP_K_LATERAL.format(kind="left", on=" on m1.id > 3")
    _, built, _ = _compiled_lateral(tmp_path, "postgres", source)
    description = built.root.description
    (join,) = (r for r in description.records if r.address.kind == "join")
    assert join.get("kind") == "left"
    # Otherwise valid: a SEMI or ANTI JOIN outputs only its left input.
    names = FIELDS["join"]
    values = list(join.values)
    values[names.index("kind")] = kind
    if kind in ("semi", "anti"):
        left = next(
            r for r in description.records if r.address == join.get("inputs")[0]
        )
        values[names.index("outputs")] = join.get("outputs")[: len(left.get("ports"))]
    forged = _replaced(description, {join.address: tuple(values)})
    with pytest.raises(CompiledError, match="^COMPILED_LATERAL_JOIN_KIND$"):
        verify_description(forged)
    with pytest.raises(CompiledError, match="^COMPILED_LATERAL_JOIN_KIND$"):
        _load(encode(forged), built)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("kind", ("cross", "inner", "left"))
def test_a_lateral_top_k_replays_from_compiled_input(tmp_path, target, kind):
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Scalar,
    )
    from pietto._project.project_compiled_verification import (
        verify_description,
        verify_export,
    )

    on = {"cross": "", "inner": " on True", "left": " on m1.id > 3"}
    artifact, built, candidate = _compiled_lateral(
        tmp_path, target, TOP_K_LATERAL.format(kind=kind, on=on[kind])
    )
    assert b" LIMIT 2) AS " in candidate.rendered.sql
    # The let's ORDER BY and LIMIT are one inline result unit, read by the
    # JOIN's right input: no unit position, no CTE name, not final.
    description = built.root.description
    records = {r.address: r for r in description.records}
    (capture,) = (r for r in description.records if r.address.kind == "capture_use")
    result = records[records[capture.get("read")].get("producer")]
    assert result.address.kind == "result"
    assert result.get("layout") == (None, (), "t0", False, None)
    assert (result.get("distinct"), result.get("limit")) == (False, 2)
    assert [d for _, d in result.get("ordering")] == ["desc", "asc"]
    projection = records[result.get("input")]
    assert projection.address.kind == "row" and projection.get("layout")[-1] is None
    names = FIELDS["result"]

    def changed(**fields):
        values = list(result.values)
        for name, value in fields.items():
            values[names.index(name)] = value
        return _replaced(description, {result.address: tuple(values)})

    layout = result.get("layout")
    # Claiming a unit position or a CTE name makes it no inline unit.
    with pytest.raises(CompiledError, match="^COMPILED_CAPTURE_USE$"):
        verify_description(changed(layout=(*layout[:-1], 0)))
    with pytest.raises(CompiledError, match="^COMPILED_INLINE_LAYOUT$"):
        verify_description(changed(layout=("p9", *layout[1:])))
    # Another valid LIMIT with its literal is a coherent description; the
    # export verifier re-derives it from the live statement and refuses it.
    literal = records[result.get("limit_literal")]
    values = list(literal.values)
    values[FIELDS["literal"].index("value")] = Scalar("Int", 3)
    limit = list(result.values)
    limit[names.index("limit")] = 3
    forged = _replaced(
        description, {result.address: tuple(limit), literal.address: tuple(values)}
    )
    verify_description(forged)
    with pytest.raises(CompiledError, match="^COMPILED_EXPORT_STATIC_LITERAL$"):
        verify_export(forged, artifact)


# Owner decision 2026-10-15 (D70.05): a correlated NOT IN and a scalar read of
# two lets ending in ORDER BY and LIMIT compile on PostgreSQL with no new
# record kind: each let's ORDER BY and LIMIT are one inline result unit, the
# outermost of its chain, read by the expression block use of its read.
ORDERED_BLOCK_READS = (
    "query result:\n    let m:\n        capture lhs\n        from rhs\n"
    "        where rhs.key == lhs.key\n        select:\n            id\n"
    "        order by:\n            id desc\n        limit 2\n"
    "    let n:\n        capture lhs\n        from rhs\n"
    "        where rhs.id == lhs.id\n        select:\n            key\n"
    "        order by:\n            id\n        limit 1\n"
    "    from lhs\n    where lhs.id not in m\n"
    "    select:\n        a = lhs.id\n        k = scalar n.key\n"
)


def test_ordered_scalar_and_in_reads_replay_from_compiled_input(tmp_path):
    from pietto._project.project_compiled_schema import (
        FIELDS,
        CompiledError,
        Scalar,
    )
    from pietto._project.project_compiled_verification import (
        verify_description,
        verify_export,
    )

    artifact, built, candidate = _compiled_lateral(
        tmp_path, "postgres", ORDERED_BLOCK_READS
    )
    sql = candidate.rendered.sql
    assert (sql.count(b" LIMIT 2) AS "), sql.count(b" LIMIT 1) AS ")) == (1, 1)
    description = built.root.description
    records = {r.address: r for r in description.records}
    captures = [r for r in description.records if r.address.kind == "capture_use"]
    reads = [records[c.get("read")] for c in captures]
    assert [r.address.kind for r in reads] == ["expression_block_use"] * 2
    results = [records[r.get("producer")] for r in reads]
    assert sorted(
        (r.address.kind, r.get("layout")[:2], r.get("layout")[3:], r.get("limit"))
        for r in results
    ) == [
        ("result", (None, ()), (False, None), 1),
        ("result", (None, ()), (False, None), 2),
    ]
    result = results[0]
    names = FIELDS["result"]
    layout = result.get("layout")
    # A unit position makes it no inline unit of the read.
    values = list(result.values)
    values[names.index("layout")] = (*layout[:-1], 0)
    with pytest.raises(CompiledError, match="^COMPILED_CAPTURE_USE$"):
        verify_description(_replaced(description, {result.address: tuple(values)}))
    # Another valid LIMIT with its literal is a coherent description that the
    # export verifier refuses against the live statement.
    literal = records[result.get("limit_literal")]
    literal_values = list(literal.values)
    literal_values[FIELDS["literal"].index("value")] = Scalar("Int", 3)
    values = list(result.values)
    values[names.index("limit")] = 3
    forged = _replaced(
        description,
        {result.address: tuple(values), literal.address: tuple(literal_values)},
    )
    verify_description(forged)
    with pytest.raises(CompiledError, match="^COMPILED_EXPORT_STATIC_LITERAL$"):
        verify_export(forged, artifact)


def test_a_mysql_description_of_an_ordered_block_read_is_refused(tmp_path, monkeypatch):
    # MySQL reads a let's ORDER BY and LIMIT only LATERAL. A MySQL artifact
    # forged past the emission's own refusal and its verifiers describes a
    # scalar or IN read of an inline result unit; the emission verifier and
    # the compiled description (a repinned bundle) each refuse it on their own.
    from types import SimpleNamespace

    from pietto._project import project_sql_emission as emitting
    from pietto._project import project_sql_emission_ast as sql_ast
    from pietto._project import project_sql_emission_inspection as inspection
    from pietto._project.project_compiled_build import _Export
    from pietto._project.project_compiled_schema import CompiledError, encode
    from pietto._project.project_compiled_verification import verify_description
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    verified = SimpleNamespace(verified=True, issues=())
    monkeypatch.setattr(
        sql_ast, "ORDERED_INLINE_READ_TARGETS", frozenset({"postgres", "mysql"})
    )
    monkeypatch.setattr(emitting, "verify_row_query", lambda *_: True)
    for module in (emitting, inspection):
        monkeypatch.setattr(module, "verify_project_sql_emission", lambda *_: verified)
    item = emission.join_witness("mysql", ORDERED_BLOCK_READS)
    _, outcome = emission.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    artifact = outcome.artifact
    assert artifact is not None and b" LIMIT 1) AS " in artifact.rendered.sql
    description = _Export(artifact, None, None).run()
    monkeypatch.undo()
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(CompiledError, match="^COMPILED_MYSQL_CORRELATED_ORDER$"):
        verify_description(description)
    built = SimpleNamespace(
        producer=description.producer, compatibility=description.compatibility
    )
    with pytest.raises(CompiledError, match="^COMPILED_MYSQL_CORRELATED_ORDER$"):
        _load(encode(description), built)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("kind", ("left", "inner"))
def test_an_asof_join_emits_its_latest_row_as_an_anti_join_and_replays(
    tmp_path, kind, target
):
    """A project asof JOIN is the JOIN plus `not any(...)` of a later row: the
    emitted, compiled-replay and live-template SQL are one statement, on MySQL
    with its own quotes."""
    source = CANONICAL.replace("query order_prices", "query result").replace(
        "asof left join", f"asof {kind} join"
    )
    if target == "mysql":
        source = source.replace("postgres.table", "mysql.table")
    checked, outcome = emission.build_case(tmp_path, source, project_contract(target))
    assert checked.verified and outcome.status == "VERIFIED"
    assert outcome.artifact is not None
    sql = outcome.artifact.rendered.sql
    expected = (
        f'{kind.upper()} JOIN "shop"."prices" AS "m1" ON ((("m0"."product_id" = '
        '"m1"."product_id") AND ("m0"."ordered_at" >= "m1"."valid_from")) AND (NOT '
        'EXISTS (SELECT 1 FROM "shop"."prices" AS "e0" WHERE ((("m0"."product_id" = '
        '"e0"."product_id") AND ("m0"."ordered_at" >= "e0"."valid_from")) AND '
        '("e0"."valid_from" > "m1"."valid_from")))))'
    )
    if target == "mysql":
        expected = expected.replace('"', "`")
    assert expected.encode() in sql
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    values = tuple(value.value for value in outcome.artifact.fixed_values)
    assert emit_compiled(loaded, values).rendered.sql == sql
    assert prepare_live_template(outcome.artifact).artifact.rendered.sql == sql


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_max_and_min_of_two_values_emit_replay_and_bind_one_statement(tmp_path, target):
    """`max(a, b)` and `min(a, b)` are the conditionals they mean, None when
    either value is: the emitted, compiled-replay and live-template SQL are one
    statement, and the result is nullable only where an argument is. A Bool
    pair, which project SQL does not order, stays refused."""
    base = emission.parameterized_fixture(target, "", protocol=False)
    header = base["source"].replace("    text: Text\n", "    text: Text | None\n")
    contract = json.loads(base["contract"])
    (text,) = (f for f in contract["sources"][0]["fields"] if f["name"] == "text")
    text["representation"]["nullable"] = True
    body = (
        "table result:\n    from rows\n    select:\n        id\n"
        "        hi = max(id, 3)\n"
        '        word = min(text, "m")\n'
        "        top = max(money, money)\n"
        "        low = min(ratio, ratio)\n"
        "        late = max(text, text)\n"
    )
    encoded = emission.encoded(contract).decode()
    checked, outcome = emission.build_case(tmp_path / "ok", header + body, encoded)
    assert checked.verified and outcome.status == "VERIFIED"
    assert outcome.artifact is not None
    sql = outcome.artifact.rendered.sql
    field, late = (
        ('"s0"."text `""é"', '"late"')
        if target == "postgres"
        else ('`s0`.`text ``"é`', "`late`")
    )
    assert (
        f"(CASE WHEN ({field} IS NOT NULL) THEN (CASE WHEN ({field} < {field}) "
        f"THEN {field} ELSE {field} END) ELSE {field} END) AS {late}"
    ).encode() in sql
    document = json.loads(serialize_project_sql_emission(outcome).decode())
    assert [(item["label"], item["nullable"]) for item in document["columns"]] == [
        ("id", False),
        ("hi", False),
        ("word", True),
        ("top", False),
        ("low", False),
        ("late", True),
    ]
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    values = tuple(value.value for value in outcome.artifact.fixed_values)
    assert emit_compiled(loaded, values).rendered.sql == sql
    assert prepare_live_template(outcome.artifact).artifact.rendered.sql == sql
    flags = "table result:\n    from rows\n    select:\n        id\n        v = min(flag, flag)\n"
    _, blocked = emission.build_case(tmp_path / "bool", header + flags, encoded)
    assert blocked.status == "BLOCKED" and blocked.artifact is None
    assert [(item.code, item.detail) for item in blocked.blockers] == [
        ("PIE-B1003", "comparison_type_pair_not_admitted")
    ]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_max_and_min_of_two_timestamps_or_uuids_emit_replay_and_bind(tmp_path, target):
    """Timestamp and UUID values order as their project comparison does, so
    their `max` and `min` are one emitted, compiled-replay and live-template
    statement on both targets."""
    pg = target == "postgres"
    body = (
        "    from rows\n    select:\n        id\n"
        "        late = max(ts, ts2)\n        first = min(ts, ts)\n"
        "        key = min(u, u)\n"
    )
    checked, outcome = emission.temporal_case(tmp_path / "ok", target, body)
    assert checked.verified and outcome.status == "VERIFIED"
    assert outcome.artifact is not None
    sql = outcome.artifact.rendered.sql
    q = '"' if pg else "`"
    ts, ts2 = f"{q}s0{q}.{q}ts{q}", f"{q}s0{q}.{q}ts2{q}"
    assert (
        f"(CASE WHEN ({ts2} IS NOT NULL) THEN (CASE WHEN ({ts} < {ts2}) "
        f"THEN {ts2} ELSE {ts} END) ELSE {ts2} END) AS {q}late{q}"
    ).encode() in sql
    document = json.loads(serialize_project_sql_emission(outcome).decode())
    assert [(item["label"], item["nullable"]) for item in document["columns"]] == [
        ("id", False),
        ("late", True),
        ("first", False),
        ("key", False),
    ]
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    values = tuple(value.value for value in outcome.artifact.fixed_values)
    assert emit_compiled(loaded, values).rendered.sql == sql
    assert prepare_live_template(outcome.artifact).artifact.rendered.sql == sql


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_max_and_min_of_two_dates_emit_replay_and_bind_on_postgresql(tmp_path, target):
    """On PostgreSQL two Date values of one carrier order as their project
    comparison does, so their `max` and `min` are the conditional of the other
    types, emitted, replayed from compiled input and bound by a live template.
    MySQL keeps the conditional refused until its own differential."""
    body = "    from rows\n    select:\n        id\n        v = max(d, d2)\n"
    if target == "mysql":
        _, blocked = emission.temporal_case(tmp_path, target, body)
        assert blocked.status == "BLOCKED" and blocked.artifact is None
        assert [(item.code, item.detail) for item in blocked.blockers] == [
            ("PIE-B1003", "conditional_realization_not_admitted")
        ]
        return
    checked, outcome = emission.temporal_case(
        tmp_path, target, body + "        w = min(d2, d)\n"
    )
    assert checked.verified and outcome.status == "VERIFIED"
    assert outcome.artifact is not None
    sql = outcome.artifact.rendered.sql
    d, d2 = '"s0"."d"', '"s0"."d2"'
    assert (
        f"(CASE WHEN ({d2} IS NOT NULL) THEN (CASE WHEN ({d} < {d2}) "
        f'THEN {d2} ELSE {d} END) ELSE {d2} END) AS "v", '
        f"(CASE WHEN ({d} IS NOT NULL) THEN (CASE WHEN ({d2} > {d}) "
        f'THEN {d} ELSE {d2} END) ELSE {d} END) AS "w"'
    ).encode() in sql
    document = json.loads(serialize_project_sql_emission(outcome).decode())
    assert [
        (item["label"], item["logical_type"]["name"], item["nullable"])
        for item in document["columns"]
    ] == [("id", "Int", False), ("v", "Date", True), ("w", "Date", True)]
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    values = tuple(value.value for value in outcome.artifact.fixed_values)
    assert emit_compiled(loaded, values).rendered.sql == sql
    assert prepare_live_template(outcome.artifact).artifact.rendered.sql == sql


def test_a_join_of_a_conditional_query_with_a_call_in_its_aggregate_replays(
    tmp_path,
):
    """On PostgreSQL a LEFT JOIN reads a query whose WHERE calls a def that
    inlines to a conditional and counts `lower` of the joined label; under
    bind-safe literals the compiled replay and the live template render the
    emitted SQL, its four slots in rendered order."""
    body = (
        "query pred:\n    from rhs\n    where band(id) == 2\n"
        "    select:\n        id\n        label\n"
        "query result:\n    from lhs\n    let r = pred\n"
        "    left join r on lhs.id == r.id\n    group by lhs.id\n"
        "    select:\n        a = lhs.id\n        n = count(lower(r.label))\n"
    )
    item = emission.labelled_join_witness("postgres", body, policy="bind_safe_literals")
    checked, outcome = emission.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert checked.verified and outcome.status == "VERIFIED"
    assert outcome.artifact is not None
    sql = outcome.artifact.rendered.sql
    assert (
        b'WHERE ((CASE WHEN ("s0"."order.id" <= CAST($1 AS pg_catalog.int8)) '
        b"THEN CAST($2 AS pg_catalog.int8) ELSE CAST($3 AS pg_catalog.int8) END) "
        b"= CAST($4 AS pg_catalog.int8))"
    ) in sql
    assert b' LEFT JOIN "p1" AS "m1" ' in sql
    assert b'COUNT(lower("t0"."c4")) AS "c1"' in sql
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    values = tuple(value.value for value in outcome.artifact.fixed_values)
    assert values == (1, 3, 2, 2)
    assert emit_compiled(loaded, values).rendered.sql == sql
    assert prepare_live_template(outcome.artifact).artifact.rendered.sql == sql


@pytest.mark.parametrize(
    "source",
    (rows.CANONICAL, rows.HEAD + rows.GROUPED, rows.IMPORTED),
    ids=("left", "grouped", "imported"),
)
def test_a_relationship_over_query_rows_replays_as_its_written_on(tmp_path, source):
    """A query's rows passed to a relationship, on the LEFT side, as a
    grouped query keyed by its GROUP BY key (B14) or imported from another
    module, emit the bytes of the same `on` written out; the compiled replay
    and the live template keep them."""
    imported = isinstance(source, dict)
    contract = rows.project_contract(
        customers="rows.pietto" if imported else "main.pietto"
    )
    checked, outcome = emission.build_case(tmp_path / "call", source, contract)
    assert checked.verified and outcome.status == "VERIFIED"
    assert outcome.artifact is not None
    sql = outcome.artifact.rendered.sql
    _, written = emission.build_case(
        tmp_path / "written",
        {path: rows.written_on(text) for path, text in source.items()}
        if imported
        else rows.written_on(source),
        contract,
    )
    assert written.artifact is not None and written.artifact.rendered.sql == sql
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    values = tuple(value.value for value in outcome.artifact.fixed_values)
    assert emit_compiled(loaded, values).rendered.sql == sql
    assert prepare_live_template(outcome.artifact).artifact.rendered.sql == sql


@pytest.mark.parametrize(
    "expression,precision",
    [
        ("money * id", 28),
        ("id * money", 28),
        ("money * 2", 28),
        ("-money", 9),
        ("+money", 9),
        ("-(money * id)", 28),
    ],
)
def test_decimal_multiply_and_sign_close_project_readers(
    tmp_path, expression, precision
):
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure

    body = f"table result:\n    from rows\n    select:\n        result = {expression}\n"
    item = emission.parameterized_fixture("postgres", body, protocol=False)
    checked, outcome = emission.build_case(tmp_path, item["source"], item["contract"])
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    assert outcome.artifact is not None
    document = emission.decode_public(serialize_project_sql_emission(outcome))
    storage = document["columns"][0]["representation"]["storage"]
    assert storage == {"kind": "pg_numeric", "precision": precision, "scale": 2}
    observation = portable.export_emission_observation(
        outcome.artifact, outcome.artifact.request
    )
    assert observation.status is portable.ObservationStatus.OK
    assert observation.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observation.canonical_bytes).status
        is pure.Status.OK
    )
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    replay = emit_compiled(loaded, ())
    assert replay.rendered.sql == outcome.artifact.rendered.sql


def test_mysql_compiled_aggregate_scalar_keeps_two_query_boundary(tmp_path):
    from dataclasses import replace
    from pietto._project.project_compiled_schema import FIELDS, CompiledError, Record
    from pietto._project.project_compiled_verification import verify_description

    item = emission.aggregate_fixture("mysql", "X_aggregate_global", "bag")
    source = item["source"].split("query result:", 1)[0] + (
        "table totals:\n    from agg\n    select:\n        total = min(value)\n"
        "query result:\n    from totals\n    select:\n        result = coalesce(total, 0)\n"
    )
    checked, outcome = emission.build_case(tmp_path, source, item["contract"])
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, ()).rendered.sql == artifact.rendered.sql
    records = built.root.records
    aggregate = next(
        record for record in records.values() if record.address.kind == "aggregate"
    )
    projection = next(
        record
        for record in records.values()
        if record.address.kind == "row"
        and record.get("stage") == "projection"
        and any(value.kind == "operation" for value in record.get("values"))
    )
    assert projection.get("owner") != aggregate.get("owner")
    values = list(projection.values)
    values[FIELDS["row"].index("owner")] = aggregate.get("owner")
    forged = Record(projection.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (
                name,
                tuple(
                    forged if record.address == forged.address else record
                    for record in members
                ),
            )
            for name, members in built.root.description.members
        ),
    )
    with pytest.raises(CompiledError, match="^COMPILED_AGGREGATE_COMPOSITION_TARGET$"):
        verify_description(description)


@pytest.mark.parametrize(
    "expression", ("Float(total)", "total if n > 0 else 0", "total > 0")
)
def test_compiled_aggregate_composition_keeps_two_query_expression_boundaries(
    tmp_path, expression
):
    from dataclasses import replace
    from pietto._project.project_compiled_schema import FIELDS, CompiledError, Record
    from pietto._project.project_compiled_verification import verify_description

    item = emission.aggregate_fixture("postgres", "X_aggregate_global", "bag")
    source = item["source"].split("query result:", 1)[0] + (
        "table totals:\n    from agg\n    select:\n        total = sum(value)\n        n = count()\n"
        "query result:\n    from totals\n    select:\n"
        f"        result = {expression}\n"
    )
    checked, outcome = emission.build_case(tmp_path, source, item["contract"])
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, ()).rendered.sql == artifact.rendered.sql
    records = built.root.records
    aggregate = next(
        record for record in records.values() if record.address.kind == "aggregate"
    )
    projection = next(
        record
        for record in records.values()
        if record.address.kind == "row"
        and record.get("stage") == "projection"
        and any(value.kind == "operation" for value in record.get("values"))
    )
    assert projection.get("owner") != aggregate.get("owner")
    values = list(projection.values)
    values[FIELDS["row"].index("owner")] = aggregate.get("owner")
    forged = Record(projection.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (
                name,
                tuple(
                    forged if record.address == forged.address else record
                    for record in members
                ),
            )
            for name, members in built.root.description.members
        ),
    )
    with pytest.raises(
        CompiledError, match="^COMPILED_AGGREGATE_COMPOSITION_EXPRESSION$"
    ):
        verify_description(description)
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure

    data = portable.export_emission_observation(
        artifact, artifact.request
    ).canonical_bytes
    assert (
        data is not None
        and pure.parse_emission_observation(data).status is pure.Status.OK
    )
    document = json.loads(data)
    bodies = [
        record["fields"]
        for record in document["records"]
        if record["ref"][0] == "row_body"
    ]
    aggregate_body = next(body for body in bodies if body["aggregation"] is not None)
    projection_body = next(
        body
        for body in bodies
        if body["block_kind"] == "projection"
        and any(column[0] == "row_value_column" for column in body["columns"])
    )
    assert projection_body["definition"] != aggregate_body["definition"]
    projection_body["definition"] = aggregate_body["definition"]
    refused = pure.parse_emission_observation(json.dumps(document))
    assert refused.status is pure.Status.INVALID_RELATION
    assert refused.detail == "aggregate composition expression"


@pytest.mark.parametrize("expression", ("1", "1 + 2"))
def test_compiled_global_aggregate_rejects_zero_leaf_projection(tmp_path, expression):
    from dataclasses import replace
    from pietto._project.project_compiled_schema import FIELDS, CompiledError, Record
    from pietto._project.project_compiled_verification import verify_description

    item = emission.aggregate_fixture("postgres", "X_aggregate_global", "bag")
    source = item["source"].split("query result:", 1)[0] + (
        "table totals:\n    from agg\n    select:\n        n = count()\n"
        "query result:\n    from totals\n    select:\n"
        f"        fixed = {expression}\n"
    )
    checked, outcome = emission.build_case(tmp_path, source, item["contract"])
    assert checked.verified and outcome.status == "VERIFIED"
    artifact = outcome.artifact
    assert artifact is not None
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, ()).rendered.sql == artifact.rendered.sql
    aggregate = next(
        record
        for record in built.root.records.values()
        if record.address.kind == "aggregate"
    )
    projection = next(
        record
        for record in built.root.records.values()
        if record.address.kind == "row"
        and record.get("stage") == "projection"
        and any(value.kind != "read" for value in record.get("values"))
    )
    values = list(projection.values)
    values[FIELDS["row"].index("owner")] = aggregate.get("owner")
    forged = Record(projection.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (
                name,
                tuple(
                    forged if record.address == forged.address else record
                    for record in members
                ),
            )
            for name, members in built.root.description.members
        ),
    )
    with pytest.raises(
        CompiledError, match="^COMPILED_GLOBAL_AGGREGATE_COMPOSITION_LEAF$"
    ):
        verify_description(description)


TEXT_WINDOW_DEFAULT_BODY = """query result:
    from rows
    select:
        id
        previous = lag(text, 1, "雪") window(order by id)
        following = lead(text, 1, "a'b") window(order by id)
"""


FLOAT_REMAINDER_BODY = """query result:
    from rows
    select:
        id
        remainder = ratio % 0.1
"""


FLOAT_FIELD_ARITHMETIC_BODY = """query result:
    from rows
    where ratio * 2.0 > 1.0
    select:
        id
        doubled = ratio * 2.0
        summed = ratio + ratio
        negated = -ratio
        nested = ratio - ratio * ratio
        folded = 1.5 + 2.25
"""


TARGETS = ("postgres", "mysql")


def emit(tmp_path, target, body):
    item = probe.parameterized_fixture(
        target, body, "preserve_literals", protocol=False
    )
    return probe.build_case(
        tmp_path, item["source"], item["contract"], "preserve_literals"
    )


def emit_source(tmp_path, target, body):
    item = probe.aggregate_fixture(target, "X_aggregate_grouped", "hidden")
    contract = json.loads(item["contract"])
    header = probe.AGGREGATE_HEADER.format(target=target)
    _, outcome = probe.build_case(
        tmp_path, header + body, probe.encoded(contract).decode(), "preserve_literals"
    )
    return outcome


def row_query(artifact):
    query = artifact.ast
    assert isinstance(query, SQLRowQuery)
    return query


def public(outcome) -> dict[str, Any]:
    """The independent consumer's verdict over the published bytes alone."""
    return probe.decode_public(serialize_project_sql_emission(outcome))


def test_postgres_decimal_carriers_emit_exact_addition(tmp_path):
    checked, outcome = emit(tmp_path, "postgres", S05_POSTGRES_BODY)
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    assert outcome.artifact is not None
    document = json.loads(serialize_project_sql_emission(outcome).decode())
    assert "pg_catalog.numeric(22, 2)" in document["sql"]
    assert "pg_catalog.numeric(10, 2)" in document["sql"]
    observed = portable.export_emission_observation(
        outcome.artifact, outcome.artifact.request
    )
    assert observed.status is portable.ObservationStatus.OK
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )

    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, ()).request.family == "postgres"


@pytest.mark.parametrize("target", TARGETS)
def test_postgres_text_window_defaults_are_escaped_and_widen_the_result(
    tmp_path, target
):
    """E7 opens only static Text literals beside Text lag/lead values."""
    checked, outcome = emit(tmp_path, target, TEXT_WINDOW_DEFAULT_BODY)
    assert checked.verified
    if target == "mysql":
        assert outcome.status == "BLOCKED" and outcome.artifact is None
        assert [(blocker.code, blocker.detail) for blocker in outcome.blockers] == [
            ("PIE-B1003", "window_default_literal_kind_not_realized_yet"),
        ]
        return
    assert outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    sql = artifact.rendered.sql.decode("utf-8")
    assert "E'\\351\\233\\252'" in sql
    assert "E'\\141\\047\\142'" in sql
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    defaults = [
        column["representation"]["domain"]["max_characters"]
        for column in document["columns"]
        if column["label"] in {"previous", "following"}
    ]
    assert len(defaults) == 2 and min(defaults) >= 3
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.status is portable.ObservationStatus.OK
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    assert portable.verify_emission_observation(
        observed.canonical_bytes, artifact, artifact.request
    ).corresponds
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import (
        prepare_compiled_template,
    )

    built = build_compiled(artifact)
    template = prepare_compiled_template(
        load_compiled(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
    )
    assert template.artifact.rendered.sql == artifact.rendered.sql


@pytest.mark.parametrize("target", TARGETS)
def test_postgres_float_remainder_uses_the_exact_binary64_lowering(tmp_path, target):
    """E5 admits same-type Float `%` only through the PostgreSQL exact path."""
    checked, outcome = emit(tmp_path, target, FLOAT_REMAINDER_BODY)
    assert checked.verified
    if target == "mysql":
        assert outcome.status == "BLOCKED" and outcome.artifact is None
        assert [(blocker.code, blocker.detail) for blocker in outcome.blockers] == [
            ("PIE-B1003", "float_remainder_exact_binary64_not_realized")
        ]
        return
    assert outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    sql = artifact.rendered.sql.decode("utf-8")
    assert 'WITH "__pietto_s04_operands" AS MATERIALIZED (SELECT ' in sql
    assert "pg_catalog.float8send" in sql
    assert "pg_catalog.mod" in sql
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.status is portable.ObservationStatus.OK
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    assert portable.verify_emission_observation(
        observed.canonical_bytes, artifact, artifact.request
    ).corresponds
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import (
        prepare_compiled_template,
    )

    built = build_compiled(artifact)
    template = prepare_compiled_template(
        load_compiled(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
    )
    assert template.artifact.rendered.sql == artifact.rendered.sql


@pytest.mark.parametrize("target", TARGETS)
def test_postgres_float_field_arithmetic_rests_on_the_checked_float8_operator(
    tmp_path, target
):
    """E4: PostgreSQL emits Float `+`, `-`, `*` over a field uncast, each with
    the R05 evidence that its checked float8 operator refuses a non-finite
    result (SQLSTATE 22003), and a sign, which never fails, without it; a
    literal fold stays statically checked. The observation, the independent
    public consumer and the compiled template agree. MySQL keeps it refused."""
    checked, outcome = emit(tmp_path, target, FLOAT_FIELD_ARITHMETIC_BODY)
    assert checked.verified
    if target == "mysql":
        assert outcome.status == "BLOCKED" and outcome.artifact is None
        assert [(b.code, b.detail) for b in outcome.blockers] == [
            ("PIE-B1003", "float_literal_operands_required")
        ]
        return
    assert outcome.status == "VERIFIED", outcome.blockers
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    sql = document["sql"]
    ratio = '"t1"."c4"'
    for spelling in (
        f"({ratio} * CAST('2.0' AS pg_catalog.float8)) AS \"doubled\"",
        f'({ratio} + {ratio}) AS "summed"',
        f'(-{ratio}) AS "negated"',
        f'({ratio} - ({ratio} * {ratio})) AS "nested"',
        "(CAST('1.5' AS pg_catalog.float8) + CAST('2.25' AS pg_catalog.float8))",
    ):
        assert spelling in sql
    checked_token = {"overflow": "target_checked_binary64_overflow"}
    assert [
        r["evidence"] for r in document["requirements"] if r["kind"] == "arithmetic"
    ] == [
        [{"operator": "*"}, checked_token],
        [{"operator": "*"}, checked_token],
        [{"operator": "+"}, checked_token],
        [{"operator": "-"}],
        [{"operator": "-"}, checked_token],
        [{"operator": "*"}, checked_token],
        [{"operator": "+"}],
    ]
    assert all(
        c["representation"]["storage"] == {"kind": "pg_float8"}
        and c["representation"]["domain"]
        == {"kind": "finite_float", "format": "binary64"}
        for c in document["columns"][1:]
    )
    artifact = outcome.artifact
    assert artifact is not None
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.status is portable.ObservationStatus.OK
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    assert portable.verify_emission_observation(
        observed.canonical_bytes, artifact, artifact.request
    ).corresponds
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_execution_template import (
        prepare_compiled_template,
    )

    built = build_compiled(artifact)
    template = prepare_compiled_template(
        load_compiled(
            built.payload,
            expected_pin=built.pin,
            accepted_producer=built.producer,
            accepted_compatibility=built.compatibility,
        )
    )
    assert template.artifact.rendered.sql == artifact.rendered.sql


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize(
    "grouped,expression,leaf_functions",
    [
        (False, "coalesce(sum(value), 0)", ("sum",)),
        (False, "sum(value) + sum(value)", ("sum", "sum")),
        (False, "sum(value) * 100 / count()", ("sum", "count")),
        (False, "abs(min(value))", ("min",)),
        (False, "abs(avg(value))", ("avg",)),
        pytest.param(False, "avg(value) / 2.0", ("avg",), id="float_division"),
        pytest.param(
            False, "sum(value) % count()", ("sum", "count"), id="int_remainder"
        ),
        (False, "abs(max(amount))", ("max",)),
        (False, "coalesce(min(amount), max(amount))", ("min", "max")),
        (True, "coalesce(sum(value), 0) + coalesce(key, 0)", ("sum",)),
        (True, "coalesce(key, 0) + 1", ()),
        pytest.param(True, "1 + 2", (), id="grouped_constant"),
    ],
)
def test_aggregate_composition_preserves_leaf_ports_and_closes_readers(
    tmp_path, policy, grouped, expression, leaf_functions
):
    from pietto._project import project_sql_emission_aggregation as grouping
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    body = "query result:\n    from agg\n"
    if grouped:
        body += "    group by:\n        key\n"
    body += f"    select:\n        result = {expression}\n        direct = count()\n"
    checked, outcome = emit_aggregate_composition(tmp_path, body, policy=policy)
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    assert verify_project_sql_emission(artifact, artifact.request).verified
    aggregate_columns = [
        column
        for stage in row_query(artifact).bodies
        for column in stage.columns
        if type(column) is grouping.AggregateValueColumn
    ]
    assert tuple(column.function for column in aggregate_columns) == (
        *leaf_functions,
        "count",
    )
    assert len(
        {id(column.aggregate.source.call) for column in aggregate_columns}
    ) == len(aggregate_columns)
    for column in aggregate_columns:
        if column.function == "sum":
            assert column.column.realization.nullable is True
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    if expression == "coalesce(sum(value), 0)":
        assert document["columns"][0]["nullable"] is False
    observation = portable.export_emission_observation(artifact, artifact.request)
    assert observation.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observation.canonical_bytes).status
        is pure.Status.OK
    )
    assert portable.verify_emission_observation(
        observation.canonical_bytes, artifact, artifact.request
    ).corresponds
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    replay = emit_compiled(
        loaded, tuple(value.value for value in artifact.fixed_values)
    )
    assert replay.rendered.sql == artifact.rendered.sql
    from pietto._project.project_result_output import prepare_output

    assert [
        (c.label, c.realization.nullable) for c in prepare_output(replay).columns
    ] == [(c.label, c.realization.nullable) for c in prepare_output(artifact).columns]


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_aggregate_composition_keeps_legal_repeated_where_parameters(tmp_path, policy):
    from decimal import Decimal
    from pietto._project.project_compiled_schema import CompiledError
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    checked, outcome = emit_aggregate_composition(
        tmp_path,
        "query result(floor: Decimal(9, 2)):\n    from agg\n"
        "    where amount >= floor or amount <= floor\n"
        "    select:\n        result = coalesce(min(amount), max(amount))\n",
        policy=policy,
    )
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    assert [
        (u["owner"]["parameter"], u["server_index"], u["physical_type"])
        for u in document["parameter_uses"]
    ] == [(0, 1, "pg_numeric")] * 2
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.status is portable.ObservationStatus.OUTSIDE_SCHEMA
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    replay = emit_compiled(loaded, (), (Decimal("1.25"),))
    assert replay.rendered.sql == artifact.rendered.sql
    assert len(replay.parameter_uses) == 2
    with pytest.raises(CompiledError, match="COMPILED_BINDING_PARAMETERS"):
        emit_compiled(loaded, (), (Decimal("1.234"),))

    from pietto._project.project_compiled_schema import FIELDS, Record
    from pietto._project.project_compiled_verification import verify_description

    records = built.root.records
    projection = next(
        record
        for record in records.values()
        if record.address.kind == "row" and record.get("stage") == "projection"
    )
    operation = records[projection.get("values")[0]]
    parameter = next(address for address in records if address.kind == "parameter_read")
    values = list(operation.values)
    values[FIELDS["operation"].index("operands")] = (
        operation.get("operands")[0],
        parameter,
    )
    forged = Record(operation.address, tuple(values))
    description = replace(
        built.root.description,
        members=tuple(
            (
                name,
                tuple(
                    forged if record.address == forged.address else record
                    for record in members
                ),
            )
            for name, members in built.root.description.members
        ),
    )
    with pytest.raises(CompiledError, match="^COMPILED_AGGREGATE_PARAMETER_POSITION$"):
        verify_description(description)


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("ordering", ("total", "total desc"))
def test_aggregate_composition_having_alias_and_order_close_readers(
    tmp_path, policy, ordering
):
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_result_output import prepare_output

    checked, outcome = emit_aggregate_composition(
        tmp_path,
        "query result:\n    from agg\n    where rid > 0\n"
        "    group by key\n    select:\n"
        "        total = coalesce(sum(value), 0)\n        raw = sum(value)\n"
        "    having total > 0 and total < 10\n"
        f"    order by {ordering}\n",
        policy=policy,
    )
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    assert [column["nullable"] for column in document["columns"]] == [False, True]
    from pietto._project.project_sql_plan import ProjectSQLPlan

    assert isinstance(checked.plan, ProjectSQLPlan)
    assert len(checked.plan.aggregates) == 2
    assert verify_project_sql_emission(artifact, artifact.request).verified
    observation = portable.export_emission_observation(artifact, artifact.request)
    assert observation.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observation.canonical_bytes).status
        is pure.Status.OK
    )
    assert portable.verify_emission_observation(
        observation.canonical_bytes, artifact, artifact.request
    ).corresponds
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    replay = emit_compiled(
        loaded, tuple(value.value for value in artifact.fixed_values)
    )
    assert replay.rendered.sql == artifact.rendered.sql
    assert [
        column.realization.nullable for column in prepare_output(replay).columns
    ] == [False, True]


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("grouped", (False, True))
def test_aggregate_composition_join_keeps_each_leaf_and_original_input_port(
    tmp_path, policy, grouped
):
    from pietto._project import project_sql_emission_aggregation as grouping
    from pietto._project.project_sql_plan_aggregation import aggregate_call
    from pietto._project.project_sql_emission_ast import SQLJoinQuery
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    body = (
        "query result:\n    from agg\n    let rhs = agg\n"
        "    inner join rhs on agg.rid == rhs.rid\n"
        + ("    group by agg.key\n" if grouped else "")
        + "    select:\n"
        + ("        bucket = coalesce(agg.key, 0)\n" if grouped else "")
        + "        total = coalesce(sum(rhs.value), 0) + coalesce(sum(rhs.value), 0)\n"
        "        raw = sum(agg.value)\n        n = count()\n"
        + (
            "    having total > 0 and total < 100\n    order by total\n"
            if grouped
            else ""
        )
    )
    checked, outcome = emit_aggregate_composition(tmp_path, body, policy=policy)
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None and isinstance(artifact.ast, SQLJoinQuery)
    values = [
        column
        for stage in artifact.ast.bodies
        for column in stage.columns
        if type(column) is grouping.AggregateValueColumn
    ]
    assert tuple(column.function for column in values) == ("sum", "sum", "sum", "count")
    assert len({id(aggregate_call(column.aggregate.source)) for column in values}) == 4
    assert values[0].argument.port is values[1].argument.port
    assert values[0].argument.port is not values[2].argument.port
    assert all(column.column.realization.nullable is True for column in values[:3])
    probe.decode_public(serialize_project_sql_emission(outcome))
    assert verify_project_sql_emission(artifact, artifact.request).verified
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    assert portable.verify_emission_observation(
        observed.canonical_bytes, artifact, artifact.request
    ).corresponds
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert (
        emit_compiled(
            loaded, tuple(value.value for value in artifact.fixed_values)
        ).rendered.sql
        == artifact.rendered.sql
    )


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize(
    "expression,precision",
    (
        ("min(amount) + 1", 10),
        ("max(amount) - 1", 10),
        ("sum(amount) + 1", 29),
        ("min(amount) * 2", 28),
        ("sum(amount) * 2", 47),
        ("abs(sum(amount)) + 1", 29),
        ("-sum(amount)", 28),
        ("abs(sum(amount))", 28),
    ),
)
def test_decimal_aggregate_result_carriers_close_readers(
    tmp_path, policy, expression, precision
):
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    checked, outcome = emit_aggregate_composition(
        tmp_path,
        f"query result:\n    from agg\n    select:\n        result = {expression}\n",
        policy=policy,
    )
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    assert document["columns"][0]["representation"]["storage"] == {
        "kind": "pg_numeric",
        "precision": precision,
        "scale": 2,
    }
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    assert portable.verify_emission_observation(
        observed.canonical_bytes, artifact, artifact.request
    ).corresponds
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert (
        emit_compiled(
            loaded, tuple(value.value for value in artifact.fixed_values)
        ).rendered.sql
        == artifact.rendered.sql
    )


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_composition_having_keeps_one_authored_literal_value(tmp_path, policy):
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    checked, outcome = emit_aggregate_composition(
        tmp_path,
        "query result:\n    from agg\n    where rid > 0\n    group by key\n"
        "    select:\n        total = sum(value) + 1\n        extra = 1\n"
        "    having total > 0 and total < 100\n    order by total\n",
        policy=policy,
    )
    assert checked.verified and outcome.status == "VERIFIED", outcome.blockers
    artifact = outcome.artifact
    assert artifact is not None
    probe.decode_public(serialize_project_sql_emission(outcome))
    defaults = tuple(value.value for value in artifact.fixed_values)
    assert defaults == ((0, 1) if policy == "bind_safe_literals" else ())
    if policy == "bind_safe_literals":
        from pietto._project.project_sql_emission_verification import (
            _active_specialized_literal,
        )

        plan = artifact.request.plan
        shared = next(
            site.position.literal
            for site in plan.literal_sites
            if site.position.role.value == "select"
            and site.position.literal.value == 1
            and site.reason is not None
            and site.reason.value == "specialized_or_structural_context"
        )
        assert _active_specialized_literal(plan, artifact.request.layout, shared)
        inactive = graft(
            plan,
            filters=tuple(
                item for item in plan.filters if item.site.role.value != "satisfying"
            ),
        )
        assert inactive.literal_sites is plan.literal_sites
        assert not _active_specialized_literal(
            inactive, artifact.request.layout, shared
        )
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, defaults).rendered.sql == artifact.rendered.sql
    if defaults:
        rebound = emit_compiled(loaded, (0, 7))
        assert rebound.rendered.sql == artifact.rendered.sql
        assert tuple(value.value for value in rebound.fixed_values) == (0, 7)


def test_postgres_string_agg_orders_by_a_float_key(tmp_path):
    """E6: a Float string_agg order key compares as a PostgreSQL Float group
    key does, by real value with -0.0 and 0.0 tied; the compiled template keeps
    it. (MySQL has no project string_agg.)"""
    outcome = emit_source(
        tmp_path,
        "postgres",
        "table result:\n    from agg\n    select:\n"
        '        summary = string_agg(label, "//", order by ratio desc, rid)\n',
    )
    assert outcome.status == "VERIFIED", outcome.blockers
    assert outcome.artifact is not None
    sql = public(outcome)["sql"]
    assert ' ORDER BY "s0"."ratio value" DESC, "s0"."row id" ASC)' in sql

    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, ()).rendered.sql == outcome.artifact.rendered.sql


# Phase77 Wave A (S16, S10, S08, S11, S14, S17): a MySQL project emits a
# lag/lead Text literal default, a conditional count and tests of a group,
# count, min and max over a window, a distinct-tuple count, a conditional
# beside a JOIN and a scalar call in an aggregate argument over JOIN rows, or
# Decimal and Int arithmetic and signs only in a statement that is one of its
# slice's paired qualification-pack forms with only its names changed;
# everything else keeps its 0.1.11 output.
_LONG = {key: (value + "_" * 63)[:63] for key, value in paired_forms.NAMES.items()}
_LONG_COLUMNS = tuple(f"c{i}" + "_" * 61 for i in range(8))
_S10_KEPT = [
    ("PIE-B1003", "conditional_count_not_admitted_on_target"),
    ("PIE-B1003", "group_test_not_admitted_on_target"),
    ("PIE-B1003", "group_test_not_admitted_on_target"),
]


_S11_KEPT = ("PIE-B1003", "count_distinct_tuple_not_admitted_on_target")
_S14_SHAPE = ("PIE-B1003", "join_shape_not_admitted_in_slice7")
# A conditional beside a JOIN, then a scalar call in an aggregate argument.
_S14_KEPT = (
    [("PIE-B1003", "scalar_projection_requires_later_slice")] * 2 + [_S14_SHAPE],
    [("PIE-B1003", "operator_not_implemented_in_slice6"), _S14_SHAPE],
)


_S17_KEPT = (
    *(("arithmetic_requires_signed_int_operands",),) * 2,
    *(("binary_operator_not_admitted",),) * 2,
    *(("arithmetic_requires_signed_int_operands",) * 2,) * 2,
    *(("binary_operator_not_admitted",),) * 3,
    *(("unary_sign_requires_int_operand",),) * 2,
    ("binary_operator_not_admitted",),
    ("decimal_scale_mismatch",) * 2,
    ("binary_operator_not_admitted",),
)
# Main's refusal of an S17 bundle: of a sign, of the other operations.
_S17_LAW = {41: "COMPILED_UNARY_DOMAIN", 42: "COMPILED_UNARY_DOMAIN"}


def _kept(form):
    if form in paired_forms.S17:
        return [("PIE-B1003", detail) for detail in _S17_KEPT[form - 32]]
    if form in paired_forms.S16:
        return [("PIE-B1003", "window_default_literal_kind_not_realized_yet")]
    if form in paired_forms.S08:
        return [("PIE-B1003", "window_aggregate_approved_non_support_on_mysql")]
    if form in paired_forms.S11:
        return [_S11_KEPT] * paired_forms.FORMS[form][1].count("count_distinct(")
    if form in paired_forms.S14:
        return _S14_KEPT["group by" in paired_forms.FORMS[form][1]]
    return _S10_KEPT


def _policy(form):
    return "bind-safe" if form in paired_forms.BIND_SAFE else "preserve"


def _kind(form):
    """The kind, query or table, of form ``form``'s selected definition."""
    return paired_forms.FORMS[form][1].split(" ", 1)[0]


def _paired_compile(directory, *, name="q16", policy="preserve", kind="query"):
    from pietto.compiler import compile_sql

    return compile_sql(
        str(directory),
        module="main.pietto",
        kind=kind,
        name=name,
        dialect="mysql",
        emission_contract="contract.json",
        literal_policy=policy,
    )


def _paired_query(directory, name="q16", kind="query", policy="preserve"):
    from pietto.execution import compile_query

    return compile_query(
        directory,
        module="main.pietto",
        kind=kind,
        name=name,
        dialect="mysql",
        emission_contract="contract.json",
        literal_policy=policy,
    )


def _sha(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _fixed(form):
    """The keywords of form ``form``'s slice."""
    (fixed,) = (fixed for forms, fixed in pairing.SLICES if form in forms)
    return fixed


@pytest.mark.parametrize("form", range(len(paired_forms.FORMS)))
@pytest.mark.parametrize("width", ("pack", "short", "long"))
def test_mysql_emits_the_paired_forms(tmp_path, form, width, monkeypatch):
    """Each digest the readers compare is recomputed from the pack's text;
    each form emits with the pack's own Pietto names (S10's and S11's shape
    and source are equal ignoring case) and with others."""
    python_route(monkeypatch)
    from pietto.execution import export_bundle, load_bundle

    kind, policy = _kind(form), _policy(form)
    text = pairing.project_text(
        "main.pietto",
        paired_forms.pack(form),
        json.dumps(paired_forms.contract(form)),
        ("result", kind) + ("bind_safe_literals",) * (policy == "bind-safe"),
        pairing._Names(),
        _fixed(form),
    )
    assert _sha(text) == pairing.FORMS[form][0]
    names, physical = (
        ({name: name for name in paired_forms.NAMES}, paired_forms.physical_names(form))
        if width == "pack"
        else (paired_forms.NAMES, paired_forms.physical_names(form))
        if width == "short"
        else (
            _LONG,
            paired_forms.physical_names(
                form, "n" * 63, ("t" * 63, "u" * 63), _LONG_COLUMNS
            ),
        )
    )
    locators = (
        ("app.items", "app.ledger")
        if width == "short"
        else ("s" * 63 + "." + "t" * 63, "s" * 63 + "." + "u" * 63)
    )
    directory = paired_forms.project(
        tmp_path / "p", form, names=names, locators=locators, physical=physical
    )
    if width == "long":
        # As `pietto fmt` writes it: an empty line between declarations.
        main = directory / "main.pietto"
        text = main.read_text(encoding="utf-8")
        for word in ("source", "query", "table", "def"):
            text = text.replace(f"\n{word} ", f"\n\n{word} ")
        # A carriage return unpairs a file, so Windows must not write one.
        main.write_text(text, encoding="utf-8", newline="\n")
    result = _paired_compile(directory, name=names["result"], kind=kind, policy=policy)
    assert result.status == "VERIFIED", result.document
    document = json.loads(result.document)
    sql = document["sql"]
    world = paired_forms.WORLDS[paired_forms.FORMS[form][0]]
    columns = dict(zip((field[0] for field in world[2]), physical[2]))
    assert all(token.format_map(columns) in sql for token in paired_forms.SQL[form])
    assert "E'" not in sql
    if form in paired_forms.S11:
        # MySQL's own COUNT(DISTINCT a, b), once per count_distinct.
        assert "CASE WHEN" not in sql and "ROW(" not in sql
        assert sql.count("COUNT(DISTINCT ") == _kept(form).count(_S11_KEPT)
    assert [c["nullable"] for c in document["columns"]] == paired_forms.NULLABLE[form]
    # A count is a BIGINT, a test of a group a computed signed Bool; an
    # extreme, a lag/lead and a group key keep the value's carrier, and
    # Decimal arithmetic takes PostgreSQL's carrier.
    assert [c["representation"]["storage"] for c in document["columns"]] == [
        {"kind": "my_signed_bool"}
        if logical == "Bool" and form in paired_forms.S10
        else paired_forms.storage(*logical)[0]
        if type(logical) is tuple
        else paired_forms.STORAGE[logical][0]
        for logical in paired_forms.LOGICAL[form]
    ]
    assert _sha(pairing.sql_text(sql.encode())) == pairing.FORMS[form][1]
    bundle = export_bundle(_paired_query(directory, names["result"], kind, policy))
    records = {r.address: r for r in compiled_schema.decode(bundle.payload).records}
    assert (
        _sha(pairing.compiled_text(records, pairing._Names())),
        len(records),
    ) == pairing.FORMS[form][2:]
    loaded = load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert loaded._template.artifact.rendered.sql.decode() == sql


def test_paired_forms_keep_each_keyword_apart_from_names():
    """A slice's keywords are exactly the words of its forms that are no
    names, S08's also S16's: another word in a keyword's place, the frame's
    `rows` among them, gives another reduction."""
    frame = " rows between "
    for forms, fixed in pairing.SLICES:
        seen = set()
        for form in forms:
            text = paired_forms.pack(form)
            reduced = pairing._module(text, pairing._Names(), fixed)
            words = {
                match[0]
                for match in pairing._TOKEN.finditer(text)
                if match[1] is None and match[0][0] != '"'
            } - set(paired_forms.NAMES)
            for word in words:
                other = re.sub(rf"\b{word}\b", "zz", text)
                reduction = pairing._module(other, pairing._Names(), fixed)
                assert reduction != reduced, (form, word)
            if frame in text:
                other = text.replace(frame, " zz between ")
                assert pairing._module(other, pairing._Names(), fixed) != reduced
            seen |= words
        s16 = pairing.SLICES[0][1]
        assert seen == fixed - (s16 - seen if forms == paired_forms.S08 else set())


# S08's own keywords, which stay names in S16's and S10's forms.
_S08_WORDS = (
    "count min max partition preceding current row let group qualify inner join"
    " on Timestamp Date UUID"
).split()


@pytest.mark.parametrize(
    "form,key,word",
    (
        *((1, "previous", word) for word in ("sum", "all", "any", "unique")),
        *((1, key, word) for key in ("previous", "text") for word in _S08_WORDS),
        *((3, "n", word) for word in ("lag", "lead", "order", "count", "partition")),
        (3, "value", "lag"),
        *((6, "w", word) for word in ("sum", "all", "any", "count_distinct", "left")),
        *((17, "d", word) for word in ("sum", "any", "lag", "partition")),
        (17, "r", "order"),
        (25, "value", "lead"),
        *((1, "previous", word) for word in ("count_distinct", "join", "let")),
        *((3, "n", word) for word in ("left", "inner")),
        (3, "value", "on"),
        *((1, "previous", word) for word in ("count", "lower", "len", "where")),
        (17, "d", "trim"),
        *((28, "b", word) for word in ("lag", "any", "order", "partition")),
        (30, "n", "sum"),
        (30, "lhs", "lead"),
        (6, "w", "lower"),
        *((36, "added", word) for word in ("lag", "count_distinct", "where")),
        (32, "factor", "group"),
        (44, "ratio", "lower"),
    ),
)
def test_mysql_forms_take_another_slice_keywords_as_names(tmp_path, form, key, word):
    """One slice's keywords stay names in another's forms: a label or field so
    named still pairs."""
    names = dict(paired_forms.NAMES, **{key: word})
    directory = paired_forms.project(tmp_path / "p", form, names=names)
    result = _paired_compile(directory, kind=_kind(form))
    assert result.status == "VERIFIED", result.document


def _swap(text, old, new):
    assert text.count(old) >= 1
    return text.replace(old, new)


_UNPAIRED = {
    "non_ascii_column": (1, lambda t: t, {"contract": ("column", "c_bödy")}),
    # Letters that fold to ASCII ones ignoring case: Kelvin sign, long s, i.
    "kelvin_column": (1, lambda t: t, {"contract": ("column", "c_\u212a")}),
    "kelvin_locator": (1, lambda t: _swap(t, '"app.', '"\u212aapp.'), None),
    "long_s_locator": (1, lambda t: _swap(t, '"app.', '"\u017fapp.'), None),
    "dotless_i_locator": (1, lambda t: _swap(t, '.items"', '.\u0131tems"'), None),
    "long_label": (1, lambda t: _swap(t, "prv", "p" * 64), None),
    "pietto_prefix": (1, lambda t: _swap(t, "prv", "__PIETTO_prv"), None),
    "case_twin_labels": (0, lambda t: _swap(t, "fu =", "PE ="), None),
    "one_part_locator": (1, lambda t: _swap(t, '"app.items"', '"items"'), None),
    "three_part_locator": (1, lambda t: _swap(t, '"app.items"', '"a.b.items"'), None),
    "other_default": (1, lambda t: _swap(t, '"雪"', '"雨"'), None),
    "wider_default": (1, lambda t: _swap(t, '"雪"', '"雪雪"'), None),
    "swapped_functions": (
        1,
        lambda t: _swap(_swap(_swap(t, "lag(", "@("), "lead(", "lag("), "@(", "lead("),
        None,
    ),
    "offset_two": (
        1,
        lambda t: _swap(t, 'lag(body, 1, "雪")', 'lag(body, 2, "雪")'),
        None,
    ),
    "descending": (
        1,
        lambda t: _swap(t, "(order by k)\n", "(order by k desc)\n"),
        None,
    ),
    "extra_item": (
        1,
        lambda t: t + "        again = lead(body, 1) window(order by k)\n",
        None,
    ),
    "dropped_item": (1, lambda t: t[: t.index("        fol =")], None),
    "reordered_items": (
        1,
        lambda t: _swap(
            t,
            '        prv = lag(body, 1, "雪") window(order by k)\n'
            '        fol = lead(body, 1, "a\'b") window(order by k)\n',
            '        fol = lead(body, 1, "a\'b") window(order by k)\n'
            '        prv = lag(body, 1, "雪") window(order by k)\n',
        ),
        None,
    ),
    "comment": (1, lambda t: _swap(t, "query q16:\n", "# note\nquery q16:\n"), None),
    "spaces_only_line": (1, lambda t: _swap(t, "query q16:", "    \nquery q16:"), None),
    "trailing_space": (
        1,
        lambda t: _swap(t, "    from items\n", "    from items \n"),
        None,
    ),
    "extra_query": (
        1,
        lambda t: t + "\nquery other:\n    from items\n    select:\n        k\n",
        None,
    ),
    "type_alias": (
        1,
        lambda t: "type Key = Int\n" + _swap(t, "    k: Int\n", "    k: Key\n"),
        None,
    ),
    "table_kind": (
        1,
        lambda t: _swap(t, "query q16:", "table q16:"),
        {"kind": "table"},
    ),
    "bind_safe": (1, lambda t: t, {"policy": "bind-safe"}),
    "second_module": (
        1,
        lambda t: t,
        {"module": 'shape S:\n    a: Int\n\nsource s: S = mysql.table("app.s")\n'},
    ),
    "contract_width": (1, lambda t: t, {"contract": ("max_characters", 32)}),
    "contract_premise": (1, lambda t: t, {"contract": ("premise", None)}),
    "contract_order": (1, lambda t: t, {"contract": ("order", None)}),
}


_S10_GROUP_BY = "    group by:\n        bucket\n"
_S10_ITEMS = (
    "        cnt = sum(1 for e in group if e.f)\n",
    "        every_f = all(e.f for e in group)\n",
    '        some_tag = any(e.tag == "a" for e in group)\n',
)
_UNPAIRED.update(
    {
        "s10_other_literal": (3, lambda t: _swap(t, '"a"', '"b"'), None),
        "s10_wider_literal": (3, lambda t: _swap(t, '"a"', '"ab"'), None),
        "s10_swapped_tests": (
            3,
            lambda t: _swap(
                _swap(_swap(t, "all(", "@("), "any(", "all("), "@(", "any("
            ),
            None,
        ),
        "s10_negated_count": (3, lambda t: _swap(t, "if e.f)", "if not e.f)"), None),
        "s10_other_count_test": (
            3,
            lambda t: _swap(t, "if e.f)", 'if e.tag == "a")'),
            None,
        ),
        "s10_swapped_operands": (
            3,
            lambda t: _swap(t, 'e.tag == "a"', '"a" == e.tag'),
            None,
        ),
        # Not a conditional count: check refuses it (PIE-S2315).
        "s10_count_two": (
            3,
            lambda t: _swap(t, "sum(1 for", "sum(2 for"),
            {"blockers": []},
        ),
        "s10_other_key": (
            3,
            lambda t: _swap(t, _S10_GROUP_BY, "    group by:\n        qty\n"),
            None,
        ),
        "s10_extra_key": (
            3,
            lambda t: _swap(t, _S10_GROUP_BY, _S10_GROUP_BY + "        qty\n"),
            None,
        ),
        "s10_where": (
            3,
            lambda t: _swap(
                t,
                "    from entry\n",
                "    from entry\n    where:\n        row_no > 1\n",
            ),
            None,
        ),
        "s10_dropped_item": (
            3,
            lambda t: _swap(t, _S10_ITEMS[2], ""),
            {"blockers": _S10_KEPT[:2]},
        ),
        "s10_extra_item": (
            3,
            lambda t: t + "        again = sum(1 for e in group if e.f)\n",
            {"blockers": [*_S10_KEPT, _S10_KEPT[0]]},
        ),
        "s10_reordered_items": (
            3,
            lambda t: _swap(
                t, _S10_ITEMS[0] + _S10_ITEMS[1], _S10_ITEMS[1] + _S10_ITEMS[0]
            ),
            {"blockers": [_S10_KEPT[1], _S10_KEPT[0], _S10_KEPT[2]]},
        ),
        "s10_two_members": (
            3,
            lambda t: _swap(t, "all(e.f for e in group)", "all(x.f for x in group)"),
            None,
        ),
        "s10_keyword_label": (3, lambda t: _swap(t, "cnt =", "sum ="), None),
        "s10_case_twin_labels": (3, lambda t: _swap(t, "every_f =", "CNT ="), None),
        # The form's shape and source are equal ignoring case; these are not.
        "s10_untwinned_names": (3, lambda t: t.replace("Entry", "Bucket"), None),
        "s10_nullable_label": (
            3,
            lambda t: _swap(t, "    tag: Text\n", "    tag: Text | None\n"),
            {"contract": ("nullable", 3)},
        ),
        "s10_no_unique": (
            3,
            lambda t: _swap(t, "    entry_key = unique(row_no)\n", ""),
            None,
        ),
        "s10_kelvin_column": (3, lambda t: t, {"contract": ("column", "c_K")}),
        "s10_table_kind": (
            3,
            lambda t: _swap(t, "query q16:", "table q16:"),
            {"kind": "table"},
        ),
        "s10_bind_safe": (4, lambda t: t, {"policy": "bind-safe"}),
        "s10_extra_query": (
            5,
            lambda t: (
                t + "\nquery other:\n    from entry\n    select:\n        row_no\n"
            ),
            None,
        ),
        # S08: each window shape, function, frame and argument other than a
        # form's.
        "s08_descending": (
            6,
            lambda t: _swap(
                t, "            order by k\n", "            order by k desc\n"
            ),
            None,
        ),
        "s08_other_frame": (
            7,
            lambda t: _swap(t, "rows between 1 preceding", "rows between 2 preceding"),
            None,
        ),
        # The omitted frame written out: the same SQL, but not the form's text.
        "s08_frame_written_out": (
            6,
            lambda t: _swap(
                t,
                "            order by k\n        )",
                "            order by k\n"
                "            range between unbounded preceding and current row\n"
                "        )",
            ),
            None,
        ),
        "s08_max_for_min": (
            8,
            lambda t: _swap(t, "win = min(k)", "win = max(k)"),
            None,
        ),
        "s08_sum": (7, lambda t: _swap(t, "win = min(k)", "win = sum(k)"), None),
        "s08_avg": (7, lambda t: _swap(t, "win = min(k)", "win = avg(k)"), None),
        "s08_extra_item": (
            6,
            lambda t: t + "        again = count() window(order by k)\n",
            None,
        ),
        "s08_dropped_item": (14, lambda t: t[: t.index("        hiday2 =")], None),
        "s08_reordered_items": (
            13,
            lambda t: _swap(
                t,
                "        cat = count(stamp) window(order by k)\n"
                "        cday = count(day) window(order by k)\n",
                "        cday = count(day) window(order by k)\n"
                "        cat = count(stamp) window(order by k)\n",
            ),
            None,
        ),
        "s08_left_join": (12, lambda t: _swap(t, "inner join", "left join"), None),
        "s08_join_left_side": (
            12,
            lambda t: _swap(t, "max(twin.k)", "max(items.k)"),
            None,
        ),
        "s08_qualify_two": (11, lambda t: _swap(t, ") > 1", ") > 2"), None),
        "s08_grouped_by_flag": (
            10,
            lambda t: _swap(
                t, "max(lo) window(order by lo)", "max(lo) window(order by f)"
            ),
            None,
        ),
        "s08_time_order_key": (
            13,
            lambda t: _swap(
                t,
                "cat = count(stamp) window(order by k)",
                "cat = count(stamp) window(order by stamp)",
            ),
            None,
        ),
        "s08_peer_key_id": (
            16,
            lambda t: _swap(
                t,
                "cnt = count() window(order by rank_key)",
                "cnt = count() window(order by k)",
            ),
            None,
        ),
        "s08_nullable_uuid": (
            13,
            lambda t: _swap(t, "    ident: UUID\n", "    ident: UUID | None\n"),
            {"contract": ("nullable", 7)},
        ),
        "s08_keyword_label": (6, lambda t: _swap(t, "win =", "count ="), None),
        "s08_query_kind": (
            6,
            lambda t: _swap(t, "table q16:", "query q16:"),
            {"kind": "query"},
        ),
        "s08_bind_safe": (6, lambda t: t, {"policy": "bind-safe"}),
    }
)


_S11_ON = "on ledger.row_no == rt.row_no"
_S11_SOURCES = (
    'source entry: Entry = mysql.table("app.items")\n',
    'source ledger: Entry = mysql.table("app.ledger")\n',
)
_S11_ITEMS = (
    "        tf = count_distinct(tag, f)\n",
    "        it = count_distinct(bucket, tag)\n",
)
_UNPAIRED.update(
    {
        "s11_right_join": (17, lambda t: _swap(t, "left join", "right join"), None),
        "s11_full_join": (
            17,
            lambda t: _swap(t, "left join", "full join"),
            {"blockers": [("PIE-B1003", "mysql_full_join_approved_non_support")]},
        ),
        "s11_cross_join": (
            23,
            lambda t: _swap(t, "left join rt " + _S11_ON, "cross join rt"),
            None,
        ),
        "s11_non_unique_on": (
            17,
            lambda t: _swap(t, _S11_ON, "on ledger.bucket == rt.bucket"),
            None,
        ),
        "s11_swapped_on": (
            17,
            lambda t: _swap(t, _S11_ON, "on rt.row_no == ledger.row_no"),
            None,
        ),
        "s11_join_without_let": (
            17,
            lambda t: _swap(
                _swap(
                    _swap(t, "    let rt = entry\n", ""), "join rt on", "join entry on"
                ),
                "rt.",
                "entry.",
            ),
            None,
        ),
        "s11_unused_let_dropped": (
            17,
            lambda t: _swap(t, "    let rtag = rt.tag\n", ""),
            None,
        ),
        "s11_member_order": (
            17,
            lambda t: _swap(t, "(ledger.tag, rt.row_no,", "(rt.row_no, ledger.tag,"),
            None,
        ),
        "s11_other_member": (
            17,
            lambda t: _swap(t, "(ledger.tag,", "(ledger.qty,"),
            None,
        ),
        "s11_extra_member": (
            17,
            lambda t: _swap(t, "rt.tag)", "rt.tag, ledger.f)"),
            None,
        ),
        "s11_fewer_members": (17, lambda t: _swap(t, ", rt.tag)", ")"), None),
        "s11_float_member": (
            26,
            lambda t: _swap(t, "(bucket, qty)", "(bucket, share)"),
            None,
        ),
        "s11_sources_swapped": (
            17,
            lambda t: _swap(t, "".join(_S11_SOURCES), "".join(reversed(_S11_SOURCES))),
            None,
        ),
        "s11_contract_sources_swapped": (
            17,
            lambda t: t,
            {"contract": ("sources", None)},
        ),
        "s11_other_keys_column": (
            17,
            lambda t: t,
            {"contract": ("keys_column", "c_other")},
        ),
        "s11_other_keys_namespace": (
            17,
            lambda t: t,
            {"contract": ("keys_namespace", "other")},
        ),
        "s11_no_unique": (
            17,
            lambda t: _swap(t, "    entry_key = unique(row_no)\n", ""),
            None,
        ),
        "s11_dropped_item": (
            25,
            lambda t: _swap(t, _S11_ITEMS[1], ""),
            {"blockers": [_S11_KEPT] * 2},
        ),
        "s11_extra_item": (
            25,
            lambda t: t + "        again = count_distinct(tag, f)\n",
            {"blockers": [_S11_KEPT] * 4},
        ),
        "s11_reordered_items": (
            25,
            lambda t: _swap(t, "".join(_S11_ITEMS), "".join(reversed(_S11_ITEMS))),
            None,
        ),
        "s11_case_twin_labels": (25, lambda t: _swap(t, "it =", "TF ="), None),
        "s11_keyword_label": (25, lambda t: _swap(t, "tf =", "join ="), None),
        "s11_untwinned_names": (25, lambda t: t.replace("Entry", "Bucket"), None),
        "s11_query_kind": (
            25,
            lambda t: _swap(t, "table q16:", "query q16:"),
            {"kind": "query"},
        ),
        "s11_table_kind": (
            27,
            lambda t: _swap(t, "query q16:", "table q16:"),
            {"kind": "table"},
        ),
        "s11_where": (
            27,
            lambda t: _swap(
                t,
                "    from entry\n",
                "    from entry\n    where:\n        row_no > 1\n",
            ),
            None,
        ),
        "s11_bind_safe": (25, lambda t: t, {"policy": "bind-safe"}),
        "s11_kelvin_column": (25, lambda t: t, {"contract": ("column", "c_\u212a")}),
        "s11_extra_query": (
            26,
            lambda t: (
                t + "\nquery other:\n    from entry\n    select:\n        row_no\n"
            ),
            None,
        ),
    }
)


_S14_ON = "on left_side.k == rt.k"
_S14_E3_ITEMS = (
    "        cnt = count(lower(rt.tag))\n",
    "        day = count_distinct(trim(rt.tag))\n",
)
_UNPAIRED.update(
    {
        "s14_other_bound": (28, lambda t: _swap(t, "v <= 3", "v <= 4"), None),
        "s14_other_result": (28, lambda t: _swap(t, "else 2", "else 5"), None),
        "s14_other_compared": (
            28,
            lambda t: _swap(t, "tier(k) == 2", "tier(k) == 1"),
            None,
        ),
        "s14_written_out": (
            28,
            lambda t: _swap(t, "tier(k) == 2", "(1 if k <= 3 else 2) == 2"),
            None,
        ),
        "s14_parameter_named_as_field": (
            28,
            lambda t: _swap(
                t,
                "tier(v: Int) -> Int: return 1 if v",
                "tier(k: Int) -> Int: return 1 if k",
            ),
            None,
        ),
        "s14_def_dropped": (
            30,
            lambda t: _swap(t, t[t.index("def tier") : t.index("query q16")], ""),
            None,
        ),
        "s14_inner_join": (28, lambda t: _swap(t, "left join", "inner join"), None),
        "s14_left_join": (29, lambda t: _swap(t, "inner join", "left join"), None),
        "s14_swapped_on": (
            28,
            lambda t: _swap(t, _S14_ON, "on rt.k == left_side.k"),
            None,
        ),
        "s14_join_without_let": (
            28,
            lambda t: _swap(
                _swap(
                    _swap(t, "    let rt = picked\n", ""),
                    "join rt on",
                    "join picked on",
                ),
                "rt.",
                "picked.",
            ),
            None,
        ),
        "s14_pred_selects_more": (
            28,
            lambda t: _swap(
                t, "        tag\nquery", "        tag\n        bucket\nquery"
            ),
            None,
        ),
        "s14_other_call": (
            30,
            lambda t: _swap(t, "count(lower(rt.tag))", "count(trim(rt.tag))"),
            None,
        ),
        "s14_dropped_item": (30, lambda t: _swap(t, _S14_E3_ITEMS[1], ""), None),
        "s14_extra_item": (
            31,
            lambda t: t + "        again = count(lower(rt.tag))\n",
            None,
        ),
        "s14_reordered_items": (
            30,
            lambda t: _swap(
                t, "".join(_S14_E3_ITEMS), "".join(reversed(_S14_E3_ITEMS))
            ),
            None,
        ),
        "s14_case_twin_labels": (
            28,
            lambda t: _swap(t, "some_tag =", "EVERY_F ="),
            None,
        ),
        "s14_kelvin_column": (30, lambda t: t, {"contract": ("column", "c_\u212a")}),
        "s14_preserve": (31, lambda t: t, {"policy": "preserve"}),
        "s14_bind_safe": (28, lambda t: t, {"policy": "bind-safe"}),
        "s14_no_protocol": (31, lambda t: t, {"contract": ("protocol", None)}),
        "s14_protocol": (30, lambda t: t, {"contract": ("premise", None)}),
        "s14_extra_query": (
            29,
            lambda t: (
                t + "\nquery other:\n    from left_side\n    select:\n        k\n"
            ),
            None,
        ),
    }
)


_S17_ARITH = ("PIE-B1003", "arithmetic_requires_signed_int_operands")
_S17_BINARY = ("PIE-B1003", "binary_operator_not_admitted")
_S17_PROTOCOL = ("PIE-B1004", "parameter_protocol_declaration_missing")
_S17_ITEMS = ("        plus = cash + k\n", "        minus = cash - k\n")
_UNPAIRED.update(
    {
        "s17_minus_parameter": (
            32,
            lambda t: _swap(t, "cash + mult", "cash - mult"),
            None,
        ),
        "s17_second_parameter": (
            32,
            lambda t: _swap(t, "(mult: Int)", "(mult: Int, other: Int)"),
            None,
        ),
        "s17_nullable_parameter": (
            32,
            lambda t: _swap(t, "(mult: Int)", "(mult: Int | None)"),
            None,
        ),
        "s17_no_protocol": (
            32,
            lambda t: t,
            {"contract": ("protocol", None), "blockers": [_S17_ARITH, _S17_PROTOCOL]},
        ),
        "s17_protocol": (36, lambda t: t, {"contract": ("premise", None)}),
        "s17_other_literal": (40, lambda t: _swap(t, "cash * 2", "cash * 3"), None),
        "s17_literal_first": (40, lambda t: _swap(t, "cash * 2", "2 * cash"), None),
        "s17_bind_safe": (
            40,
            lambda t: t,
            {"policy": "bind-safe", "blockers": [_S17_BINARY, _S17_PROTOCOL]},
        ),
        # Check refuses a def's Decimal(p, s) (PIE-S2397), not this one.
        "s17_through_def": (
            38,
            lambda t: _swap(
                _swap(
                    t,
                    "table q16:",
                    "def times(m: Decimal, n: Int) -> Decimal: return m * n\n"
                    "table q16:",
                ),
                "cash * k",
                "times(cash, k)",
            ),
            None,
        ),
        "s17_through_let": (
            38,
            lambda t: _swap(
                _swap(t, "    from items\n", "    from items\n    let m = cash\n"),
                "cash * k",
                "m * k",
            ),
            None,
        ),
        "s17_swapped_item": (
            36,
            lambda t: _swap(t, "plus = cash + k", "plus = k + cash"),
            None,
        ),
        "s17_dropped_item": (
            36,
            lambda t: _swap(t, _S17_ITEMS[1], ""),
            {"blockers": [_S17_ARITH]},
        ),
        "s17_extra_item": (
            38,
            lambda t: t + "        again = cash * k\n",
            {"blockers": [_S17_BINARY] * 2},
        ),
        "s17_reordered_items": (
            36,
            lambda t: _swap(t, "".join(_S17_ITEMS), "".join(reversed(_S17_ITEMS))),
            None,
        ),
        # The pack names the column as the table; a renaming keeps that.
        "s17_label_not_the_table": (38, lambda t: _swap(t, "q16 = ", "res = "), None),
        "s17_case_twin_labels": (36, lambda t: _swap(t, "minus =", "PLUS ="), None),
        "s17_query_kind": (
            38,
            lambda t: _swap(t, "table q16:", "query q16:"),
            {"kind": "query"},
        ),
        "s17_where": (
            38,
            lambda t: _swap(t, "    from items\n", "    from items\n    where k > 1\n"),
            None,
        ),
        "s17_nullable_money": (
            38,
            lambda t: _swap(
                t, "    cash: Decimal(9, 2)\n", "    cash: Decimal(9, 2) | None\n"
            ),
            {"contract": ("nullable", 3)},
        ),
        "s17_other_scale": (
            38,
            lambda t: _swap(t, "Decimal(9, 2)", "Decimal(9, 3)"),
            {"contract": ("money", {"scale": 3})},
        ),
        "s17_wider_product": (
            45,
            lambda t: _swap(t, "Decimal(46, 30)", "Decimal(47, 30)"),
            {"contract": ("money", {"precision": 47})},
        ),
        "s17_other_world": (
            38,
            lambda t: _swap(t, "    share: Float\n", "    share: Decimal(8, 3)\n"),
            {"contract": ("share", None)},
        ),
        "s17_kelvin_column": (36, lambda t: t, {"contract": ("column", "c_\u212a")}),
        "s17_double_sign": (41, lambda t: _swap(t, "= -cash", "= -(-cash)"), None),
        "s17_swapped_scales": (
            44,
            lambda t: _swap(t, "plus = cash + share", "plus = share + cash"),
            None,
        ),
        "s17_extra_query": (
            41,
            lambda t: t + "\ntable other:\n    from items\n    select:\n        k\n",
            None,
        ),
    }
)


@pytest.mark.parametrize("case", sorted(_UNPAIRED))
def test_mysql_unpaired_statements_keep_the_main_output(tmp_path, case):
    """Every other statement reports its whole output from before Wave A."""
    form, edit, options = _UNPAIRED[case]
    options = options or {}
    directory = paired_forms.project(tmp_path / "p", form)
    main = directory / "main.pietto"
    main.write_text(
        edit(main.read_text(encoding="utf-8")), encoding="utf-8", newline="\n"
    )
    if "module" in options:
        (directory / "other.pietto").write_text(options["module"], newline="\n")
    if "contract" in options:
        contract = json.loads((directory / "contract.json").read_text())
        change, value = options["contract"]
        if change == "max_characters":
            field = contract["sources"][0]["fields"][2]["representation"]
            field["domain"]["max_characters"] = value
            field["storage"]["length"] = value
        elif change == "column":
            contract["sources"][0]["fields"][2]["column"] = value
        elif change == "nullable":
            contract["sources"][0]["fields"][value]["representation"]["nullable"] = True
        elif change in {"money", "share"}:
            # The S17 Decimal field's carrier, or `share` as `dec_ratio`'s.
            field = contract["sources"][0]["fields"][3 if change == "money" else 4]
            representation = field["representation"]
            if change == "share":
                value = {"kind": "decimal", "precision": 8, "scale": 3}
                representation["storage"] = dict(value, kind="my_decimal")
                representation["domain"] = value
            else:
                representation["storage"].update(value)
                representation["domain"].update(value)
        elif change == "keys_column":
            contract["sources"][1]["fields"][2]["column"] = value
        elif change == "keys_namespace":
            contract["sources"][1]["relation"]["namespace"] = value
        elif change == "sources":
            contract["sources"].reverse()
        elif change == "protocol":
            assert contract["environment"].pop()["key"] == "parameter_protocol"
        elif change == "premise":
            contract["environment"].append(
                {
                    "key": "parameter_protocol",
                    "scope": "statement",
                    "value": "mysql_prepared",
                }
            )
        else:
            contract["environment"].reverse()
        (directory / "contract.json").write_text(json.dumps(contract))
    arguments = {"kind": _kind(form), "policy": _policy(form)}
    arguments.update((k, v) for k, v in options.items() if k in {"kind", "policy"})
    result = _paired_compile(directory, **arguments)
    with pairing.closed():
        before = _paired_compile(directory, **arguments)
    assert result.document == before.document
    blockers = json.loads(result.document).get("blockers") or []
    assert [(b["code"], b["subject"]["detail"]) for b in blockers] == options.get(
        "blockers", _kept(form)
    )


@pytest.mark.parametrize(
    "form,edit,other",
    (
        (17, lambda t: _swap(t, "left join", "inner join"), 19),
        (20, lambda t: _swap(t, "inner join", "left join"), 18),
        (24, lambda t: t[: t.index("        dist2 =")], 21),
        (42, lambda t: _swap(t, "= +cash", "= -cash"), 41),
        (38, lambda t: _swap(t, "cash * k", "k * cash"), 39),
        (36, lambda t: _swap(t, "".join(_S17_ITEMS), "        q16 = cash * k\n"), 38),
    ),
)
def test_mysql_variant_that_is_another_form_emits_it(tmp_path, form, edit, other):
    """A JOIN kind, a SELECT list, an operator or an operand order that makes
    one S11 or S17 form another emits as that form does."""
    directory = paired_forms.project(tmp_path / "p", form)
    main = directory / "main.pietto"
    main.write_text(
        edit(main.read_text(encoding="utf-8")), encoding="utf-8", newline="\n"
    )
    result = _paired_compile(directory, kind=_kind(form))
    assert result.status == "VERIFIED", result.document
    expected = _paired_compile(
        paired_forms.project(tmp_path / "other", other), kind=_kind(other)
    )
    assert json.loads(result.document)["sql"] == json.loads(expected.document)["sql"]


@pytest.mark.parametrize("form", (1, 3, 7, 17, 25, 28, 30, 31, 32, 37, 41, 45))
def test_mysql_paired_statement_without_its_sql_keeps_the_main_output(
    tmp_path, monkeypatch, form
):
    """Rule two: a paired statement that does not end as its form's SQL, as
    here after a refused live verification or other SQL, reports the output
    it has without the pairing."""
    python_route(monkeypatch)
    from pietto._project import project_sql_emission as emitting
    from pietto._project.project_sql_emission_verification import (
        EmissionVerification,
    )

    arguments = {"kind": _kind(form), "policy": _policy(form)}
    directory = paired_forms.project(tmp_path / "p", form)
    with pairing.closed():
        before = _paired_compile(directory, **arguments).document
    assert [
        (b["code"], b["subject"]["detail"]) for b in json.loads(before)["blockers"]
    ] == _kept(form)
    with monkeypatch.context() as patch:
        patch.setattr(pairing, "sql_form", lambda sql, form: False)
        assert _paired_compile(directory, **arguments).document == before
    with monkeypatch.context() as patch:
        patch.setattr(
            emitting,
            "verify_project_sql_emission",
            lambda artifact, request: EmissionVerification(("forced",)),
        )
        assert _paired_compile(directory, **arguments).document == before
    assert _paired_compile(directory, **arguments).status == "VERIFIED"


@pytest.mark.parametrize(
    "form,old,new",
    (
        (1, '"雪"', '"雨"'),
        (6, "            order by k\n", "            order by k desc\n"),
    ),
)
def test_mysql_live_verifier_pairs_the_statement_itself(
    tmp_path, monkeypatch, form, old, new
):
    """A statement that emission alone takes for a form, and so emits with
    its Text defaults or its aggregate window, is refused by the live
    verifier's own reading."""
    python_route(monkeypatch)
    from types import SimpleNamespace

    from pietto._project import project_sql_emission_windows as windowing

    directory = paired_forms.project(tmp_path / "p", form)
    main = directory / "main.pietto"
    main.write_text(
        _swap(main.read_text(encoding="utf-8"), old, new),
        encoding="utf-8",
        newline="\n",
    )
    monkeypatch.setattr(
        windowing,
        "pairing",
        SimpleNamespace(
            project_form=lambda request: form, compiled_form=pairing.compiled_form
        ),
    )
    document = _paired_compile(directory, kind=_kind(form)).document
    blockers = json.loads(document).get("blockers")
    assert [(b["code"], b["subject"]["detail"]) for b in blockers or []] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]


def _not_from(monkeypatch, name, filename, function):
    """Make ``pairing.<name>`` find no form when ``function`` of ``filename``
    calls it, and the real one elsewhere; the list records those calls."""
    real, calls = getattr(pairing, name), []

    def reader(value):
        code = sys._getframe(1).f_code
        if code.co_name == function and code.co_filename.endswith(filename):
            calls.append(function)
            return None
        return real(value)

    monkeypatch.setattr(pairing, name, reader)
    return calls


@pytest.mark.parametrize("form", (3, 17, 25))
@pytest.mark.parametrize(
    "filename,function",
    (
        ("project_sql_emission_aggregation.py", "value_column"),
        ("project_sql_emission_verification.py", "_verify_aggregate_body"),
    ),
)
def test_mysql_each_live_aggregate_check_pairs_the_statement_itself(
    tmp_path, monkeypatch, form, filename, function
):
    """Emission's and the live verifier's S10 and S11 argument laws each read
    the pairing themselves: when one alone finds no form, the statement keeps
    main's output."""
    python_route(monkeypatch)
    directory = paired_forms.project(tmp_path / "p", form)
    kind = _kind(form)
    with pairing.closed():
        before = _paired_compile(directory, kind=kind).document
    calls = _not_from(monkeypatch, "project_form", filename, function)
    assert _paired_compile(directory, kind=kind).document == before
    assert calls


@pytest.mark.parametrize("form", (3, 17, 25))
@pytest.mark.parametrize(
    "filename,function",
    (
        ("project_completed_semantics.py", "derive_compiled_semantics"),
        ("project_sql_emission_aggregation.py", "build_compiled_stage"),
        ("project_compiled_verification.py", "verify_unit_body"),
        ("project_completed_semantics.py", "verify_compiled_semantics"),
    ),
)
def test_mysql_each_compiled_aggregate_check_pairs_the_bundle_itself(
    tmp_path, monkeypatch, form, filename, function
):
    """Each compiled check of an S10 or S11 bundle's arguments reads the
    pairing itself: when one alone finds no form, the bundle keeps main's
    refusal."""
    python_route(monkeypatch)
    from pietto.execution import export_bundle

    directory = paired_forms.project(tmp_path / "p", form)
    bundle = export_bundle(_paired_query(directory, kind=_kind(form)))
    calls = _not_from(monkeypatch, "compiled_form", filename, function)
    assert _load_refusal(bundle, bundle.payload) == (
        "PIE-R1004",
        "COMPILED_AGGREGATE_ARGUMENT",
    )
    assert calls


@pytest.mark.parametrize("form", (28, 30, 31))
@pytest.mark.parametrize(
    "filename,function",
    (
        ("project_sql_emission_ast.py", "_emission_blockers"),
        ("project_sql_emission_verification.py", "verify_row_query"),
    ),
)
def test_mysql_each_live_join_shape_check_pairs_the_statement_itself(
    tmp_path, monkeypatch, form, filename, function
):
    """Emission's and the live verifier's JOIN shape checks each read the S14
    pairing themselves: when one alone finds no form, the statement keeps
    main's output."""
    python_route(monkeypatch)
    directory = paired_forms.project(tmp_path / "p", form)
    arguments = {"kind": _kind(form), "policy": _policy(form)}
    with pairing.closed():
        before = _paired_compile(directory, **arguments).document
    calls = _not_from(monkeypatch, "project_form", filename, function)
    assert _paired_compile(directory, **arguments).document == before
    assert calls


# The compiled replay's S14 law: a conditional beside a JOIN, then a scalar
# call in an aggregate argument over JOIN rows.
_S14_LAW = {
    28: "COMPILED_OPERATOR",
    30: "COMPILED_AGGREGATE_ARGUMENT",
    31: "COMPILED_OPERATOR",
}


@pytest.mark.parametrize("form", sorted(_S14_LAW))
def test_mysql_compiled_s14_law_pairs_the_bundle_itself(tmp_path, monkeypatch, form):
    """The replay refuses a MySQL conditional beside a JOIN and a scalar call
    in an aggregate argument over JOIN rows, which main's replay took, unless
    its own reading of the records finds an S14 form."""
    python_route(monkeypatch)
    from pietto.execution import export_bundle

    directory = paired_forms.project(tmp_path / "p", form)
    bundle = export_bundle(
        _paired_query(directory, kind=_kind(form), policy=_policy(form))
    )
    calls = _not_from(
        monkeypatch,
        "compiled_form",
        "project_completed_semantics.py",
        "derive_compiled_semantics",
    )
    assert _load_refusal(bundle, bundle.payload) == ("PIE-R1004", _S14_LAW[form])
    assert calls


# MySQL statements main emits: a def that inlines to a conditional at the
# JOIN query's own SELECT item, and with no JOIN a conditional and a scalar
# call in an aggregate argument.
_S14_MAIN = {
    "joined_select": "query q16:\n    from left_side\n    let rt = right_side\n"
    "    left join rt on left_side.k == rt.k\n"
    "    select:\n        every_f = left_side.k\n        some_tag = tier(left_side.k)\n",
    "no_join_conditional": "query q16:\n    from right_side\n    where tier(k) == 2\n"
    "    select:\n        k\n",
    "no_join_call": "query q16:\n    from right_side\n    group by k\n"
    "    select:\n        every_f = k\n        cnt = count(lower(tag))\n",
}


@pytest.mark.parametrize("case", sorted(_S14_MAIN))
def test_mysql_compiled_s14_law_keeps_what_main_emits(tmp_path, case, monkeypatch):
    """The law reads only the S14 positions: what main emits on MySQL still
    replays."""
    python_route(monkeypatch)
    from pietto.execution import export_bundle, load_bundle

    directory = paired_forms.project(tmp_path / "p", 28)
    main = directory / "main.pietto"
    text = main.read_text(encoding="utf-8")
    main.write_text(text[: text.index("query picked:")] + _S14_MAIN[case])
    result = _paired_compile(directory)
    assert result.status == "VERIFIED", result.document
    bundle = export_bundle(_paired_query(directory))
    loaded = load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    sql = json.loads(result.document)["sql"]
    assert loaded._template.artifact.rendered.sql.decode() == sql


def test_mysql_compiled_s14_law_reads_the_executed_statement_only(tmp_path):
    """The law judges the records the statement executes: the same conditional
    outside them, as a retained relation's would be, is not its concern."""
    from pietto.execution import export_bundle
    from pietto._project import project_sql_emission_joins as joining
    from pietto._project.project_compiled_schema import selected_records

    bundle = export_bundle(_paired_query(paired_forms.project(tmp_path / "p", 28)))
    description = compiled_schema.decode(bundle.payload)
    records = {r.address: r for r in description.records}
    executable = selected_records(records, records[description.query])
    assert joining.compiled_sited_problem(records, executable) == "COMPILED_OPERATOR"
    joined = {records[a].get("owner") for a in executable if a.kind == "join"}
    rows = {a for a in executable if a.kind == "row"}
    beside = {a for a in rows if records[a].get("owner") not in joined}
    assert beside and beside != rows
    assert joining.compiled_sited_problem(records, executable - beside) is None


_S14_JOINED = (
    "query result:\n    from lhs\n    let r = pred\n"
    "    left join r on lhs.id == r.id\n"
    "    select:\n        a = lhs.id\n        b = r.b\n"
)
# PostgreSQL statements at each S14 position, by where the conditional or
# call sits: a SELECT item, not only a WHERE, and below an operator.
_S14_POSITIONS = {
    "select_of_the_joined_query": (
        "query pred:\n    from rhs\n    select:\n        id\n        b = band(id)\n"
        + _S14_JOINED,
        "COMPILED_OPERATOR",
    ),
    "select_of_a_query_reading_joined_rows": (
        "query joined:\n    from lhs\n    let r = rhs\n"
        "    inner join r on lhs.id == r.id\n"
        "    select:\n        a = lhs.id\n        label = r.label\n"
        "query result:\n    from joined\n    select:\n        a\n        b = band(a)\n",
        "COMPILED_OPERATOR",
    ),
    "select_of_a_capturing_let_read_lateral": (
        "query result:\n    let m:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key\n"
        "        select:\n            id\n            b = band(rhs.id)\n"
        "    from lhs\n    let m1 = m\n    left join m1 on True\n"
        "    select:\n        a = lhs.id\n        b = m1.b\n",
        "COMPILED_OPERATOR",
    ),
    "a_call_below_an_operator_in_an_aggregate_argument": (
        "query result:\n    from lhs\n    let r = rhs\n"
        "    left join r on lhs.id == r.id\n    group by lhs.id\n"
        "    select:\n        a = lhs.id\n        n = count(len(r.label) + 1)\n",
        "COMPILED_AGGREGATE_ARGUMENT",
    ),
    "a_comparison": (
        "query pred:\n    from rhs\n    select:\n        id\n        b = id >= 2\n"
        + _S14_JOINED,
        None,
    ),
}


@pytest.mark.parametrize("case", sorted(_S14_POSITIONS))
def test_mysql_compiled_s14_law_reads_every_position(tmp_path, case):
    """The law finds a conditional in any row value of a definition beside
    the JOIN and a scalar call anywhere in an aggregate argument, as the
    records PostgreSQL emits there hold them; a comparison is no concern."""
    from pietto._project import project_sql_emission_joins as joining
    from pietto._project.project_compiled_schema import selected_records

    body, expected = _S14_POSITIONS[case]
    item = emission.labelled_join_witness("postgres", body)
    _, outcome = emission.build_case(tmp_path, item["source"], item["contract"])
    assert outcome.artifact is not None, outcome.blockers
    description = compiled_schema.decode(build_compiled(outcome.artifact).payload)
    records = {r.address: r for r in description.records}
    executable = selected_records(records, records[description.query])
    assert joining.compiled_sited_problem(records, executable) == expected


@pytest.mark.parametrize(
    "form,filename,function",
    (
        *(
            (form, "project_sql_emission_rows.py", "_binary")
            for form in (32, 35, 36, 40, 43, 44)
        ),
        *(
            (form, "project_sql_emission_rows.py", "build_row_value")
            for form in (41, 43)
        ),
        *(
            (form, "project_sql_emission_verification.py", "_row_realization")
            for form in (32, 36, 38, 41, 42, 44, 45)
        ),
    ),
)
def test_mysql_each_live_s17_check_pairs_the_statement_itself(
    tmp_path, monkeypatch, form, filename, function
):
    """Emission's arithmetic and sign laws and the live verifier's each read
    the S17 pairing themselves: when one alone finds no form, the statement
    keeps main's output."""
    python_route(monkeypatch)
    directory = paired_forms.project(tmp_path / "p", form)
    kind = _kind(form)
    with pairing.closed():
        before = _paired_compile(directory, kind=kind).document
    calls = _not_from(monkeypatch, "project_form", filename, function)
    assert _paired_compile(directory, kind=kind).document == before
    assert calls


@pytest.mark.parametrize("form", (32, 36, 38, 41, 43, 44, 45))
@pytest.mark.parametrize(
    "function", ("derive_compiled_semantics", "verify_compiled_semantics")
)
def test_mysql_each_compiled_s17_check_pairs_the_bundle_itself(
    tmp_path, monkeypatch, form, function
):
    """The semantics derivation and its verifier each read an S17 bundle's
    pairing themselves: when one alone finds no form, the bundle keeps main's
    refusal of a MySQL Decimal operation."""
    python_route(monkeypatch)
    from pietto.execution import export_bundle

    directory = paired_forms.project(tmp_path / "p", form)
    bundle = export_bundle(_paired_query(directory, kind=_kind(form)))
    calls = _not_from(
        monkeypatch, "compiled_form", "project_completed_semantics.py", function
    )
    assert _load_refusal(bundle, bundle.payload) == (
        "PIE-R1004",
        _S17_LAW.get(form, "COMPILED_PHYSICAL_DOMAIN"),
    )
    assert calls


@pytest.mark.parametrize(
    "form,old,new",
    ((40, "cash * 2", "cash * 3"), (41, "= -cash", "= -(-cash)")),
)
def test_mysql_live_verifier_pairs_an_s17_statement_itself(
    tmp_path, monkeypatch, form, old, new
):
    """A statement that emission alone takes for an S17 form, and so emits,
    is refused by the live verifier's own reading."""
    python_route(monkeypatch)
    from types import SimpleNamespace

    from pietto._project import project_sql_emission_rows as rowing

    directory = paired_forms.project(tmp_path / "p", form)
    main = directory / "main.pietto"
    main.write_text(
        _swap(main.read_text(encoding="utf-8"), old, new),
        encoding="utf-8",
        newline="\n",
    )
    monkeypatch.setattr(
        rowing, "pairing", SimpleNamespace(project_form=lambda request: form)
    )
    blockers = json.loads(_paired_compile(directory, kind="table").document)
    assert [(b["code"], b["subject"]["detail"]) for b in blockers["blockers"]] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]


@pytest.mark.parametrize(
    "function", ("derive_compiled_semantics", "verify_compiled_semantics")
)
@pytest.mark.parametrize(
    "form,old,new",
    ((40, '["Int","2"]', '["Int","3"]'), (41, "c_cash", "c_\u212a")),
)
def test_mysql_each_compiled_s17_check_refuses_a_bundle_by_itself(
    tmp_path, monkeypatch, function, form, old, new
):
    """A forged S17 bundle that one compiled check alone takes for a form is
    refused by the other's own reading: the verifier's finding has no public
    detail (PIE-R1999), as for any derivation it does not confirm."""
    python_route(monkeypatch)
    directory = paired_forms.project(tmp_path / "p", form)
    bundle, payload = _paired_payload(directory, form, old, new)
    real = pairing.compiled_form

    def reader(records):
        code = sys._getframe(1).f_code
        fooled = code.co_name == function and code.co_filename.endswith(
            "project_completed_semantics.py"
        )
        return form if fooled and not pairing.rows.AS_MAIN.get() else real(records)

    monkeypatch.setattr(pairing, "compiled_form", reader)
    assert _load_refusal(bundle, payload) == (
        ("PIE-R1999", None)
        if function == "derive_compiled_semantics"
        else ("PIE-R1004", _S17_LAW.get(form, "COMPILED_PHYSICAL_DOMAIN"))
    )


def test_paired_forms_differ_but_may_share_their_sql():
    """Each form has its own module and records, while SQL forgets types and
    so may be another form's: rule two checks a form's own SQL."""
    for column in (0, 2):
        assert len({form[column] for form in pairing.FORMS}) == len(pairing.FORMS)
    # money * id over Decimal(9, 2) and Decimal(46, 30); money + id and + ratio.
    assert pairing.FORMS[38][1] == pairing.FORMS[45][1]
    assert pairing.FORMS[36][1] == pairing.FORMS[37][1] == pairing.FORMS[44][1]
    sql = b"SELECT (`s0`.`c_cash` * `s0`.`c_id`) AS `q16` FROM `app`.`items` AS `s0`"
    assert [form for form in paired_forms.S17 if pairing.sql_form(sql, form)] == [
        38,
        39,
        45,
    ]


# The place of the requirement origin of form 3's and form 7's `mysql.table`
# literal.
_S10_ORIGIN = '["main.pietto",10,35,10,46]'
_S08_ORIGIN = '["main.pietto",8,1,15,10]'
# A target contract's encoding as a bundle spells it, and a lone surrogate.
_ENCODING = '\\"value\\":\\"utf8mb4\\"}'
_SURROGATE = '\\"value\\":\\"\\\\ud800\\"}'


def _paired_payload(directory, form, old, new):
    from pietto.execution import export_bundle

    bundle = export_bundle(_paired_query(directory, kind=_kind(form)))
    payload = bundle.payload.replace(old.encode(), new.encode())
    assert payload != bundle.payload
    return bundle, payload


def _load_refusal(bundle, payload):
    from pietto.execution import RequestRejected, load_bundle

    with pytest.raises(RequestRejected) as rejected:
        load_bundle(
            payload,
            expected_pin=compiled_schema.content_pin(payload),
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
        )
    return rejected.value.code, rejected.value.failure.detail


@pytest.mark.parametrize(
    "form,old,new,paired",
    (
        (1, '["Text","雪"]', '["Text","雨"]', False),
        (1, '"c5"', '"c9"', False),
        (1, '"lag"', '"lead"', False),
        (1, "c_body", "c_K", False),
        # Still the form's records, but `c2` is also a name the SQL generates.
        (1, "c_body", "c2", True),
        (3, '["Text","a"]', '["Text","b"]', False),
        (3, '"group_any"', '"group_all"', False),
        (3, "c_body", "c_K", False),
        (3, "c_body", "c2", True),
        # A requirement origin without a place is no form, and one with a
        # malformed place is a form's records: main's refusal of its place.
        (3, _S10_ORIGIN, "[]", False),
        (3, _S10_ORIGIN, '["main.pietto"]', True),
        (7, '"min"', '"max"', False),
        (15, "c_g", "c_K", False),
        (15, "c_g", "c2", True),
        # An S08 requirement origin without a place is no form, and one with a
        # malformed place is a form's records that a check after the window's
        # refuses: main's refusal, from the window check.
        (7, _S08_ORIGIN, "[]", False),
        (7, _S08_ORIGIN, '["main.pietto"]', True),
        # A contract the records cannot spell in UTF-8 is no form.
        (1, _ENCODING, _SURROGATE, False),
        (3, _ENCODING, _SURROGATE, False),
        (7, _ENCODING, _SURROGATE, False),
        (17, "c_body", "c_\u212a", False),
        (17, "c_body", "c2", True),
        (25, "c_body", "c_\u212a", False),
        (25, "c_body", "c2", True),
        (25, _ENCODING, _SURROGATE, False),
        (28, '["Int","3"]', '["Int","4"]', False),
        (28, "c_body", "c_\u212a", False),
        (28, "c_body", "c2", True),
        (30, '"lower"', '"upper"', False),
        (30, "c_body", "c_\u212a", False),
        (30, "c_body", "c2", True),
        # A header parameter's label is a name too: 64 bytes is none.
        (32, '"mult"', '"' + "m" * 64 + '"', False),
        (32, '["binary","+"]', '["binary","-"]', False),
        (36, "c_cash", "c_\u212a", False),
        # Still the form's records, but its SQL then reads another column.
        (36, "c_cash", "s0", True),
        (40, '["Int","2"]', '["Int","3"]', False),
        (41, "c_cash", "c_\u212a", False),
        (44, "c_share", "c_\u212a", False),
    ),
)
def test_mysql_forged_paired_bundles_are_refused(tmp_path, form, old, new, paired):
    """Each keeps main's refusal of a MySQL Text default, conditional count,
    test of a group, aggregate window or distinct-tuple count bundle, or the
    S14 law's of a conditional beside a JOIN or a call in an aggregate argument
    over JOIN rows, also of one whose records are a form's but whose SQL is
    not or that another check refuses."""
    directory = paired_forms.project(tmp_path / "p", form)
    bundle, payload = _paired_payload(directory, form, old, new)
    records = {r.address: r for r in compiled_schema.decode(payload).records}
    assert (pairing.compiled_form(records) == form) is paired
    assert _load_refusal(bundle, payload) == (
        ("PIE-R1008", "COMPILED_JSON")
        if new == _SURROGATE
        else ("PIE-R1008", "COMPILED_WINDOW_STATIC")
        if form in paired_forms.S16
        else ("PIE-R1008", "COMPILED_WINDOW_FUNCTION")
        if form in paired_forms.S08
        else ("PIE-R1008", "COMPILED_REQUIREMENT_LOCATION")
        if old == _S10_ORIGIN
        else ("PIE-R1004", _S17_LAW.get(form, "COMPILED_PHYSICAL_DOMAIN"))
        if form in paired_forms.S17
        else ("PIE-R1004", _S14_LAW.get(form, "COMPILED_AGGREGATE_ARGUMENT"))
    )


@pytest.mark.parametrize("form", (1, 7))
def test_mysql_paired_bundle_failing_open_loads_as_main(tmp_path, monkeypatch, form):
    """Rule two on loading: a form's records whose open load ends in any
    other outcome, here an unexpected error, get main's refusal."""
    python_route(monkeypatch)
    from pietto.execution import export_bundle

    directory = paired_forms.project(tmp_path / "p", form)
    bundle = export_bundle(_paired_query(directory, kind=_kind(form)))

    def fail(sql, form):
        raise RuntimeError("forced")

    monkeypatch.setattr(pairing, "sql_form", fail)
    detail = (
        "COMPILED_WINDOW_STATIC"
        if form in paired_forms.S16
        else "COMPILED_WINDOW_FUNCTION"
    )
    assert _load_refusal(bundle, bundle.payload) == ("PIE-R1008", detail)


def test_mysql_compiled_window_stage_pairs_the_bundle_itself(tmp_path, monkeypatch):
    """A bundle that only the window arguments' check takes for a form is
    refused by the window stage's own reading of its aggregate."""
    python_route(monkeypatch)
    from types import SimpleNamespace

    from pietto._project import project_sql_emission_windows as windowing

    directory = paired_forms.project(tmp_path / "p", 7)
    bundle, payload = _paired_payload(directory, 7, '"min"', '"max"')
    monkeypatch.setattr(
        windowing,
        "pairing",
        SimpleNamespace(
            compiled_form=lambda records: 7, project_form=pairing.project_form
        ),
    )
    assert _load_refusal(bundle, payload) == (
        "PIE-R1004",
        "COMPILED_WINDOW_AGGREGATE_CASTS",
    )


def _pure_document(tmp_path, form):
    directory = paired_forms.project(tmp_path / "p", form)
    names = dict(paired_forms.NAMES, result="result")
    paired_forms.project(directory, form, names=names)
    contract = (directory / "contract.json").read_text()
    source = (directory / "main.pietto").read_text(encoding="utf-8")
    _, outcome = probe.build_case(tmp_path / "case", source, contract)
    artifact = outcome.artifact
    assert outcome.status == "VERIFIED" and artifact is not None, outcome.blockers
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    return observed.canonical_bytes


def test_pure_reads_a_mysql_lag_default_by_its_position(tmp_path):
    """The pure reader refuses a MySQL Text default, also one whose role a
    forged document relabels."""
    canonical = _pure_document(tmp_path, 1)
    genuine = pure.parse_emission_observation(canonical)
    assert (genuine.status, genuine.detail) == (
        pure.Status.INVALID_RELATION,
        "window value result representation",
    )
    document = json.loads(canonical)
    for record in document["records"]:
        if (
            record["ref"][0] == "window_argument"
            and record["fields"]["role"] == "default"
        ):
            record["fields"]["role"] = "offset"
    forged = pure.parse_emission_observation(
        json.dumps(document, ensure_ascii=False, separators=(",", ":")).encode()
    )
    assert (forged.status, forged.detail) == (
        pure.Status.INVALID_RELATION,
        "window structural argument roles",
    )


@pytest.mark.parametrize("form", (28, 29, 30))
def test_pure_reads_paired_s14_documents_as_before(tmp_path, form):
    """The pure reader judges an S14 document by its own laws, as before:
    none of them reads a conditional beside a JOIN or a call in an aggregate
    argument over JOIN rows, so it takes the paired forms' documents."""
    observed = pure.parse_emission_observation(_pure_document(tmp_path, form))
    assert observed.status is pure.Status.OK


@pytest.mark.parametrize("form", (36, 37, 38, 40, 41, 43, 44, 45))
def test_pure_reads_paired_s17_documents_as_before(tmp_path, form):
    """The pure reader judges an S17 document by its own laws, as before: it
    checks Decimal carriers only on PostgreSQL, so it takes the paired forms'
    MySQL documents."""
    observed = pure.parse_emission_observation(_pure_document(tmp_path, form))
    assert observed.status is pure.Status.OK


@pytest.mark.parametrize("form", (*paired_forms.S10, *paired_forms.S11))
def test_pure_keeps_refusing_mysql_paired_aggregates(tmp_path, form):
    """The pure reader judges a paired S10 or S11 document on its own: as
    before, it refuses every MySQL conditional count, test of a group and
    distinct-tuple count."""
    observed = pure.parse_emission_observation(_pure_document(tmp_path, form))
    assert (observed.status, observed.detail) == (
        pure.Status.INVALID_RELATION,
        "conditional aggregate shape"
        if form in paired_forms.S10
        else "count_distinct_tuple shape",
    )


@pytest.mark.parametrize("form", paired_forms.S08)
def test_pure_keeps_refusing_mysql_aggregate_windows(tmp_path, form):
    """The pure reader judges a paired S08 document on its own: as before, it
    refuses every MySQL aggregate window."""
    observed = pure.parse_emission_observation(_pure_document(tmp_path, form))
    assert (observed.status, observed.detail) == (
        pure.Status.INVALID_RELATION,
        "window aggregate",
    )
