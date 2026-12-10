"""Admitted window emission: families, frames, named uses, modifiers and QUALIFY.

Every artifact below is produced by the installed emission path from an ordinary
authored project. A verdict is taken from the published status and the emitted
bytes, never from a production builder deciding that its own output is correct.
"""

import json

import pytest

import _pietto_sql_emission as probe
from _pietto_sql_window import select_body
from pietto._project.project_sql_emission import serialize_project_sql_emission

TARGETS = ("postgres", "mysql")
# R14 admits exactly these identities; R15 owns the three frame-sensitive ones.
FAMILIES = {
    "row_number": ("row_number()", "ROW_NUMBER()"),
    "rank": ("rank()", "RANK()"),
    "dense_rank": ("dense_rank()", "DENSE_RANK()"),
    "percent_rank": ("percent_rank()", "PERCENT_RANK()"),
    "cume_dist": ("cume_dist()", "CUME_DIST()"),
    "ntile": ("ntile(2)", "NTILE(2)"),
    "lag": ("lag(id, 1, 0)", "LAG("),
    "lead": ("lead(id, 1)", "LEAD("),
    "first_value": ("first_value(id)", "FIRST_VALUE("),
    "last_value": ("last_value(id)", "LAST_VALUE("),
    "nth_value": ("nth_value(id, 2)", "NTH_VALUE("),
}


def sql_of(outcome) -> str:
    assert outcome.artifact is not None
    return outcome.artifact.rendered.sql.decode()


