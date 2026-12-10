"""Closed project-SQL witnesses for the adopted scalar expression surface."""

import json
from dataclasses import replace

import _pietto_results_product as temporal_probe
import _pietto_sql_emission as probe
import _pietto_sql_emission_portable as portable
import _pietto_sql_emission_pure_boundary as pure
import _pietto_sql_nullsafe_cells as nullsafe
import pytest
from _pietto_sql_emission import graft

from pietto._project import project_sql_emission_parameters as parameters
from pietto._project import project_sql_emission_rows as rows
from pietto._project.project_sql_emission import (
    emit_project_sql,
    serialize_project_sql_emission,
)
from pietto._project.project_sql_emission_ast import RowValueColumn, SQLRowQuery
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
)

TARGETS = ("postgres", "mysql")


def emit(tmp_path, target, body, policy="preserve_literals", *, imported=None):
    """Run one ordinary selected relation through the installed project path;
    ``imported`` moves the source beside it into module `a.pietto`."""
    item = probe.parameterized_fixture(
        target, body, policy, protocol=policy == "bind_safe_literals"
    )
    source: str | dict[str, str] = item["source"]
    if imported is not None:
        source = {
            "a.pietto": item["source"].removesuffix(body) + imported,
            "main.pietto": body,
        }
        contract = json.loads(item["contract"])
        contract["sources"][0]["selector"]["module"] = "a.pietto"
        item["contract"] = probe.encoded(contract).decode()
    return probe.compile_case(tmp_path, source, item["contract"], policy)


# PostgreSQL project SQL also joins Text; MySQL project SQL refuses `concat`
# (test_mysql_project_sql_refuses_concat).
POSTGRES_TEXT_GROWTH_BODY = """table result:
    from rows
    let joined = concat(text, "雪é", text)
    select:
        growing = replace(text, text, text)
        reverse_coalesced = coalesce("x", text)
        joined
        nulled = concat(text, None)
"""


@pytest.mark.parametrize(
    ("body", "location"),
    (
        # At the first refused statement part: the let, before `nulled`.
        (POSTGRES_TEXT_GROWTH_BODY, (10, 5)),
        (
            'table result:\n    from rows\n    where concat(text, "-") == "x"\n'
            "    select:\n        id\n",
            (10, 5),
        ),
        # At the select item whose inlined def body calls it.
        (
            'def tag(x: Text) -> Text: return concat(x, "-")\n'
            "table result:\n    from rows\n    select:\n        tagged = tag(text)\n",
            (12, 9),
        ),
    ),
    ids=("let_and_select", "where", "def_body"),
)
def test_mysql_project_sql_refuses_concat(tmp_path, body, location):
    """MySQL types a CONCAT from its arguments' storage lengths and counts a
    literal's UTF-8 bytes, not from the declared widths, so MySQL project SQL
    refuses `concat`, as it refuses `round` and `date_trunc`; single-file
    MySQL SQL renders CONCAT."""
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "BLOCKED" and document["diagnostics"] == []
    assert [
        (
            b["code"],
            b["subject"]["detail"],
            b["location"]["line"],
            b["location"]["column"],
        )
        for b in document["blockers"]
    ] == [("PIE-B1003", "scalar_call_signature_not_admitted", *location)]


ADD_MONTHS_BODY = """    from rows
    select:
        later = add_months(d, 1)
        moved = add_months(d2, id)
        stamped = add_months(date_of(ts), -1)
"""


def test_mysql_project_sql_refuses_add_months(tmp_path, monkeypatch):
    """MySQL project SQL refuses `add_months` until a run of its own SQL
    admits it (D77.07); single-file MySQL SQL renders DATE_ADD."""
    # shortcut: the world builder compiles through build_case; swap in its public twin until the helper's internal route goes.
    monkeypatch.setattr(probe, "build_case", probe.compile_case)
    _, dated = probe.temporal_case(tmp_path, "mysql", ADD_MONTHS_BODY)
    assert public_blockers(dated) == [
        ("PIE-B1003", "scalar_call_signature_not_admitted", line, 9)
        for line in (12, 13, 14)
    ]


