"""Closed project-SQL witnesses for the adopted scalar expression surface."""

import json

import _pietto_sql_emission as probe
import pytest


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