# Query `w` of an R08 `nums` world ranks its rows; each shape reads `w` and
# names its result column's storage and range.
RANKED = (
    "query w:\n    from nums\n    select:\n        rn = {call} window(order by id)\n"
)
I64_MAX = str((1 << 63) - 1)
RANK_SHAPES = {
    "rank": (
        "query result:\n    from w\n    select:\n        lo = rn\n",
        "my_bigint",
        "0",
        I64_MAX,
    ),
    "operation": (
        "query result:\n    from w\n    select:\n        lo = rn - 5\n",
        "my_signed_int",
        "-5",
        str((1 << 63) - 6),
    ),
    # R22 merges the ranges; a my_signed_int operand, such as a literal, makes
    # the column a my_signed_int in either order, and two my_bigint operands
    # keep my_bigint.
    "literal_set": (
        "query a:\n    from w\n    select:\n        lo = rn\n"
        "query b:\n    from nums\n    select:\n        lo = 1\n"
        "query result:\n    union all:\n        from a\n        from b\n",
        "my_signed_int",
        "0",
        I64_MAX,
    ),
    "bigint_set": (
        "query a:\n    from w\n    select:\n        lo = rn\n"
        "query b:\n    from nums\n    select:\n        lo = b\n"
        "query result:\n    union all:\n        from b\n        from a\n",
        "my_bigint",
        str(-(1 << 63)),
        I64_MAX,
    ),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("family", ("row_number", "rank", "dense_rank", "ntile"))
def test_each_reader_refuses_a_rank_cast_for_the_other_target(
    tmp_path, monkeypatch, target, family
):
    """A MySQL rank or bucket is cast to SIGNED and a PostgreSQL one is not
    (PL.73). Emission forced to the other target's choice, past its own
    verifiers, is refused by each reader by its own rule: plain verification
    its plan, compiled replay its bundle loaded under the same forced casts,
    the pure boundary its document and the public decoder its artifact."""
    from types import SimpleNamespace

    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission as emitting
    from pietto._project import project_sql_emission_inspection as inspection
    from pietto._project import project_sql_emission_windows as windowing
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_compiled_schema import CompiledError
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    call, spelling = FAMILIES[family]
    body = RANKED.format(call=call) + RANK_SHAPES["rank"][0]
    casts = windowing.aggregate_casts

    def forced(dialect, function, arguments):
        argument_cast, result_cast = casts(dialect, function, arguments)
        if function == family:
            result_cast = None if dialect == "mysql" else "SIGNED"
        return argument_cast, result_cast

    monkeypatch.setattr(windowing, "aggregate_casts", forced)
    monkeypatch.setattr(emitting, "verify_row_query", lambda *_: True)
    verified = SimpleNamespace(verified=True, issues=())
    for module in (emitting, inspection, portable):
        monkeypatch.setattr(module, "verify_project_sql_emission", lambda *_: verified)
    _, outcome = probe.division_world(tmp_path, target, body)
    artifact = outcome.artifact
    assert outcome.status == "VERIFIED" and artifact is not None
    assert ("CAST(" + spelling in sql_of(outcome)) is (target == "postgres")
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    document = serialize_project_sql_emission(outcome)
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    with pytest.raises(CompiledError, match="^COMPILED_WINDOW_AGGREGATE_CASTS$"):
        emit_compiled(loaded, ())
    monkeypatch.undo()
    assert verify_project_sql_emission(artifact, artifact.request).issues == (
        "plan_ast_correspondence",
    )
    parsed = pure.parse_emission_observation(observed.canonical_bytes)
    assert (parsed.status, parsed.detail) == (
        pure.Status.INVALID_RELATION,
        "window cast",
    )
    with pytest.raises(ValueError, match="^window result cast$"):
        probe.decode_public(document)


# Current S06 correction: the PG function signature, not Int/frame/result width.
STRUCTURAL_FUNCTIONS = ("ntile", "nth_value", "lag", "lead")


def structural_call(function, value):
    return f"ntile({value})" if function == "ntile" else f"{function}(id, {value})"


@pytest.mark.parametrize("function", STRUCTURAL_FUNCTIONS)
@pytest.mark.parametrize("value", (2147483648, 9223372036854775807))
def test_independent_verifiers_reject_coherent_faulty_builder_arguments(
    tmp_path, monkeypatch, function, value
):
    from pietto._project import project_sql_emission as emission
    from pietto._project import project_sql_emission_windows as windowing
    from pietto._project import project_sql_emission_verification as verification
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_sql_emission_contract import (
        prepare_project_sql_emission,
    )
    from pietto._project.project_result_output import prepare_output

    item = probe.parameterized_fixture(
        "postgres", select_body(structural_call(function, value)), protocol=False
    )
    encoded = item["contract"].encode()
    checked, refused = probe.build_case(tmp_path, item["source"], encoded)
    assert checked.verified and refused.artifact is None
    request = prepare_project_sql_emission(checked, encoded)
    assert verification.prepared_current(request)
    # Simulate one coherently faulty constructor, without granting its output
    # verification authority. Native SQL, event ranges and argument facts are
    # rebuilt together, so a token-length/reference mismatch is not the oracle.
    with monkeypatch.context() as patch:
        patch.setattr(windowing, "I32_MAX", value)
        realization = emission.realize_rows(request)
        query = realization.query
        assert type(query) is emission.SQLRowQuery
        rendered = emission.render_row_sql(query)
        original, generated = emission.build_row_requirements(request, query)
        artifact = emission.EmissionArtifact(
            request,
            query,
            rendered,
            original,
            generated,
            request.plan.fixed_envelope.values,
            tuple(p.use for p in emission.row_parameter_leaves(query)),
        )
        assert not verification.verify_project_sql_emission(artifact, request).verified
    with pytest.raises(ValueError):
        prepare_output(artifact)
    assert (
        portable.export_emission_observation(artifact, request).status
        is portable.ObservationStatus.UNVERIFIED
    )
    # Test data export deliberately bypasses the public exporter refusal. The
    # pure consumer receives only bytes, and independently names the range defect.
    data = portable._Export(artifact, request).run()
    result = pure.parse_emission_observation(data)
    assert result.status is pure.Status.INVALID_RELATION
    assert result.detail == "postgres window structural argument range"
    document = json.loads(data)
    role = (
        "bucket"
        if function == "ntile"
        else "position"
        if function == "nth_value"
        else "offset"
    )
    for record in document["records"]:
        if record["ref"][0] == "window_argument" and record["fields"]["role"] == role:
            record["fields"]["role"] = "default"
    result = pure.parse_emission_observation(json.dumps(document))
    assert result.status is pure.Status.INVALID_RELATION
    assert result.detail == "postgres window structural argument roles"


@pytest.mark.parametrize("legacy_cast", (False, True))
def test_independent_readers_reject_decimal_sum_window_artifacts(
    tmp_path, monkeypatch, legacy_cast
):
    from pietto._project import project_sql_emission as emission
    from pietto._project import project_sql_emission_windows as windowing
    from pietto._project import project_sql_emission_verification as verification
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project.project_sql_emission_contract import (
        prepare_project_sql_emission,
    )

    item = probe.parameterized_fixture(
        "postgres", select_body("sum(money)"), protocol=False
    )
    encoded = item["contract"].encode()
    checked, refused = probe.build_case(tmp_path, item["source"], encoded)
    assert checked.verified and refused.artifact is None
    assert [(b.code, b.detail) for b in refused.blockers] == [
        ("PIE-B1004", "decimal_aggregate_range_proof_missing")
    ]
    request = prepare_project_sql_emission(checked, encoded)
    # Bypass only construction admission, rebuilding SQL and all occurrence
    # evidence together. Also exercise the old Int result-cast spelling.
    with monkeypatch.context() as patch:
        patch.setattr(windowing, "aggregate_argument_problem", lambda *args: None)
        if legacy_cast:
            patch.setattr(
                windowing, "aggregate_casts", lambda *args: (None, "pg_catalog.int8")
            )
        realization = emission.realize_rows(request)
        query = realization.query
        assert type(query) is emission.SQLRowQuery
        rendered = emission.render_row_sql(query)
        original, generated = emission.build_row_requirements(request, query)
        artifact = emission.EmissionArtifact(
            request,
            query,
            rendered,
            original,
            generated,
            request.plan.fixed_envelope.values,
            tuple(p.use for p in emission.row_parameter_leaves(query)),
        )
    verdict = verification.verify_project_sql_emission(artifact, request)
    assert not verdict.verified
    assert "plan_ast_correspondence" in verdict.issues
    assert (
        portable.export_emission_observation(artifact, request).status
        is portable.ObservationStatus.UNVERIFIED
    )
    data = portable._Export(artifact, request).run()
    result = pure.parse_emission_observation(data)
    assert result.status is pure.Status.INVALID_RELATION
    assert result.detail == "window aggregate"