# MySQL project lpad and now() outside their cells, each (world, policy,
# body) (_pietto_sql_emission.LPAD_NOW_REFUSALS).
LPAD_NOW_REFUSALS = probe.LPAD_NOW_REFUSALS
# Each MySQL refusal as main reports it: the blocker (by _LPAD_NOW_BLOCKERS
# key), its location (line, column, end line, end column) and its subject
# reference.
LPAD_NOW_REFUSAL_BLOCKERS = {
    "width_257": [("signature", 12, 9, 12, 33, "projection", 1)],
    "width_16384": [("signature", 12, 9, 12, 35, "projection", 1)],
    "width_negative": [("signature", 12, 9, 12, 32, "projection", 1)],
    "width_unary_plus": [("signature", 12, 9, 12, 32, "projection", 1)],
    "width_field": [("signature", 12, 9, 12, 32, "projection", 1)],
    "width_conditional": [("signature", 12, 9, 12, 48, "projection", 1)],
    "width_let": [("signature", 13, 9, 13, 31, "projection", 1)],
    "width_def_300": [("signature", 13, 9, 13, 28, "projection", 1)],
    "text_let_computed": [("signature", 13, 9, 13, 28, "projection", 1)],
    "text_let_literal": [("signature", 13, 9, 13, 28, "projection", 1)],
    "text_alias_of_computed": [("signature", 14, 9, 14, 28, "projection", 1)],
    "text_conditional": [("signature", 12, 9, 12, 50, "projection", 1)],
    "text_coalesce": [("signature", 12, 9, 12, 46, "projection", 1)],
    "text_capture_read": [("signature", 19, 9, 19, 47, "projection", 2)],
    "lpad_in_let": [("signature", 10, 5, 10, 31, "let_value", 0)],
    "grouped_lpad": [("aggregate", 13, 13, 13, 31, "projection", 0)],
    "grouped_now": [("aggregate", 13, 13, 13, 18, "projection", 0)],
    "grouped_having": [("aggregate", 13, 13, 13, 31, "projection", 0)],
    "grouped_without_aggregate": [
        ("unsuccessful", 8, 1, 13, 31, "selected_plan", 0),
        ("unavailable", 8, 1, 13, 31, "selected_plan", 0),
        ("group", 10, 5, 10, 18, "selected_plan", 0),
    ],
    "lpad_where": [("signature", 10, 5, 10, 40, "filter", 0)],
    "now_where": [("signature", 10, 5, 10, 42, "filter", 0)],
    "order_other": [("signature", 12, 9, 12, 31, "projection", 1)],
    "order_names_the_item": [("order", 13, 5, 13, 15, "selected_plan", 0)],
    "limit_only": [("signature", 12, 9, 12, 31, "projection", 1)],
    "limit_only_now": [("signature", 12, 9, 12, 18, "projection", 1)],
    "distinct": [
        ("signature", 12, 9, 12, 31, "projection", 1),
        ("signature", 13, 9, 13, 18, "projection", 2),
    ],
    "join_inner": [
        ("signature", 14, 9, 14, 36, "projection", 1),
        ("signature", 15, 9, 15, 18, "projection", 2),
    ],
    "join_left": [("signature", 14, 9, 14, 36, "projection", 1)],
    "upstream_cell": [("signature", 12, 9, 12, 31, "projection", 1)],
    "union_operands": [("signature", 12, 9, 12, 31, "projection", 1)],
    "capture_body_lpad": [("signature", 16, 13, 16, 36, "projection", 1)],
    "upstream_named": [
        ("signature", 18, 9, 18, 31, "projection", 3),
        ("signature", 19, 9, 19, 18, "projection", 4),
    ],
    "relation_let_from": [("signature", 17, 9, 17, 31, "projection", 3)],
    "union_input": [("signature", 27, 9, 27, 31, "projection", 5)],
    "nested_lpad": [("signature", 12, 9, 12, 45, "projection", 1)],
    "lower_of_lpad": [("signature", 12, 9, 12, 38, "projection", 1)],
    "concat_of_lpad": [("signature", 12, 9, 12, 44, "projection", 1)],
    "len_of_lpad": [("signature", 12, 9, 12, 36, "projection", 1)],
    "compare_in_select": [("signature", 12, 9, 12, 38, "projection", 1)],
    "now_compare": [("signature", 12, 9, 12, 26, "projection", 1)],
    "hour_of_now": [("signature", 13, 9, 13, 24, "projection", 1)],
    "minute_of_now": [("signature", 13, 9, 13, 26, "projection", 1)],
    "date_of_conditional_now": [("signature", 13, 9, 13, 45, "projection", 1)],
    "date_of_coalesce_now": [("signature", 13, 9, 13, 42, "projection", 1)],
    # Rule two (D77.37): a cell's statement refused for another form reports
    # main's whole list, the cells' PIE-B1003 included (main `d068b0cb`).
    "cells_beside_concat": [
        ("signature", 12, 9, 12, 31, "projection", 1),
        ("signature", 13, 9, 13, 18, "projection", 2),
        ("signature", 14, 9, 14, 30, "projection", 3),
    ],
    "mixed_multi": [
        ("signature", 19, 9, 19, 38, "projection", 2),
        ("signature", 20, 9, 20, 47, "projection", 3),
        ("signature", 21, 9, 21, 18, "projection", 4),
        ("signature", 22, 9, 22, 41, "projection", 5),
    ],
    "qualify_lpad_field": [("signature", 12, 9, 12, 31, "projection", 1)],
    "qualify_lpad_literal_bind_safe": [("signature", 12, 9, 12, 31, "projection", 1)],
    "qualify_now": [("signature", 12, 9, 12, 18, "projection", 1)],
    "qualify_date_of_now": [("signature", 12, 9, 12, 27, "projection", 1)],
    "qualify_where_nullable": [("signature", 13, 9, 13, 31, "projection", 1)],
    "qualify_selected_window": [("signature", 13, 9, 13, 18, "projection", 1)],
    "exists_where": [
        ("signature", 20, 9, 20, 32, "projection", 2),
        ("signature", 21, 9, 21, 18, "projection", 3),
    ],
    "scalar_where": [("signature", 21, 9, 21, 32, "projection", 3)],
    "in_where": [("signature", 18, 9, 18, 32, "projection", 2)],
    "any_where": [("signature", 14, 9, 14, 32, "projection", 1)],
    "exists_select": [("signature", 20, 9, 20, 32, "projection", 3)],
    "in_select": [("signature", 18, 9, 18, 32, "projection", 3)],
    "any_select": [("signature", 14, 9, 14, 32, "projection", 2)],
    "scalar_read_without_capture": [("signature", 19, 9, 19, 32, "projection", 3)],
    "capture_beside_where": [("signature", 22, 9, 22, 32, "projection", 4)],
    "capture_beside_row_let": [("signature", 22, 9, 22, 28, "projection", 4)],
    "capture_read_inside_an_item": [("signature", 21, 9, 21, 32, "projection", 4)],
    "capture_reads_no_captured_field": [
        ("signature", 20, 9, 20, 32, "projection", 4),
        ("signature", 21, 9, 21, 19, "projection", 5),
    ],
    "capture_reads_an_upstream": [
        ("signature", 27, 9, 27, 32, "projection", 6),
        ("signature", 28, 9, 28, 19, "projection", 7),
    ],
    "capture_reads_a_relation_let": [("signature", 26, 9, 26, 32, "projection", 6)],
    "capture_reads_an_upstream_window": [("signature", 27, 9, 27, 32, "projection", 5)],
    "capture_reads_an_upstream_qualify": [
        ("signature", 27, 9, 27, 32, "projection", 5),
        ("signature", 28, 9, 28, 19, "projection", 6),
    ],
    "capture_reads_an_upstream_distinct": [
        ("signature", 26, 9, 26, 32, "projection", 5),
    ],
    "capture_reads_an_upstream_limit": [("signature", 28, 9, 28, 32, "projection", 5)],
    "capture_body_order_limit": [
        ("correlated", 21, 13, 21, 33, "expression_block_use", 0)
    ],
    "capture_body_limit_only": [
        ("correlated", 20, 13, 20, 33, "expression_block_use", 0)
    ],
    "header_parameter_in_where": [("signature", 13, 9, 13, 31, "projection", 1)],
    "header_parameter_in_where_now": [("signature", 13, 9, 13, 18, "projection", 1)],
    "header_parameter_unread": [("signature", 12, 9, 12, 31, "projection", 1)],
    "bind_safe_where": [("signature", 13, 9, 13, 31, "projection", 1)],
    "bind_safe_select_literal": [("signature", 12, 9, 12, 31, "projection", 1)],
    "bind_safe_context": [
        ("signature", 15, 9, 15, 28, "projection", 1),
        ("signature", 16, 9, 16, 29, "projection", 2),
        ("signature", 18, 9, 18, 19, "projection", 4),
        ("signature", 19, 9, 19, 27, "projection", 5),
    ],
    "bind_safe_capture_context": [
        ("signature", 20, 9, 20, 32, "projection", 4),
        ("signature", 21, 9, 21, 19, "projection", 5),
        ("signature", 22, 9, 22, 27, "projection", 6),
    ],
    "having_ungrouped": [
        ("unsuccessful", 8, 1, 14, 15, "selected_plan", 0),
        ("unavailable", 8, 1, 14, 15, "selected_plan", 0),
        ("satisfying", 13, 5, 14, 15, "selected_plan", 0),
    ],
    "global_aggregate": [
        ("unsuccessful", 8, 1, 13, 18, "selected_plan", 0),
        ("unavailable", 8, 1, 13, 18, "selected_plan", 0),
    ],
    "global_aggregate_window": [
        ("unsuccessful", 8, 1, 13, 31, "selected_plan", 0),
        ("unavailable", 8, 1, 13, 31, "selected_plan", 0),
    ],
    "grouped_window": [
        ("unsuccessful", 8, 1, 14, 31, "selected_plan", 0),
        ("unavailable", 8, 1, 14, 31, "selected_plan", 0),
        ("group", 10, 5, 10, 18, "selected_plan", 0),
    ],
}
# The PostgreSQL refusals of the same bodies (every other one is VERIFIED).
LPAD_NOW_REFUSAL_POSTGRES = {
    "width_field": [("PIE-B1002", "lpad_width_outside_physical_range")],
    "grouped_without_aggregate": [
        ("PIE-B1003", "semantic_result_unsuccessful"),
        ("PIE-B1003", "active_output_unavailable"),
        ("PIE-B1003", "group"),
    ],
    "order_names_the_item": [("PIE-B1003", "order")],
    "mixed_multi": [("PIE-B1008", "fixed_value_or_parameter_correspondence")],
    "having_ungrouped": [
        ("PIE-B1003", "semantic_result_unsuccessful"),
        ("PIE-B1003", "active_output_unavailable"),
        ("PIE-B1003", "satisfying"),
    ],
    "global_aggregate": [
        ("PIE-B1003", "semantic_result_unsuccessful"),
        ("PIE-B1003", "active_output_unavailable"),
    ],
    "global_aggregate_window": [
        ("PIE-B1003", "semantic_result_unsuccessful"),
        ("PIE-B1003", "active_output_unavailable"),
    ],
    "grouped_window": [
        ("PIE-B1003", "semantic_result_unsuccessful"),
        ("PIE-B1003", "active_output_unavailable"),
        ("PIE-B1003", "group"),
    ],
}
# Diagnostics both families report at check (code, line, column).
LPAD_NOW_REFUSAL_DIAGNOSTICS = {
    "grouped_without_aggregate": [("PIE-S2319", 13, 13)],
    "having_ungrouped": [("PIE-S2323", 13, 5)],
    "global_aggregate": [("PIE-S2312", 11, 13)],
    "global_aggregate_window": [("PIE-S2312", 11, 13)],
    "grouped_window": [("PIE-S2319", 14, 13)],
}
_KEEP = (
    "Keep this declaration in check/plan or select an artifact using the "
    "forms reviewed for the requested target. Do not relabel the target or "
    "source carrier to bypass this refusal."
)
_RERUN = (
    "Run check --project and resolve the declaration diagnostics or missing "
    "planning prerequisite, then emit again. Keep a still-unsupported "
    "declaration in check/plan rather than fabricating plan evidence."
)
# Each PIE-B1003 blocker's detail, reason and suggestion.
_LPAD_NOW_BLOCKERS = {
    "signature": (
        "scalar_call_signature_not_admitted",
        "UNSUPPORTED_RULE",
        "Use an already supported scalar form with its reviewed operand "
        "carriers, or keep this expression in check/plan. Do not use a cast or "
        "a different contract to force emission.",
    ),
    "aggregate": (
        "aggregate_composition_not_admitted_on_target",
        "UNSUPPORTED_RULE",
        _KEEP,
    ),
    "correlated": (
        "mysql_correlated_order_or_limit_read_not_admitted",
        "UNSUPPORTED_RULE",
        _KEEP,
    ),
    "order": (
        "order",
        "UNSUPPORTED_RULE",
        "without GROUP BY, a key must be an input field, a restated selected "
        "expression or a selected let name, of a type that orders",
    ),
    "unsuccessful": ("semantic_result_unsuccessful", "UNSUPPORTED_RULE", _RERUN),
    "unavailable": ("active_output_unavailable", "UNSUPPORTED_RULE", _RERUN),
    "group": ("group", "UNSUPPORTED_RULE", _RERUN),
    "satisfying": ("satisfying", "UNSUPPORTED_RULE", _RERUN),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("name", LPAD_NOW_REFUSALS)
def test_mysql_project_lpad_and_now_outside_their_cells_stay_refused(
    tmp_path, monkeypatch, name, target
):
    """Every other MySQL project `lpad` and `now()` keeps main's refusal,
    object for object, and so does a query that holds a cell beside another
    refused form (rule two, D77.37). PostgreSQL keeps main's outcome."""
    world, policy, body = LPAD_NOW_REFUSALS[name]
    monkeypatch.setattr(probe, "build_case", probe.compile_case)
    _, data = probe.lpad_now_world(tmp_path, world, target, body, policy)
    document = json.loads(data)
    assert [
        (item["code"], item["location"]["line"], item["location"]["column"])
        for item in document["diagnostics"]
    ] == LPAD_NOW_REFUSAL_DIAGNOSTICS.get(name, [])
    if name in LPAD_NOW_REFUSAL_DIAGNOSTICS:
        # The public route stops at the semantic error: no emission, no blocker.
        assert (document["status"], document["blockers"]) == ("BLOCKED", [])
        return
    if target == "postgres":
        expected = LPAD_NOW_REFUSAL_POSTGRES.get(name, [])
        assert document["status"] == ("BLOCKED" if expected else "VERIFIED")
        assert [
            (item["code"], item["subject"]["detail"])
            for item in document.get("blockers", [])
        ] == expected
        return
    assert document["status"] == "BLOCKED" and "sql" not in document
    assert document["blockers"] == [
        {
            "code": "PIE-B1003",
            "location": {
                "column": column,
                "end_column": end_column,
                "end_line": end_line,
                "line": line,
                "path": "main.pietto",
            },
            "reason": _LPAD_NOW_BLOCKERS[key][1],
            "related": [],
            "subject": {
                "detail": _LPAD_NOW_BLOCKERS[key][0],
                "reference": {"kind": kind, "position": at},
            },
            "suggestion": _LPAD_NOW_BLOCKERS[key][2],
        }
        for key, line, column, end_line, end_column, kind, at in (
            LPAD_NOW_REFUSAL_BLOCKERS[name]
        )
    ]


def public_blockers(data):
    document = probe.decode_public(data)
    return [
        (
            item["code"],
            item["subject"]["detail"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in document["blockers"]
    ]


# Phase77 S15: MySQL `Int %` and `Float %` in their cell (template T15-1).


# Phase77 R08: MySQL `Int /` in its cell (template T08-1).


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


def row_query(artifact):
    query = artifact.ast
    assert isinstance(query, SQLRowQuery)
    return query


def emit_forge(tmp_path, target, body, policy="preserve_literals", *, imported=None):
    """Run one ordinary selected relation through the installed project path;
    ``imported`` moves the source beside it into module `a.pietto`."""
    item = probe.parameterized_fixture(
        target, body, policy, protocol=policy == "bind_safe_literals"
    )
    source: str | dict[str, str] = item["source"]
    if imported is not None:
        source = {
            "a.pietto": item["source"].removesuffix(body) + imported,
            "main.pietto": body,
        }
        contract = json.loads(item["contract"])
        contract["sources"][0]["selector"]["module"] = "a.pietto"
        item["contract"] = probe.encoded(contract).decode()
    return probe.build_case(tmp_path, source, item["contract"], policy)


def emit_temporal(directory, target, body):
    """One body over the published temporal source, with exact identifier case."""
    source = temporal_probe.temporal_source(target).split("table result:", 1)[0]
    checked = temporal_probe.build_neutral(directory, {"main.pietto": source + body})
    contract = json.loads(temporal_probe.temporal_input(target))
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    return emit_project_sql(checked, json.dumps(contract).encode())


# MySQL refuses a Float option that reads a row beside a value that reads one
# (an `==` of two row reads), so the Float membership lists a constant.
Q1_BODY = """table result:
    from rows
    let lowered = lower(text)
    let uppered = upper(text)
    let trimmed = trim(text)
    let sized = len(text)
    let piece = substr(text, 1, 2)
    let replaced = replace(text, text, text)
    let contained = contains(text, text)
    let prefixed = starts_with(text, text)
    let suffixed = ends_with(text, text)
    let selected = id in (id, id)
    let text_membership = text in (text)
    let decimal_membership = money in (money)
    let float_membership = ratio in (-0.0)
    let empty_selected = flag in ()
    let empty_excluded = flag not in ()
    let unknown_excluded = flag not in (flag)
    let fallback = coalesce(nullif(text, text), text)
    let null_fallback = coalesce(None, text)
    let null_checked = nullif(text, None)
    let nullable_membership = id in (id, None)
    let branch = text if flag else text
    let negated = not flag
    let widened = Float(id)
    let magnitude = abs(money)
    let direction = sign(money)
    let ranged = id <= id <= id
    let matched = text like text
    let unmatched = text not like text
    select:
        lowered
        uppered
        trimmed
        sized
        piece
        replaced
        contained
        prefixed
        suffixed
        selected
        text_membership
        decimal_membership
        float_membership
        empty_selected
        empty_excluded
        unknown_excluded
        fallback
        null_fallback
        null_checked
        nullable_membership
        branch
        negated
        widened
        magnitude
        direction
        ranged
        matched
        unmatched
"""


@pytest.mark.parametrize("target", TARGETS)
def test_q1_scalar_surface_is_verified_through_both_project_targets(tmp_path, target):
    checked, outcome = emit_forge(tmp_path, target, Q1_BODY)
    assert checked.verified
    assert outcome.status == "VERIFIED"
    artifact = outcome.artifact
    assert artifact is not None
    assert verify_project_sql_emission(artifact, artifact.request).verified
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

    document = probe.decode_public(serialize_project_sql_emission(outcome))
    labels = [column["label"] for column in document["columns"]]
    assert labels == [
        "lowered",
        "uppered",
        "trimmed",
        "sized",
        "piece",
        "replaced",
        "contained",
        "prefixed",
        "suffixed",
        "selected",
        "text_membership",
        "decimal_membership",
        "float_membership",
        "empty_selected",
        "empty_excluded",
        "unknown_excluded",
        "fallback",
        "null_fallback",
        "null_checked",
        "nullable_membership",
        "branch",
        "negated",
        "widened",
        "magnitude",
        "direction",
        "ranged",
        "matched",
        "unmatched",
    ]
    logical = {column["label"]: column for column in document["columns"]}
    assert logical["widened"]["logical_type"]["name"] == "Float"
    assert logical["magnitude"]["logical_type"]["name"] == "Decimal"
    assert logical["direction"]["logical_type"]["name"] == "Int"
    for label in (
        "contained",
        "prefixed",
        "suffixed",
        "selected",
        "text_membership",
        "decimal_membership",
        "float_membership",
        "empty_selected",
        "empty_excluded",
        "unknown_excluded",
        "nullable_membership",
        "negated",
        "ranged",
        "matched",
        "unmatched",
    ):
        assert logical[label]["logical_type"]["name"] == "Bool"

    # Empty membership has its adopted constant truth value even for nullable
    # lhs; ordinary NOT IN and NOT retain the three-valued Bool carrier.
    assert logical["empty_selected"]["nullable"] is False
    assert logical["empty_excluded"]["nullable"] is False
    assert logical["unknown_excluded"]["nullable"] is not False
    assert logical["nullable_membership"]["nullable"] is not False
    assert logical["negated"]["nullable"] is not False
    sql = document["sql"]
    assert "CASE WHEN " in sql and " ESCAPE '!'" in sql
    assert " IS TRUE" not in sql and " IS FALSE" not in sql
    assert "TRUE" in sql and "NOT IN" in sql and "NOT " in sql
    if target == "postgres":
        assert "CAST(length(" in sql
        assert sql.count(" AS pg_catalog.int4)") == 2
    else:
        assert "CAST(CHAR_LENGTH(" in sql

    values = [
        column.value
        for body in row_query(artifact).bodies
        for column in body.columns
        if type(column) is RowValueColumn and type(column.value) is rows.SQLOperation
    ]
    branch = next(value for value in values if value.kind == "conditional")
    empty_selected = next(
        value
        for value in values
        if value.kind == "membership"
        and not value.original.expression.negated
        and len(value.operands) == 1
    )
    selected = next(
        value
        for value in values
        if value.kind == "membership"
        and not value.original.expression.negated
        and len(value.operands) == 3
        and not any(type(operand) is parameters.SQLNull for operand in value.operands)
    )
    lowered = next(
        value
        for value in values
        if value.kind == "scalar_call" and value.original.callee_symbol.name == "lower"
    )
    assert branch.original.expression is not None and len(branch.operands) == 3
    assert type(empty_selected.operands[0]) is rows.SQLStageReference
    assert len(selected.operands) == 3
    assert (
        len(
            [
                value
                for value in values
                if any(
                    type(operand) is parameters.SQLNull for operand in value.operands
                )
            ]
        )
        == 3
    )
    assert lowered.original.callee_symbol.name == "lower"
    assert "CAST(NULL" not in sql


_NOW_SQL = "(statement_timestamp() AT TIME ZONE 'UTC')"


@pytest.mark.parametrize("target", TARGETS)
def test_now_is_one_utc_statement_snapshot_evaluated_at_execution(tmp_path, target):
    """Project PostgreSQL emits `now()` as the statement's UTC start, a
    never-None microsecond Timestamp, in SELECT items and WHERE; the compiled
    bundle and the live template keep the expression, never a value. A MySQL
    project refuses it in a WHERE, outside its candidate cells."""
    outcome = emit_temporal(
        tmp_path / target,
        target,
        """table result:
    from rows
    where stamp <= now()
    select:
        stamp
        seen = now()
        day = date_of(now())
""",
    )

    if target == "mysql":
        assert outcome.status == "BLOCKED" and outcome.artifact is None
        assert [
            (blocker["code"], blocker["subject"]["detail"])
            for blocker in probe.decode_public(serialize_project_sql_emission(outcome))[
                "blockers"
            ]
        ] == [("PIE-B1003", "scalar_call_signature_not_admitted")]
        return
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    artifact = outcome.artifact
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
    sql = artifact.rendered.sql.decode()
    assert sql.count(_NOW_SQL) == 3
    assert f'WHERE ("s0"."stamp" <= {_NOW_SQL})' in sql
    assert f'{_NOW_SQL} AS "seen", CAST({_NOW_SQL} AS date) AS "day"' in sql
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    columns = {column["label"]: column for column in document["columns"]}
    assert (columns["seen"]["logical_type"]["name"], columns["seen"]["nullable"]) == (
        "Timestamp",
        False,
    )

    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import prepare_live_template

    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, ()).request.family == "postgres"
    template = prepare_live_template(artifact)
    assert template.artifact.rendered.sql.decode() == sql
    assert template.slots == ()


@pytest.mark.parametrize("target", TARGETS)
def test_a_mysql_timestamp_nullif_casts_its_text_back_to_datetime6(tmp_path, target):
    """MySQL types a NULLIF of DATETIME(6) values as VARCHAR, and reads it as a
    number rounded to the second where a DATETIME is needed (`hour`, a
    comparison with a field); its text is exact, so a MySQL project casts that
    back to the DATETIME(6) the realization claims. A UUID NULLIF already has
    the BINARY(16) protocol type."""
    outcome = emit_temporal(
        tmp_path / target,
        target,
        """table result:
    from rows
    select:
        kept = nullif(stamp, optional_stamp)
        hour_part = hour(nullif(stamp, optional_stamp))
        key = nullif(identifier, optional_identifier)
""",
    )

    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    artifact = outcome.artifact
    assert verify_project_sql_emission(artifact, artifact.request).verified
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    assert document["columns"][0]["representation"]["storage"]["kind"] == (
        "pg_timestamp" if target == "postgres" else "my_datetime"
    )
    sql = artifact.rendered.sql
    if target == "postgres":
        assert b"CAST(CAST(" not in sql and sql.count(b"NULLIF(") == 3
        return
    plain = b"NULLIF(`s0`.`stamp`, `s0`.`optional_stamp`)"
    cast = b"CAST(CAST(" + plain + b" AS CHAR) AS DATETIME(6))"
    assert sql.count(cast) == 2 and sql.count(b"NULLIF(") == 3
    assert b"NULLIF(`s0`.`identifier`, `s0`.`optional_identifier`) AS `key`" in sql
    changed = replace(
        artifact, rendered=replace(artifact.rendered, sql=sql.replace(cast, plain))
    )
    assert verify_project_sql_emission(changed, artifact.request).verified is False


@pytest.mark.parametrize("mutation", ("operands", "callee", "rendered_sql"))
@pytest.mark.parametrize(
    ("target", "callee"),
    (("postgres", "lower"), ("mysql", "lower"), ("postgres", "concat")),
)
def test_q1_scalar_ast_and_bytes_tampering_are_rejected(
    tmp_path, target, mutation, callee
):
    body = Q1_BODY if callee == "lower" else POSTGRES_TEXT_GROWTH_BODY
    _, outcome = emit_forge(tmp_path, target, body)
    artifact = outcome.artifact
    assert artifact is not None
    body_index, lower = next(
        (index, column)
        for index, body in enumerate(row_query(artifact).bodies)
        for column in body.columns
        if type(column) is RowValueColumn
        and type(column.value) is rows.SQLOperation
        and column.value.kind == "scalar_call"
        and column.value.original.callee_symbol.name == callee
    )
    query = row_query(artifact)
    body = query.bodies[body_index]
    if mutation == "operands":
        changed_value = graft(lower.value, operands=())
        changed = replace(
            artifact,
            ast=replace(
                query,
                bodies=tuple(
                    replace(
                        body,
                        columns=tuple(
                            replace(column, value=changed_value)
                            if column is lower
                            else column
                            for column in body.columns
                        ),
                    )
                    if index == body_index
                    else current
                    for index, current in enumerate(query.bodies)
                ),
            ),
        )
    elif mutation == "callee":
        changed_expression = graft(
            lower.value.original,
            callee_symbol=graft(lower.value.original.callee_symbol, name="upper"),
        )
        changed_value = graft(lower.value, original=changed_expression)
        changed = replace(
            artifact,
            ast=replace(
                query,
                bodies=tuple(
                    replace(
                        body,
                        columns=tuple(
                            replace(column, value=changed_value)
                            if column is lower
                            else column
                            for column in body.columns
                        ),
                    )
                    if index == body_index
                    else current
                    for index, current in enumerate(query.bodies)
                ),
            ),
        )
    else:
        sql = artifact.rendered.sql
        before, after = {
            ("lower", "postgres"): (b"lower(", b"upper("),
            ("lower", "mysql"): (b"LOWER(", b"UPPER("),
            ("concat", "postgres"): (b" || ", b", "),
        }[callee, target]
        changed_sql = sql.replace(before, after, 1)
        assert changed_sql != sql
        changed = replace(
            artifact,
            rendered=replace(
                artifact.rendered,
                sql=changed_sql,
            ),
        )
    verified = verify_project_sql_emission(changed, artifact.request).verified
    assert verified is False


# The preregistered native qualification pairs of MySQL project `lpad` and
# `now()` (_pietto_sql_emission.LPAD_NOW_PAIRS); the SQL each body emits below
# is the pair's byte source.
LPAD_NOW_PAIRS = probe.LPAD_NOW_PAIRS


# Each pair's public column nullability, which both halves judge.
LPAD_NOW_PAIR_NULLABLE = {
    "s12_lpad_field": [False, False, False, False],
    "s12_lpad_nullable": [False, True, True],
    "s12_lpad_literal": [False, False, False, False],
    "s12_lpad_256": [False, False, True],
    "s12_now": [False, False, False, False, False],
    "s12_context": [False, False, False, False, True, False, False],
    "s12_capture_context": [False, True, True, False, False],
}


LPAD_NOW_PAIR_SQL = {
    ("s12_lpad_field", "postgres"): (
        'SELECT "s0"."order.id" AS "id", (CASE WHEN length("s0"."text `""é") >= CAST(5 AS pg_catalog.int8) THEN "s0"."text `""é" ELSE lpad("s0"."text `""é", CAST(CAST(5 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\060\' AS pg_catalog.text) COLLATE "C") END) AS "p5", (CASE WHEN length("s0"."text `""é") >= CAST(7 AS pg_catalog.int8) THEN "s0"."text `""é" ELSE lpad("s0"."text `""é", CAST(CAST(7 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\351\\233\\252\' AS pg_catalog.text) COLLATE "C") END) AS "p7", (CASE WHEN length("s0"."text `""é") >= CAST(0 AS pg_catalog.int8) THEN "s0"."text `""é" ELSE lpad("s0"."text `""é", CAST(CAST(0 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\170\' AS pg_catalog.text) COLLATE "C") END) AS "p0" FROM "public"."phase66 source é" AS "s0"'
    ),
    ("s12_lpad_field", "mysql"): (
        'SELECT `s0`.`order.id` AS `id`, CASE WHEN CHAR_LENGTH(`s0`.`text ``"é`) >= CAST(5 AS SIGNED) THEN `s0`.`text ``"é` ELSE LPAD(`s0`.`text ``"é`, CAST(5 AS SIGNED), CAST(X\'30\' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `p5`, CASE WHEN CHAR_LENGTH(`s0`.`text ``"é`) >= CAST(7 AS SIGNED) THEN `s0`.`text ``"é` ELSE LPAD(`s0`.`text ``"é`, CAST(7 AS SIGNED), CAST(X\'e99baa\' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `p7`, CASE WHEN CHAR_LENGTH(`s0`.`text ``"é`) >= CAST(0 AS SIGNED) THEN `s0`.`text ``"é` ELSE LPAD(`s0`.`text ``"é`, CAST(0 AS SIGNED), CAST(X\'78\' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `p0` FROM `phase66`.`phase66 source é` AS `s0`'
    ),
    ("s12_lpad_nullable", "postgres"): (
        'SELECT "s0"."order.id" AS "id", (CASE WHEN length("s0"."ntext") >= CAST(5 AS pg_catalog.int8) THEN "s0"."ntext" ELSE lpad("s0"."ntext", CAST(CAST(5 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\060\' AS pg_catalog.text) COLLATE "C") END) AS "n5", (CASE WHEN length("s0"."ntext") >= CAST(9 AS pg_catalog.int8) THEN "s0"."ntext" ELSE lpad("s0"."ntext", CAST(CAST(9 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\040\' AS pg_catalog.text) COLLATE "C") END) AS "n9" FROM "public"."phase66 source é" AS "s0"'
    ),
    ("s12_lpad_nullable", "mysql"): (
        "SELECT `s0`.`order.id` AS `id`, CASE WHEN CHAR_LENGTH(`s0`.`ntext`) >= CAST(5 AS SIGNED) THEN `s0`.`ntext` ELSE LPAD(`s0`.`ntext`, CAST(5 AS SIGNED), CAST(X'30' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `n5`, CASE WHEN CHAR_LENGTH(`s0`.`ntext`) >= CAST(9 AS SIGNED) THEN `s0`.`ntext` ELSE LPAD(`s0`.`ntext`, CAST(9 AS SIGNED), CAST(X'20' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `n9` FROM `phase66`.`phase66 source é` AS `s0`"
    ),
    ("s12_lpad_literal", "postgres"): (
        'SELECT "s0"."order.id" AS "id", (CASE WHEN length(CAST(E\'\\141\\142\' AS pg_catalog.text) COLLATE "C") >= CAST(5 AS pg_catalog.int8) THEN CAST(E\'\\141\\142\' AS pg_catalog.text) COLLATE "C" ELSE lpad(CAST(E\'\\141\\142\' AS pg_catalog.text) COLLATE "C", CAST(CAST(5 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\351\\233\\252\' AS pg_catalog.text) COLLATE "C") END) AS "a", (CASE WHEN length(CAST(E\'\\141\\142\\143\\144\\145\\146\' AS pg_catalog.text) COLLATE "C") >= CAST(3 AS pg_catalog.int8) THEN CAST(E\'\\141\\142\\143\\144\\145\\146\' AS pg_catalog.text) COLLATE "C" ELSE lpad(CAST(E\'\\141\\142\\143\\144\\145\\146\' AS pg_catalog.text) COLLATE "C", CAST(CAST(3 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\060\' AS pg_catalog.text) COLLATE "C") END) AS "b", (CASE WHEN length(CAST(E\'\' AS pg_catalog.text) COLLATE "C") >= CAST(2 AS pg_catalog.int8) THEN CAST(E\'\' AS pg_catalog.text) COLLATE "C" ELSE lpad(CAST(E\'\' AS pg_catalog.text) COLLATE "C", CAST(CAST(2 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\360\\235\\204\\236\' AS pg_catalog.text) COLLATE "C") END) AS "c" FROM "public"."phase66 source é" AS "s0"'
    ),
    ("s12_lpad_literal", "mysql"): (
        "SELECT `s0`.`order.id` AS `id`, CASE WHEN CHAR_LENGTH(CAST(X'6162' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) >= CAST(5 AS SIGNED) THEN CAST(X'6162' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin ELSE LPAD(CAST(X'6162' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin, CAST(5 AS SIGNED), CAST(X'e99baa' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `a`, CASE WHEN CHAR_LENGTH(CAST(X'616263646566' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) >= CAST(3 AS SIGNED) THEN CAST(X'616263646566' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin ELSE LPAD(CAST(X'616263646566' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin, CAST(3 AS SIGNED), CAST(X'30' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `b`, CASE WHEN CHAR_LENGTH(CAST(X'' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) >= CAST(2 AS SIGNED) THEN CAST(X'' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin ELSE LPAD(CAST(X'' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin, CAST(2 AS SIGNED), CAST(X'f09d849e' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `c` FROM `phase66`.`phase66 source é` AS `s0`"
    ),
    ("s12_lpad_256", "postgres"): (
        'SELECT "s0"."order.id" AS "id", (CASE WHEN length("s0"."text `""é") >= CAST(256 AS pg_catalog.int8) THEN "s0"."text `""é" ELSE lpad("s0"."text `""é", CAST(CAST(256 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\360\\235\\204\\236\' AS pg_catalog.text) COLLATE "C") END) AS "w", (CASE WHEN length("s0"."ntext") >= CAST(256 AS pg_catalog.int8) THEN "s0"."ntext" ELSE lpad("s0"."ntext", CAST(CAST(256 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\060\' AS pg_catalog.text) COLLATE "C") END) AS "z" FROM "public"."phase66 source é" AS "s0"'
    ),
    ("s12_lpad_256", "mysql"): (
        "SELECT `s0`.`order.id` AS `id`, CASE WHEN CHAR_LENGTH(`s0`.`text ``\"é`) >= CAST(256 AS SIGNED) THEN `s0`.`text ``\"é` ELSE LPAD(`s0`.`text ``\"é`, CAST(256 AS SIGNED), CAST(X'f09d849e' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `w`, CASE WHEN CHAR_LENGTH(`s0`.`ntext`) >= CAST(256 AS SIGNED) THEN `s0`.`ntext` ELSE LPAD(`s0`.`ntext`, CAST(256 AS SIGNED), CAST(X'30' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `z` FROM `phase66`.`phase66 source é` AS `s0`"
    ),
    ("s12_now", "postgres"): (
        'SELECT "s0"."order.id" AS "id", (statement_timestamp() AT TIME ZONE \'UTC\') AS "t1", (statement_timestamp() AT TIME ZONE \'UTC\') AS "t2", (statement_timestamp() AT TIME ZONE \'UTC\') AS "t3", CAST((statement_timestamp() AT TIME ZONE \'UTC\') AS date) AS "d" FROM "public"."phase66 source é" AS "s0"'
    ),
    ("s12_now", "mysql"): (
        "SELECT `s0`.`order.id` AS `id`, UTC_TIMESTAMP(6) AS `t1`, UTC_TIMESTAMP(6) AS `t2`, UTC_TIMESTAMP(6) AS `t3`, DATE(UTC_TIMESTAMP(6)) AS `d` FROM `phase66`.`phase66 source é` AS `s0`"
    ),
    ("s12_context", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3") AS (SELECT "s0"."order.id" AS "c0", "s0"."text `""é" AS "c1", "s0"."ntext" AS "c2", "s0"."text `""é" AS "c3" FROM "public"."phase66 source é" AS "s0"), "p1" ("c0", "c1", "c2", "c3", "c4") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2", "t1"."c3" AS "c3", "t1"."c3" AS "c4" FROM "p0" AS "t1"), "p2" ("c0", "c1", "c2", "c3", "c4", "c5") AS (SELECT "t2"."c0" AS "c0", "t2"."c1" AS "c1", "t2"."c2" AS "c2", "t2"."c3" AS "c3", "t2"."c4" AS "c4", "t2"."c2" AS "c5" FROM "p1" AS "t2"), "p3" ("c0", "c1", "c2", "c3", "c4", "c5") AS (SELECT "t3"."c0" AS "c0", "t3"."c1" AS "c1", "t3"."c2" AS "c2", "t3"."c3" AS "c3", "t3"."c4" AS "c4", "t3"."c5" AS "c5" FROM "p2" AS "t3" WHERE ("t3"."c0" > CAST(2 AS pg_catalog.int8))), "p4" ("c0", "c1", "c2", "c3", "c4", "c5", "c6") AS (SELECT "t4"."c0" AS "c0", "t4"."c1" AS "c1", "t4"."c2" AS "c2", "t4"."c3" AS "c3", "t4"."c4" AS "c4", "t4"."c5" AS "c5", ROW_NUMBER() OVER (ORDER BY "t4"."c0" ASC) AS "c6" FROM "p3" AS "t4") SELECT "t5"."c0" AS "id", "t5"."c6" AS "r", (CASE WHEN length("t5"."c3") >= CAST(6 AS pg_catalog.int8) THEN "t5"."c3" ELSE lpad("t5"."c3", CAST(CAST(6 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\055\' AS pg_catalog.text) COLLATE "C") END) AS "p", (CASE WHEN length("t5"."c4") >= CAST(7 AS pg_catalog.int8) THEN "t5"."c4" ELSE lpad("t5"."c4", CAST(CAST(7 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\055\' AS pg_catalog.text) COLLATE "C") END) AS "p2", "t5"."c5" AS "q", (statement_timestamp() AT TIME ZONE \'UTC\') AS "t0", CAST((statement_timestamp() AT TIME ZONE \'UTC\') AS date) AS "d" FROM "p4" AS "t5"'
    ),
    ("s12_context", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `s0`.`order.id` AS `c0`, `s0`.`text ``\"é` AS `c1`, `s0`.`ntext` AS `c2`, `s0`.`text ``\"é` AS `c3` FROM `phase66`.`phase66 source é` AS `s0`), `p1` (`c0`, `c1`, `c2`, `c3`, `c4`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2`, `t1`.`c3` AS `c3`, `t1`.`c3` AS `c4` FROM `p0` AS `t1`), `p2` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`) AS (SELECT `t2`.`c0` AS `c0`, `t2`.`c1` AS `c1`, `t2`.`c2` AS `c2`, `t2`.`c3` AS `c3`, `t2`.`c4` AS `c4`, `t2`.`c2` AS `c5` FROM `p1` AS `t2`), `p3` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`) AS (SELECT `t3`.`c0` AS `c0`, `t3`.`c1` AS `c1`, `t3`.`c2` AS `c2`, `t3`.`c3` AS `c3`, `t3`.`c4` AS `c4`, `t3`.`c5` AS `c5` FROM `p2` AS `t3` WHERE (`t3`.`c0` > CAST(2 AS SIGNED))), `p4` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`) AS (SELECT `t4`.`c0` AS `c0`, `t4`.`c1` AS `c1`, `t4`.`c2` AS `c2`, `t4`.`c3` AS `c3`, `t4`.`c4` AS `c4`, `t4`.`c5` AS `c5`, CAST(ROW_NUMBER() OVER (ORDER BY `t4`.`c0` ASC) AS SIGNED) AS `c6` FROM `p3` AS `t4`) SELECT `t5`.`c0` AS `id`, `t5`.`c6` AS `r`, CASE WHEN CHAR_LENGTH(`t5`.`c3`) >= CAST(6 AS SIGNED) THEN `t5`.`c3` ELSE LPAD(`t5`.`c3`, CAST(6 AS SIGNED), CAST(X'2d' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `p`, CASE WHEN CHAR_LENGTH(`t5`.`c4`) >= CAST(7 AS SIGNED) THEN `t5`.`c4` ELSE LPAD(`t5`.`c4`, CAST(7 AS SIGNED), CAST(X'2d' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `p2`, `t5`.`c5` AS `q`, UTC_TIMESTAMP(6) AS `t0`, DATE(UTC_TIMESTAMP(6)) AS `d` FROM `p4` AS `t5`"
    ),
    ("s12_capture_context", "postgres"): (
        'SELECT "s1"."order.id" AS "id", (SELECT "e0"."c1" FROM (SELECT "t1"."c0" AS "c0", "t1"."c2" AS "c1" FROM (SELECT "s0"."order.id" AS "c0", "s0"."key" AS "c1", "s0"."label" AS "c2" FROM "public"."phase66 rhs rel" AS "s0" WHERE (("s0"."order.id" = "s1"."order.id") AND ("s0"."label" = CAST(E\'\\170\' AS pg_catalog.text) COLLATE "C"))) AS "t1") AS "e0") AS "m", (CASE WHEN length("s1"."label") >= CAST(5 AS pg_catalog.int8) THEN "s1"."label" ELSE lpad("s1"."label", CAST(CAST(5 AS pg_catalog.int8) AS pg_catalog.int4), CAST(E\'\\060\' AS pg_catalog.text) COLLATE "C") END) AS "a", (statement_timestamp() AT TIME ZONE \'UTC\') AS "t0", CAST((statement_timestamp() AT TIME ZONE \'UTC\') AS date) AS "d" FROM "public"."phase66 lhs rel" AS "s1"'
    ),
    ("s12_capture_context", "mysql"): (
        "SELECT `s1`.`order.id` AS `id`, (SELECT `e0`.`c1` FROM (SELECT `t1`.`c0` AS `c0`, `t1`.`c2` AS `c1` FROM (SELECT `s0`.`order.id` AS `c0`, `s0`.`key` AS `c1`, `s0`.`label` AS `c2` FROM `phase66`.`phase66 rhs rel` AS `s0` WHERE ((`s0`.`order.id` = `s1`.`order.id`) AND (`s0`.`label` = CAST(X'78' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin))) AS `t1`) AS `e0`) AS `m`, CASE WHEN CHAR_LENGTH(`s1`.`label`) >= CAST(5 AS SIGNED) THEN `s1`.`label` ELSE LPAD(`s1`.`label`, CAST(5 AS SIGNED), CAST(X'30' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin) END AS `a`, UTC_TIMESTAMP(6) AS `t0`, DATE(UTC_TIMESTAMP(6)) AS `d` FROM `phase66`.`phase66 lhs rel` AS `s1`"
    ),
}


def _lpad_now_select(*items, head="", before="", source="words"):
    lines = "".join(f"        {item}\n" for item in items)
    return f"{before}table result:\n    from {source}\n{head}    select:\n{lines}"


# Other spellings of the cells, each beside the direct spelling whose SQL it
# emits byte for byte, in the world `s12_words`.
LPAD_NOW_SPELLINGS = {
    "def_body": (
        _lpad_now_select(
            "id",
            "p = pad(text)",
            before='def pad(x: Text) -> Text: return lpad(x, 5, "0")\n',
        ),
        _lpad_now_select("id", 'p = lpad(text, 5, "0")'),
    ),
    "def_width_argument": (
        _lpad_now_select(
            "id",
            "p = padw(text, 5)",
            before='def padw(x: Text, w: Int) -> Text: return lpad(x, w, "0")\n',
        ),
        _lpad_now_select("id", 'p = lpad(text, 5, "0")'),
    ),
    "def_now_argument": (
        _lpad_now_select(
            "id",
            "t = same(now())",
            before="def same(t: Timestamp) -> Timestamp: return t\n",
        ),
        _lpad_now_select("id", "t = now()"),
    ),
    "def_date_of_now": (
        _lpad_now_select(
            "id",
            "d = on_day(now())",
            before="def on_day(t: Timestamp) -> Date: return date_of(t)\n",
        ),
        _lpad_now_select("id", "d = date_of(now())"),
    ),
    "parenthesized_call": (
        _lpad_now_select("id", 'p = (lpad(text, 5, "0"))'),
        _lpad_now_select("id", 'p = lpad(text, 5, "0")'),
    ),
    "parenthesized_width": (
        _lpad_now_select("id", 'p = lpad(text, (5), "0")'),
        _lpad_now_select("id", 'p = lpad(text, 5, "0")'),
    ),
    "qualified_field": (
        _lpad_now_select("id", 'p = lpad(words.text, 5, "0")'),
        _lpad_now_select("id", 'p = lpad(text, 5, "0")'),
    ),
    "digit_separator": (
        _lpad_now_select("id", 'p = lpad(text, 1_0, "0")'),
        _lpad_now_select("id", 'p = lpad(text, 10, "0")'),
    ),
    "row_input_alias": (
        "table result:\n    let x = words\n    from x\n    select:\n        id\n"
        '        p = lpad(text, 5, "0")\n        t = now()\n',
        _lpad_now_select("id", 'p = lpad(text, 5, "0")', "t = now()"),
    ),
}


def _assert_lpad_now_cells(outcome, *, decodes):
    """Every reader accepts an artifact whose MySQL lpad and now() calls are
    in their cells: plain and pure verification, compiled replay and the live
    and compiled templates, with no server parameter; ``decodes`` also asks
    the public decoder (which reads now() but not lpad)."""
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        bind_values,
        prepare_compiled_template,
        prepare_live_template,
    )

    assert outcome.status == "VERIFIED" and outcome.artifact is not None, (
        outcome.blockers
    )
    artifact = outcome.artifact
    assert artifact.parameter_uses == () and artifact.fixed_values == ()
    assert not any(event.kind == "parameter" for event in artifact.rendered.events)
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
    if decodes:
        assert (
            probe.decode_public(serialize_project_sql_emission(outcome))["status"]
            == "VERIFIED"
        )
    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, ()).rendered.sql == artifact.rendered.sql
    for template in (
        prepare_compiled_template(loaded),
        prepare_live_template(artifact),
    ):
        assert template.slots == () and template.parameters == ()
        assert bind_values(template, (), ()).artifact.rendered.sql == (
            artifact.rendered.sql
        )


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "form", [form for form in LPAD_NOW_PAIRS if form != "s12_capture_context"]
)
def test_mysql_project_lpad_and_now_emit_only_in_their_cells(tmp_path, form, target):
    """The pairs P-S12-1..6: a MySQL project emits `lpad` over a source field
    or a Text literal with a literal width and fill, `now()` and
    `date_of(now())` as whole SELECT item values of a query that reads its
    source through row `let`, WHERE and window stages only. Both families
    emit the pinned SQL, no server parameter and the pinned column
    nullability; bind-safe literals change nothing when only the calls hold
    literals."""
    body = LPAD_NOW_PAIRS[form]
    checked, outcome = probe.lpad_now_world(
        tmp_path / "preserve", "words", target, body
    )
    assert checked.verified
    _assert_lpad_now_cells(outcome, decodes=form == "s12_now")
    assert outcome.artifact is not None
    sql = outcome.artifact.rendered.sql.decode()
    assert sql == LPAD_NOW_PAIR_SQL[form, target]
    document = json.loads(serialize_project_sql_emission(outcome))
    assert [column["nullable"] for column in document["columns"]] == (
        LPAD_NOW_PAIR_NULLABLE[form]
    )
    if form != "s12_context":
        # Its WHERE literal would become a bind-safe `?` (refused, below).
        _, bound = probe.lpad_now_world(
            tmp_path / "bind", "words", target, body, "bind_safe_literals"
        )
        assert bound.artifact is not None
        assert bound.artifact.rendered.sql.decode() == sql


@pytest.mark.parametrize("target", TARGETS)
def test_mysql_project_lpad_and_now_beside_one_capture_read(tmp_path, target):
    """The pair P-S12-7: beside one `scalar` read of a capturing relation let
    whose body reads its source through a WHERE that reads the captured row,
    in a query without row `let`, WHERE or window stages."""
    form = "s12_capture_context"
    checked, outcome = probe.lpad_now_world(
        tmp_path, "pair", target, LPAD_NOW_PAIRS[form]
    )
    assert checked.verified
    _assert_lpad_now_cells(outcome, decodes=False)
    assert outcome.artifact is not None
    assert outcome.artifact.rendered.sql.decode() == LPAD_NOW_PAIR_SQL[form, target]
    document = json.loads(serialize_project_sql_emission(outcome))
    assert [column["nullable"] for column in document["columns"]] == (
        LPAD_NOW_PAIR_NULLABLE[form]
    )


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("spelling", LPAD_NOW_SPELLINGS)
def test_mysql_project_lpad_and_now_spellings_emit_the_direct_sql(
    tmp_path, spelling, target
):
    """A `def` call counts as the body it expands to, parentheses, a
    qualified field, digit separators and a row input alias change nothing:
    each spelling emits its direct spelling's SQL, in or out of the cells
    alike."""
    body, direct = LPAD_NOW_SPELLINGS[spelling]
    _, outcome = probe.lpad_now_world(tmp_path / "spelled", "words", target, body)
    _, expected = probe.lpad_now_world(tmp_path / "direct", "words", target, direct)
    _assert_lpad_now_cells(outcome, decodes="lpad" not in direct)
    assert outcome.artifact is not None and expected.artifact is not None
    assert outcome.artifact.rendered.sql == expected.artifact.rendered.sql


# PL.49: guards of the MySQL lpad and now() cell laws that another rule
# keeps emission from asking, each with the real plans on which it alone
# keeps the law's answer (how the law is asked, then the LPAD_NOW_REFUSALS
# bodies): "place" places every lpad and now() call of the MySQL plan
# directly; "operand" reads the lpad text operands MySQL emission asks
# about; "grouped" reads the grouped key operands of the same body's
# PostgreSQL emission, since MySQL refuses the composition first.
_CAPTURE_ORDER_ONLY = (
    "labelled",
    LPAD_NOW_REFUSALS["capture_body_limit_only"][1],
    "table result:\n    let matched:\n        capture lhs\n        from rhs\n"
    "        where rhs.id == lhs.id\n        select:\n            label\n"
    "        order by label\n    from lhs\n    select:\n        id\n"
    '        m = scalar matched.label\n        a = lpad(label, 5, "0")\n',
)


LPAD_NOW_SOLE_GUARDS = {
    "grouped_select": ("place", ("grouped_lpad", "grouped_now", "grouped_having")),
    "ordered_capture_body": ("place", (_CAPTURE_ORDER_ONLY,)),
    "limited_capture_body": ("place", ("capture_body_limit_only",)),
    "joined_or_named_column": (
        "operand",
        ("join_inner", "join_left", "relation_let_from", "upstream_named"),
    ),
    "grouped_key": ("grouped", ("grouped_lpad",)),
}


@pytest.mark.parametrize(
    "guard, form",
    [
        (guard, form)
        for guard, (_, forms) in LPAD_NOW_SOLE_GUARDS.items()
        for form in forms
    ],
    ids=lambda value: value if type(value) is str else "order_only",
)
def test_mysql_lpad_and_now_cell_laws_keep_their_own_conditions(
    tmp_path, monkeypatch, guard, form
):
    """Each condition of the MySQL lpad and now() cell laws holds on its own:
    a grouped SELECT, an ordered or limited capture body, a JOIN or named
    input column and a grouped key are outside every cell when the law is
    asked directly, though another rule refuses those plans first."""
    from pietto._project.project_sql_plan import ProjectSQLPlan
    from pietto.ir.model import SymbolNamespace

    kind, _ = LPAD_NOW_SOLE_GUARDS[guard]
    world, policy, body = form if type(form) is tuple else LPAD_NOW_REFUSALS[form]
    if kind == "grouped":
        reads = []
        operands = rows._operands

        def spied_operands(request, columns, arguments, uses, reference_type):
            values, problem = operands(
                request, columns, arguments, uses, reference_type
            )
            reads.extend(
                value
                for value in values or ()
                if type(value) is rows.SQLStageReference
                and value.column.aggregate is not None
            )
            return values, problem

        monkeypatch.setattr(rows, "_operands", spied_operands)
        _, outcome = probe.lpad_now_world(tmp_path, world, "postgres", body, policy)
        assert outcome.status == "VERIFIED", outcome.blockers
        assert reads and all(read.column.field is not None for read in reads)
        assert {rows.mysql_operand_kind(read) for read in reads} == {"other"}
        return
    asked = []
    law = rows.mysql_scalar_cell

    def spied(plan, expression, values):
        if expression.callee_symbol.name == "lpad":
            asked.append(values)
        return law(plan, expression, values)

    monkeypatch.setattr(rows, "mysql_scalar_cell", spied)
    checked, outcome = probe.lpad_now_world(tmp_path, world, "mysql", body, policy)
    assert outcome.status == "BLOCKED"
    if kind == "operand":
        assert asked
        assert {rows.mysql_operand_kind(values[0]) for values in asked} == {"other"}
        return
    assert isinstance(checked.plan, ProjectSQLPlan)
    calls = [
        expression
        for expression in checked.plan.expressions
        if (symbol := getattr(expression, "callee_symbol", None)) is not None
        and symbol.namespace is SymbolNamespace.CALLABLE
        and symbol.name in {"lpad", "now"}
    ]
    assert calls
    assert [rows.mysql_scalar_place(checked.plan, call) for call in calls] == [
        None
    ] * len(calls)


@pytest.mark.parametrize("depth", (4, 8, 16, 32, 64))
def test_mysql_project_nested_lpad_is_refused_in_linear_work(
    tmp_path, monkeypatch, depth
):
    """Each nested call is realized once per derivation: the row value
    builder runs at most twice per level in each of the three derivations of
    a refused MySQL statement (rule two derives it twice more as main,
    rows.as_main_if_refused), and MySQL refuses the nest at its select item."""
    calls = []
    build = rows.build_row_value

    def counted(*args, **kwargs):
        calls.append(None)
        return build(*args, **kwargs)

    monkeypatch.setattr(rows, "build_row_value", counted)
    nested = "text"
    for _ in range(depth):
        nested = f'lpad({nested}, 5, "0")'
    _, outcome = emit_forge(
        tmp_path, "mysql", _lpad_now_select("id", f"p = {nested}", source="rows")
    )
    assert len(calls) <= 3 * 2 * depth
    assert public_blockers_forge(outcome) == [
        ("PIE-B1003", "scalar_call_signature_not_admitted", 12, 9)
    ]


SAME_VALUE_BODY = """table result:
    from rows
    where same_value(nullif(id, 0), id)
    select:
        id
        both_null = same_value(nullif(id, id), nullif(id, id))
        texts = same_value(text, nullif(text, "x"))
        amounts = same_value(money, money)
        typed = same_value(id + None, id)
        floats = same_value(ratio, 1.5)
"""


SAME_VALUE_SQL = {
    "postgres": (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4") AS (SELECT "s0"."order.id" AS "c0", '
        '"s0"."flag value" AS "c1", "s0"."text `""é" AS "c2", '
        '"s0"."amount value" AS "c3", "s0"."ratio value" AS "c4" '
        'FROM "public"."phase66 source é" AS "s0" '
        'WHERE (NULLIF("s0"."order.id", CAST(0 AS pg_catalog.int8)) '
        'IS NOT DISTINCT FROM "s0"."order.id")) '
        'SELECT "t1"."c0" AS "id", (NULLIF("t1"."c0", "t1"."c0") '
        'IS NOT DISTINCT FROM NULLIF("t1"."c0", "t1"."c0")) AS "both_null", '
        '("t1"."c2" IS NOT DISTINCT FROM NULLIF("t1"."c2", '
        'CAST(E\'\\170\' AS pg_catalog.text) COLLATE "C")) AS "texts", '
        '("t1"."c3" IS NOT DISTINCT FROM "t1"."c3") AS "amounts", '
        '(("t1"."c0" + CAST(NULL AS pg_catalog.int8)) IS NOT DISTINCT FROM "t1"."c0") '
        'AS "typed", ("t1"."c4" IS NOT DISTINCT FROM CAST(\'1.5\' AS pg_catalog.float8)) '
        'AS "floats" FROM "p0" AS "t1"'
    ),
    "mysql": (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`) AS (SELECT `s0`.`order.id` AS `c0`, "
        '`s0`.`flag value` AS `c1`, `s0`.`text ``"é` AS `c2`, '
        "`s0`.`amount value` AS `c3`, `s0`.`ratio value` AS `c4` "
        "FROM `phase66`.`phase66 source é` AS `s0` "
        "WHERE (NULLIF(`s0`.`order.id`, CAST(0 AS SIGNED)) <=> `s0`.`order.id`)) "
        "SELECT `t1`.`c0` AS `id`, (NULLIF(`t1`.`c0`, `t1`.`c0`) "
        "<=> NULLIF(`t1`.`c0`, `t1`.`c0`)) AS `both_null`, "
        "(`t1`.`c2` <=> NULLIF(`t1`.`c2`, CAST(X'78' AS CHAR CHARACTER SET utf8mb4) "
        "COLLATE utf8mb4_0900_bin)) AS `texts`, "
        "(`t1`.`c3` <=> `t1`.`c3`) AS `amounts`, "
        "((`t1`.`c0` + CAST(NULL AS SIGNED)) <=> `t1`.`c0`) AS `typed`, "
        "(`t1`.`c4` <=> CAST(1.5e0 AS DOUBLE)) AS `floats` FROM `p0` AS `t1`"
    ),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_same_value_is_a_null_safe_never_null_bool(tmp_path, target, policy):
    checked, outcome = emit_forge(tmp_path, target, SAME_VALUE_BODY, policy)
    assert checked.verified and outcome.status == "VERIFIED"
    artifact = outcome.artifact
    assert artifact is not None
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

    document = probe.decode_public(serialize_project_sql_emission(outcome))
    columns = {column["label"]: column for column in document["columns"]}
    for label in ("both_null", "texts", "amounts", "typed", "floats"):
        assert columns[label]["logical_type"]["name"] == "Bool"
        assert columns[label]["nullable"] is False
    # Both policies keep these literals, so the SQL is the same.
    assert document["sql"] == SAME_VALUE_SQL[target]

    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    assert emit_compiled(loaded, ()).request.family == target


def _public(outcome):
    return probe.decode_public(serialize_project_sql_emission(outcome))


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "name,detail",
    (
        ("node_limit", "generated_structure_limit"),
        ("long_column", "column_identifier_unrepresentable_or_colliding"),
        ("long_label", "output_label_unrepresentable"),
    ),
)
def test_a_null_safe_join_cell_refused_for_another_reason_reports_mains_list(
    tmp_path, monkeypatch, target, name, detail
):
    """A cell's statement that emission refuses for another reason, after
    realization: without rule two it would report that reason alone; with
    it, main's whole list, that reason included where main reports it: the
    label and the column name, not the resource limit."""
    source, contract = nullsafe.refused(target)[name]
    with monkeypatch.context() as patch:
        patch.setattr(
            rows, "as_main_if_refused", lambda request, derive, refused: derive()
        )
        alone = _public(nullsafe.build(tmp_path / "alone", source, contract))
    details = [b["subject"]["detail"] for b in alone["blockers"]]
    assert detail in details and "match_condition_not_in_row_domain" not in details
    reported = _public(nullsafe.build(tmp_path / "law", source, contract))
    details = [b["subject"]["detail"] for b in reported["blockers"]]
    assert "match_condition_not_in_row_domain" in details
    assert (detail in details) is (name != "node_limit")


def public_blockers_forge(outcome):
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    return [
        (
            item["code"],
            item["subject"]["detail"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in document["blockers"]
    ]
