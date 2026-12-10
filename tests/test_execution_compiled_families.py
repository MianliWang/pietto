"""Complete original named families are the source-side differential reference."""

import json

import pytest

import _pietto_sql_paired as paired_forms
from pietto._project.project_sql_emission import serialize_project_sql_emission


from typing import Any
import _pietto_sql_emission as probe
from pietto._project.project_sql_emission_ast import SQLRowQuery


# Each scalar family's select lines and the SQL each target writes for it;
# MySQL project SQL refuses `concat`.


# The list operations of a row's collected list (S06): in SELECT items, over
# a list carried through a LEFT JOIN, in a row let and the WHERE, and over a
# parent imported from another module.


# `count` and `avg` may read a parameter through a `let:` name that is their
# whole argument, but not through one inside an operation, which in a bundle
# only the parameter guard refuses.


# Forms compile_query refuses in a statement with a JOIN (sited_admitted),
# over `labelled_join_witness` sources: an inclusive comparison chain, a
# conditional, a scalar call and a cast in the WHERE or a `let:` of a
# definition with its own JOIN, a membership test in its `on` or a `let:`, a
# chain in the QUALIFY of that definition or of one reading its rows, and on
# MySQL also a chain and a membership test in a definition with no JOIN of
# its own. MySQL refuses the call for another reason.


# The JOINs, WHERE and aggregates of `result` grouped by `lhs.key`.


# A relationship call over the shape of rhs, which the guarded witness below
# changes.
# JOINs onto inputs that live completion materializes, whose keys a live `on`
# matches once they are materialized (PL.61 (1)), and onto a filtered query,
# whose keys it matches as its relation carries them.


# `w` groups by two pairs `yi`, `ji = yi + 1`, or keeps the key `id` of `g`,
# which groups by `j = id + 1` first and `id`.


# Single matches onto inputs whose WHERE fixes `id` as `Float(id) == c` or
# `not (id != c)`: the refinement reads no NOT and no cast
# (REFINEMENT_NATIVE_SQL), so these replay here only.
# A `Text` key fixed by WHERE or HAVING, which every target compares under its
# binary collation, in the grouped query or in a reader of it.


# Near misses, unproved live and so in the replay: from 2**53 on two `Int`
# values cast to one double, a `Float` key is never fixed, a capturing let's
# WHERE runs once for each lhs row, and a JOIN body's WHERE is not read (the
# last two read rhs keyed by `id`).


# Phase70 S12: a JOIN reads a let with capture lines LATERAL; the let compiles
# inline at that JOIN's right input and each capture_use record names that
# right input's use, its capturing read.


# Owner decision 2026-10-15 (D70.05): a correlated NOT IN and a scalar read of
# two lets ending in ORDER BY and LIMIT compile on PostgreSQL with no new
# record kind: each let's ORDER BY and LIMIT are one inline result unit, the
# outermost of its chain, read by the expression block use of its read.


def row_query(artifact):
    query = artifact.ast
    assert isinstance(query, SQLRowQuery)
    return query


def public(outcome) -> dict[str, Any]:
    """The independent consumer's verdict over the published bytes alone."""
    return probe.decode_public(serialize_project_sql_emission(outcome))


_S10_KEPT = [
    ("PIE-B1003", "conditional_count_not_admitted_on_target"),
    ("PIE-B1003", "group_test_not_admitted_on_target"),
    ("PIE-B1003", "group_test_not_admitted_on_target"),
]


_S11_KEPT = ("PIE-B1003", "count_distinct_tuple_not_admitted_on_target")
# A conditional beside a JOIN, then a scalar call in an aggregate argument.


# Main's refusal of an S17 bundle: of a sign, of the other operations.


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


# The compiled replay's S14 law: a conditional beside a JOIN, then a scalar
# call in an aggregate argument over JOIN rows.
