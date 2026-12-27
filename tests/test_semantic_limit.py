from __future__ import annotations

import json
from pathlib import Path

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import pietto.cli as cli
from _pietto_semantic_expressions import (
    diagnostics,
    emitted_sql,
    project_diagnostics,
    run_json,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
MAX_LIMIT = 9_223_372_036_854_775_807
LIMIT_MESSAGE = "Limit must be a static integer from 0 to 9223372036854775807"
POSTGRES_PREFIX = 'shape User:\n    id: Int\n    id_key = unique(id)\nsource users: User = postgres.table("users")\n'
MYSQL_PREFIX = 'shape User:\n    id: Int\n    id_key = unique(id)\nsource users: User = mysql.table("users")\n'
PROJECT_INVALID_LIMITS = ("n", "id", "-1", "1.5", '"5"', "1 + 1", "None")


@pytest.mark.parametrize(
    ("source_value", "expected_value"),
    [
        ("100", 100),
        ("0", 0),
        ("9223372036854775807", MAX_LIMIT),
        ("0007", 7),
    ],
)
def test_parser_accepts_static_limit_after_select(
    source_value: str,
    expected_value: int,
) -> None:
    (sql,) = emitted_sql(POSTGRES_PREFIX + _relation_source("", source_value)).values()

    assert sql.endswith(f"\nLIMIT {expected_value}")


@pytest.mark.parametrize(
    "body",
    [
        "    from users\n    select:\n        id\n    limit\n",
        ("    from users\n    select:\n        id\n    limit 1\n    limit 2\n"),
        "    from users\n    limit 1\n    select:\n        id\n",
        "    from users\n    select:\n        id\n    limit 1 2\n",
    ],
)
def test_malformed_or_misplaced_limit_remains_parser_error(body: str) -> None:
    found = diagnostics(f"query selected:\n{body}")

    assert found
    assert all(diagnostic.code == "PIE-P1000" for diagnostic in found)


def test_order_by_tokens_are_present_without_changing_limit_contract() -> None:
    grammar = (REPO_ROOT / "grammar/Pietto.g4").read_text(encoding="utf-8")
    found = diagnostics(
        POSTGRES_PREFIX + "query selected:\n"
        "    from users\n"
        "    select:\n"
        "        id\n"
        "    order by:\n"
        "        id\n"
    )

    assert "LIMIT: 'limit';" in grammar
    for token in (
        "ORDER: 'order';",
        "BY: 'by';",
        "ASC: 'asc';",
        "DESC: 'desc';",
    ):
        assert token in grammar
    assert found == ()


@pytest.mark.parametrize("source_value", ["0", "0007", str(MAX_LIMIT)])
def test_semantic_accepts_valid_static_limits(source_value: str) -> None:
    found = diagnostics(POSTGRES_PREFIX + _relation_source("", source_value))

    assert not [diagnostic for diagnostic in found if diagnostic.severity == "error"]


@pytest.mark.parametrize(
    "operand",
    [
        "9223372036854775808",
        "-1",
        "1.5",
        '"1"',
        "missing",
        "missing()",
        "row.id",
        "1 + 2",
        "True",
        "None",
    ],
)
@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_invalid_captured_limit_has_one_dedicated_diagnostic(
    operand: str,
    mode: str,
) -> None:
    document = run_json(
        "check",
        POSTGRES_PREFIX + _relation_source("", operand),
        "--check-mode",
        mode,
    )
    errors = [
        diagnostic
        for diagnostic in document["diagnostics"]
        if diagnostic["severity"] == "error"
    ]

    assert len(errors) == 1
    diagnostic = errors[0]
    assert diagnostic["code"] == "PIE-S2307"
    assert diagnostic["message"] == LIMIT_MESSAGE
    assert diagnostic["suggestion"] is None


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
@pytest.mark.parametrize(
    ("order", "limit", "location", "message"),
    [
        pytest.param(
            "",
            "limit 3",
            (10, 5),
            "No `order by` says which 3 rows `limit 3` keeps, so two runs may keep "
            "other rows; add an `order by`: end it with `id`, or name every selected "
            "column in it",
            id="no order",
        ),
        pytest.param(
            "    order by total desc\n",
            "limit 1",
            (10, 5),
            "Rows that tie on `order by total` can change which row `limit 1` keeps: "
            "the order ends in no unique key of its rows; end it with `id`, keep the "
            "rows that tie with `rank() <= 1`, or order by every selected column",
            id="tied order",
        ),
        pytest.param(
            "    order by total + 1\n",
            "limit 3",
            (10, 5),
            "Rows that tie on its `order by` can change which 3 rows `limit 3` keeps: "
            "the order ends in no unique key of its rows; end it with `id`, keep the "
            "rows that tie with `rank() <= 3`, or order by every selected column",
            id="tied values",
        ),
        pytest.param("    order by total desc, id\n", "limit 3", None, "", id="key"),
        pytest.param("    order by 9 - id desc\n", "limit 3", None, "", id="of a key"),
        pytest.param("    order by total, region\n", "limit 3", None, "", id="row"),
        pytest.param("", "limit 0", None, "", id="no row"),
        pytest.param("", f"limit {MAX_LIMIT}", None, "", id="every row"),
    ],
)
def test_a_limit_needs_an_order_whose_ties_change_no_row(
    order: str,
    limit: str,
    location: tuple[int, int] | None,
    message: str,
    mode: str,
) -> None:
    document = run_json(
        "check",
        "shape Order:\n    id: Int\n    region: Text\n    total: Int\n"
        '    id_key = unique(id)\nsource orders: Order = postgres.table("orders")\n'
        "query result:\n    from orders\n    select region, total\n"
        f"{order}    {limit}\n",
        "--check-mode",
        mode,
    )
    found = [
        (
            (item["location"]["line"], item["location"]["column"]),
            item["severity"],
            item["code"],
            item["message"],
        )
        for item in document["diagnostics"]
    ]
    assert found == (
        [] if location is None else [(location, "error", "PIE-S2389", message)]
    )


@pytest.mark.parametrize(
    ("org", "fallback", "guard", "order", "unique"),
    [
        ("Int", "None", "picked is not None", "org, picked", True),
        ("Int", "None", "", "org, picked", False),
        ("Int", "None", "picked is not None", "picked", False),
        ("Int", "None", "picked is not None", "org", False),
        ("Int | None", "None", "picked is not None", "org, picked", False),
        (
            "Int | None",
            "None",
            "picked is not None and org is not None",
            "org, picked",
            True,
        ),
        ("Int", "0", "picked is not None", "org, picked", False),
    ],
)
def test_a_conditional_part_of_a_projected_key_ends_an_order(
    org: str, fallback: str, guard: str, order: str, unique: bool
) -> None:
    where = f"    where {guard}\n" if guard else ""
    source = f"""shape Sale:
    org: {org}
    seq: Int
    cost: Int | None
    tag: Int
    pair = unique(org, seq)
source sales: Sale = sqlite.table("sales")
table ranked:
    from sales
    select org, picked = seq if cost > 0 else {fallback}, tag
query result:
    from ranked
{where}    select tag
    order by {order}
    limit 3
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


def test_a_projected_pair_keeps_an_existing_conditional_key() -> None:
    source = """shape Sale:
    org: Int
    seq: Int
    id: Int
    tag: Int
    pair = unique(org, seq)
    id_key = unique(id)
source sales: Sale = sqlite.table("sales")
table ranked:
    from sales
    select org, k = id if tag > 0 else None, picked = seq if tag > 0 else None, tag
query result:
    from ranked
    where k is not None
    select tag
    order by k
    limit 3
"""
    for check in (diagnostics, project_diagnostics):
        assert check(source) == ()


@pytest.mark.parametrize("id_first", [False, True])
@pytest.mark.parametrize(
    ("extra", "guard", "order", "key"),
    [
        ("id", "picked", "org, picked", "pair"),
        ("id", "picked", "id", "id_key"),
        ("id, again = seq if cost > 0 else None", "again", "org, again", "pair"),
        ("token = id if tag > 0 else None", "picked", "org, picked", "pair"),
        ("token = id if tag > 0 else None", "token", "token", "id_key"),
    ],
)
def test_each_projected_key_keeps_its_own_total_order_check(
    id_first: bool, extra: str, guard: str, order: str, key: str
) -> None:
    keys = ["pair = unique(org, seq)", "id_key = unique(id)"]
    if id_first:
        keys.reverse()
    source = f"""shape Sale:
    org: Int
    seq: Int
    id: Int
    cost: Int
    tag: Int
    {keys[0]}
    {keys[1]}
source sales: Sale = sqlite.table("sales")
table ranked:
    from sales
    select org, picked = seq if cost > 0 else None, tag, {extra}
query result:
    from ranked
    where {guard} is not None
    select tag
    order by {order}
    limit 3
"""
    assert project_diagnostics(source) == ()
    doc = run_json(
        "emit-sql", source, "--kind", "check", "--name", "result", "--dialect", "sqlite"
    )
    assert [
        (item["name"], item["roles"])
        for item in doc["checks"]
        if item["kind"] == "unique"
    ] == [(f"sales.{key}", ["total_order"])]


@pytest.mark.parametrize(
    ("first", "second", "guard", "unique"),
    [
        ("seq if cost > 0 else None", "k", "picked is not None", True),
        (
            "(seq if cost > 0 else None) if tag > 0 else None",
            "k",
            "picked > 0",
            True,
        ),
        ("seq if cost > 0 else None", "None if tag < 0 else k", "picked > 0", True),
        ("seq if cost > 0 else None", "k", "picked is None", False),
        (
            "seq if cost > 0 else 0",
            "k if tag > 0 else None",
            "picked is not None",
            False,
        ),
        ("seq if cost > 0 else None", "coalesce(k, 0)", "picked >= 0", False),
    ],
)
def test_non_null_evidence_follows_conditional_keys_across_tables(
    first: str, second: str, guard: str, unique: bool
) -> None:
    source = f"""shape Sale:
    org: Int
    seq: Int | None
    cost: Int
    tag: Int
    pair = unique(org, seq)
source sales: Sale = sqlite.table("sales")
table chosen:
    from sales
    select org, k = {first}, tag
table ranked:
    from chosen
    select org, picked = {second}, tag
query result:
    from ranked
    where {guard}
    select tag
    order by org, picked
    limit 3
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("guarded", "ordered", "unique"),
    [
        ("up", "up", True),
        ("down", "down", True),
        ("up", "down", False),
        ("down", "up", False),
    ],
)
def test_non_null_evidence_belongs_to_the_projection_in_the_order(
    guarded: str, ordered: str, unique: bool
) -> None:
    source = f"""shape Sale:
    org: Int
    seq: Int
    cost: Int
    tag: Int
    pair = unique(org, seq)
source sales: Sale = sqlite.table("sales")
table ranked:
    from sales
    select:
        pos = org if tag > 0 else None
        neg = org if tag < 0 else None
        up = seq if cost > 0 else None
        down = seq if cost < 0 else None
        tag
query result:
    from ranked
    where pos is not None and {guarded} is not None
    select tag
    order by pos, {ordered}
    limit 3
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("other", "guard", "unique"),
    [
        ("seq", "picked", True),
        ("original = seq", "picked", True),
        ("again = seq if cost > 0 else None", "picked", True),
        ("original = seq", "original", False),
        ("again = seq if cost < 0 else None", "again", False),
    ],
)
def test_a_nullable_key_keeps_each_name_of_its_conditional_value(
    other: str, guard: str, unique: bool
) -> None:
    source = f"""shape Sale:
    org: Int
    seq: Int | None
    cost: Int | None
    tag: Int
    pair = unique(org, seq)
source sales: Sale = sqlite.table("sales")
table ranked:
    from sales
    select org, {other}, picked = seq if cost > 0 else None, tag
query result:
    from ranked
    where {guard} is not None
    select tag
    order by org, picked
    limit 3
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("org_count", "seq_count", "show_id", "unique"),
    [(8, 8, False, True), (8, 8, True, False), (5, 13, False, False)],
)
def test_a_known_projected_key_uses_only_one_place_among_its_aliases(
    org_count: int, seq_count: int, show_id: bool, unique: bool
) -> None:
    items = [
        f"{field}_{i} = {field} if cost > {i} else None"
        for field, count in (("org", org_count), ("seq", seq_count))
        for i in range(count)
    ]
    if show_id:
        items.append("id")
    source = f"""shape Sale:
    org: Int
    seq: Int
    id: Int
    cost: Int
    tag: Int
    pair = unique(org, seq)
    id_key = unique(id)
source sales: Sale = sqlite.table("sales")
table ranked:
    from sales
    select {", ".join(items)}, tag
query result:
    from ranked
    where org_2 is not None and seq_3 is not None
    select tag
    order by org_2, seq_3
    limit 3
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("guard", "ordered", "keys"),
    [
        ("token", "token", ["route", "number"]),
        ("hot", "hot", ["route"]),
        ("hot", "token", []),
    ],
)
def test_either_guarded_key_survives_a_cross_join(
    guard: str, ordered: str, keys: list[str]
) -> None:
    source = f"""shape Parcel:
    idx: Int | None
    tid: Int | None
    tag: Int
    route = unique(idx)
    number = unique(tid)
source parcels: Parcel = sqlite.table("parcels")
table stage:
    from parcels
    select idx, hot = idx if tag < 0 else None, token = tid if tag > 0 else None, tag
table pairs:
    from stage
    cross join parcels
    select stage.hot, stage.token, parcels.idx, pay = stage.tag + parcels.tag
query answer:
    from pairs
    where {guard} is not None and idx is not None
    select pay
    order by {ordered}, idx
    limit 4
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if keys else ["PIE-S2389"])
    if keys:
        doc = run_json(
            "emit-sql",
            source,
            "--kind",
            "check",
            "--name",
            "answer",
            "--dialect",
            "sqlite",
        )
        assert [
            (item["name"], item["roles"])
            for item in doc["checks"]
            if item["kind"] == "unique"
        ] == [(f"parcels.{key}", ["total_order"]) for key in keys]


@pytest.mark.parametrize(
    ("token", "before", "after", "unique"),
    [
        ("tid", "", "token is not None and rid is not None", True),
        ("tid if tag > 0 else None", "", "token is not None and rid is not None", True),
        ("tid", "stage.token is not None", "rid is not None", True),
        ("tid", "parcels.idx is not None", "token is not None", True),
        ("tid", "stage.idx is not None", "rid is not None", False),
    ],
)
def test_a_join_keeps_the_other_nullable_input_key(
    token: str, before: str, after: str, unique: bool
) -> None:
    guard = f"    where {before}\n" if before else ""
    source = f"""shape Parcel:
    zone: Int
    idx: Int | None
    tid: Int | None
    tag: Int
    route = unique(zone, idx)
    number = unique(tid)
source parcels: Parcel = sqlite.table("parcels")
table stage:
    from parcels
    select zone, idx, token = {token}, tag
table pairs:
    from stage
    cross join parcels
{guard}    select:
        lzone = stage.zone
        original = stage.idx
        stage.token
        rzone = parcels.zone
        rid = parcels.idx
        pay = stage.tag + parcels.tag
query answer:
    from pairs
    where {after}
    select pay
    order by token, rzone, rid
    limit 4
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("before", "after", "unique"),
    [
        ("", "tid is not None and rnumber is not None", True),
        ("stage.tid is not None", "rnumber is not None", True),
        ("parcels.tid is not None", "tid is not None", True),
        ("stage.idx is not None", "tid is None and rnumber is not None", False),
        ("", "(tid is not None or rnumber is not None) and rnumber is None", False),
    ],
)
def test_each_side_of_a_join_can_use_its_other_nullable_key(
    before: str, after: str, unique: bool
) -> None:
    guard = f"    where {before}\n" if before else ""
    source = f"""shape Parcel:
    idx: Int | None
    tid: Int | None
    tag: Int
    route = unique(idx)
    number = unique(tid)
source parcels: Parcel = sqlite.table("parcels")
table stage:
    from parcels
    select idx, tid, tag
table pairs:
    from stage
    cross join parcels
{guard}    select:
        original = stage.idx
        stage.tid
        parcels.idx
        rnumber = parcels.tid
        pay = stage.tag + parcels.tag
table shown:
    from pairs
    select original, tid, idx, rnumber, pay
query answer:
    from shown
    where {after}
    select pay
    order by tid, rnumber
    limit 4
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])
    if unique:
        doc = run_json(
            "emit-sql",
            source,
            "--kind",
            "check",
            "--name",
            "answer",
            "--dialect",
            "sqlite",
        )
        assert [
            item["name"]
            for item in doc["checks"]
            if item["kind"] == "unique" and "total_order" in item["roles"]
        ] == ["parcels.number"]


@pytest.mark.parametrize(
    ("join", "group_type", "early", "late", "unique"),
    [
        ("left", "Int", "", "lse is not None and rte is not None", True),
        ("right", "Int", "", "lse is not None and rte is not None", True),
        ("full", "Int", "red.seq is not None", "rte is not None", True),
        ("left", "Int | None", "", "lse is not None and rte is not None", False),
        (
            "left",
            "Int",
            "blue.id is not None",
            "lse is not None and rte is None",
            False,
        ),
        ("full", "Int", "", "lse is None and rte is not None", False),
    ],
)
def test_an_outer_join_restores_only_the_matched_inputs_required_fields(
    join: str, group_type: str, early: str, late: str, unique: bool
) -> None:
    guard = f"    where {early}\n" if early else ""
    source = f"""shape Parcel:
    id: Int | None
    seq: Int | None
    grp: {group_type}
    region: Int
    tag: Int
    earlier = unique(id)
    chosen = unique(grp, seq)
source red: Parcel = sqlite.table("red")
source blue: Parcel = sqlite.table("blue")
table together:
    from red
    {join} join blue on red.region == blue.region
{guard}    select:
        lo = red.id
        lg = red.grp
        lse = red.seq
        ro = blue.id
        rg = blue.grp
        rte = blue.seq
        mixed = red.tag - blue.tag
query answer:
    from together
    where {late}
    select mixed
    order by lg, lse, rg, rte
    limit 4
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])
    if unique:
        doc = run_json(
            "emit-sql",
            source,
            "--kind",
            "check",
            "--name",
            "answer",
            "--dialect",
            "sqlite",
        )
        assert [
            item["name"]
            for item in doc["checks"]
            if item["kind"] == "unique" and "total_order" in item["roles"]
        ] == ["red.chosen", "blue.chosen"]


_PARCEL_PAIR = """shape Parcel:
    ident: Int | None
    grp: Int
    seq: Int | None
    region: Int
    amount: Int
    backup = unique(ident)
    chosen = unique(grp, seq)
source red: Parcel = sqlite.table("red")
source blue: Parcel = sqlite.table("blue")
table paired:
    from red
    left join blue on red.region == blue.region
    select:
        lo = red.ident
        lg = {group}
        ls = red.seq
        ro = blue.ident
        rg = blue.grp
        rs = blue.seq
        route = red.region
        x = red.amount
        mixed = red.amount - blue.amount
"""


@pytest.mark.parametrize(
    ("width", "guard", "order", "suggest_filter"),
    [
        (
            61,
            "ls is not None and rs is not None and pick61 is not None",
            "pick61, ls, rg, rs",
            None,
        ),
        (
            62,
            "ls is not None and rs is not None and pick62 is not None",
            "pick62, ls, rg, rs",
            False,
        ),
        (62, "lo is not None and ro is not None", "lo, ro", None),
        (62, "lo is not None", "lo, ro", True),
    ],
)
def test_a_wide_join_does_not_suggest_filtering_an_inferred_backup_key(
    width: int, guard: str, order: str, suggest_filter: bool | None
) -> None:
    names = [f"pick{i} = lg if x > {i + 38} else None" for i in range(1, width + 1)]
    source = _PARCEL_PAIR.format(group="red.grp")
    source += f"""table lots:
    from paired
    select lo, ro, ls, rs, rg, mixed, {", ".join(names)}
query answer:
    from lots
    where {guard}
    select mixed
    order by {order}
    limit 5
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item for item in check(source) if item.severity == "error"]
        if suggest_filter is None:
            assert not errors
        else:
            assert [item.code for item in errors] == ["PIE-S2389"]
            assert ("ro is not None" in errors[0].message) == suggest_filter


@pytest.mark.parametrize(
    ("id_type", "another", "flags", "guard", "unique"),
    [
        ("Int", "", "", "id is not None", True),
        ("Int", "", "", "id is None", False),
        ("Int", "", ", sub = grouping(id)", "not sub", True),
        ("Int", ", (id)", ", sub = grouping(id)", "not sub", False),
        (
            "Int",
            ", (id)",
            ", sub = grouping(id), noamount = grouping(amount)",
            "not sub and not noamount",
            True,
        ),
        ("Int", ", (id)", ", level = grouping_id(id, amount)", "level == 0", True),
        ("Int", ", (id)", ", level = grouping_id(id, amount)", "level == 2", False),
        ("Int | None", "", ", sub = grouping(id)", "not sub", False),
        ("Int | None", "", ", sub = grouping(id)", "not sub and id is not None", True),
    ],
)
def test_a_filter_must_isolate_the_detail_set_and_a_complete_source_key(
    id_type: str, another: str, flags: str, guard: str, unique: bool
) -> None:
    source = f"""shape Lot:
    id: {id_type}
    amount: Int
    code = unique(id)
source lots: Lot = sqlite.table("lots")
table grouped:
    from lots
    group by grouping sets((id, amount), (amount){another})
    select id, amount{flags}, n = count()
query answer:
    from grouped
    where {guard}
    select amount
    order by id
    limit 1
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize("flag", ["sub", "not sub"])
def test_a_grouping_flag_keeps_its_meaning_only_through_direct_projections(
    flag: str,
) -> None:
    source = f"""shape Lot:
    id: Int
    amount: Int
    code = unique(id)
source lots: Lot = sqlite.table("lots")
table grouped:
    from lots
    group by grouping sets((id, amount), (id), (amount))
    select id, amount, sub = grouping(id), noamount = grouping(amount), n = count()
table shown:
    from grouped
    where not noamount
    select token = id, amount, sub = {flag}
query answer:
    from shown
    where not sub
    select amount
    order by token
    limit 1
"""
    # Reversing the flag keeps only the amount subtotals, all with token = None.
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if flag == "sub" else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("early", "sets", "token", "flag", "unique"),
    [
        ("not noamount", False, "id", "subtotal", True),
        ("", False, "id", "subtotal", False),
        ("not noamount", False, "id", "not subtotal", False),
        ("not noamount and not subtotal", True, "id", "grouping(token)", True),
        ("not noamount", True, "id", "grouping(token)", False),
        ("not noamount and not subtotal", True, "id", "False", False),
        # Each detail has n = 1. Even in the new detail set every token is None.
        (
            "not noamount and not subtotal",
            True,
            "id if n > 1 else None",
            "grouping(token)",
            False,
        ),
    ],
)
def test_regrouping_preserves_only_the_isolated_detail_key(
    early: str, sets: bool, token: str, flag: str, unique: bool
) -> None:
    where = f"    where {early}\n" if early else ""
    keys = (
        "grouping sets((token, amount), (amount))"
        if sets
        else "token, amount, subtotal"
    )
    source = f"""shape Lot:
    id: Int
    amount: Int
    code = unique(id)
source lots: Lot = sqlite.table("lots")
table grouped:
    from lots
    group by grouping sets((id, amount), (amount), (id), ())
    select id, amount, subtotal = grouping(id), noamount = grouping(amount), n = count()
table shown:
    from grouped
{where}    select token = {token}, amount, subtotal
table reread:
    from shown
    group by {keys}
    select token, amount, subtotal = {flag}, n = count()
query answer:
    from reread
    where not subtotal
    select amount
    order by token
    limit 1
"""
    _check_detail_order(source, unique, ["lots.code"])


@pytest.mark.parametrize("details", [True, False])
def test_regrouped_copies_need_their_own_grouping_flags(details: bool) -> None:
    source = f"""shape Lot:
    id: Int | None
    amount: Int
    code = unique(id)
source lots: Lot = sqlite.table("lots")
table grouped:
    from lots
    group by grouping sets((id, amount), (amount))
    select id, amount, sub = grouping(id), n = count()
table copied:
    from grouped
    where not sub
    select spare = id, token = id, amount
table reread:
    from copied
    group by grouping sets((spare, token, amount), (spare, amount), (token, amount))
    select spare, token, amount, fresh = grouping(token), missing = grouping(spare), n = count()
query answer:
    from reread
    where {"not fresh and " if details else ""}not missing and spare is not None
    select amount
    order by token nulls first
    limit 1
"""
    # A subtotal can keep spare and replace token with None.
    _check_detail_order(source, details, ["lots.code"])


@pytest.mark.parametrize(
    ("kept", "early", "guard", "unique"),
    [
        ("token", False, "not sub and token is not None", True),
        ("token", True, "not sub and spare is not None", True),
        ("spare, token", False, "not sub and token is not None", True),
        ("token = token - token", True, "not sub and spare is not None", False),
        ("token", False, "sub", False),
    ],
)
def test_each_direct_copy_of_a_detail_key_retains_its_identity(
    kept: str, early: bool, guard: str, unique: bool
) -> None:
    where = f"    where {guard}\n"
    source = f"""shape Lot:
    id: Int | None
    amount: Int
    code = unique(id)
source lots: Lot = sqlite.table("lots")
table grouped:
    from lots
    group by grouping sets((id, amount), (amount))
    select id, amount, sub = grouping(id), n = count()
table copied:
    from grouped
    select spare = id, token = id, amount, sub
table shown:
    from copied
{where if early else ""}    select {kept}, amount, sub
query answer:
    from shown
{"" if early else where}    select amount
    order by token
    limit 1
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("value", "guard", "unique"),
    [
        ("id if n == 1 else None", "not sub and token is not None", True),
        ("None if n > 1 else id", "not sub and token is not None", True),
        ("id if n > 1 else None", "not sub", False),
        ("id if n > 1 else None", "not sub and other is not None", False),
        ("id if n > 1 else 0", "not sub and token is not None", False),
        ("id if n == 1 else None", "token is not None", False),
    ],
)
def test_a_conditional_detail_key_needs_its_own_non_null_test(
    value: str, guard: str, unique: bool
) -> None:
    source = f"""shape Lot:
    id: Int
    amount: Int
    code = unique(id)
source lots: Lot = sqlite.table("lots")
table grouped:
    from lots
    group by grouping sets((id, amount), (amount), (id))
    select id, amount, sub = grouping(amount), noid = grouping(id), n = count()
table masked:
    from grouped
    where not noid
    select pick = {value}, other = id if amount > 0 else None, amount, sub
table shown:
    from masked
    select token = pick, other, amount, sub
query answer:
    from shown
    where {guard}
    select amount
    order by token
    limit 1
"""
    # Even a present token can occur in both a detail group and its id subtotal.
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("original", "first", "second", "unique"),
    [
        ("id", "k if amount > 0 else None", "k if amount > 0 else None", True),
        ("id if amount > 0 else None", "k", "k", True),
        ("id", "k if amount > 0 else None", "k if amount < 0 else None", False),
        ("id if amount > 0 else None", "k", "k if n > 1 else None", False),
    ],
)
@pytest.mark.parametrize(("tested", "kept"), [("u", "v"), ("v", "u")])
def test_a_filtered_conditional_detail_key_keeps_its_copies(
    original: str, first: str, second: str, unique: bool, tested: str, kept: str
) -> None:
    expressions = {tested: first, kept: second}
    source = f"""shape Lot:
    id: Int
    amount: Int
    code = unique(id)
source lots: Lot = sqlite.table("lots")
table grouped:
    from lots
    group by grouping sets((id, amount), (amount))
    select id, amount, sub = grouping(id), n = count()
table masked:
    from grouped
    select k = {original}, amount, sub, n
table copied:
    from masked
    select a = {expressions["u"]}, b = {expressions["v"]}, amount, sub
table renamed:
    from copied
    select u = a, v = b, amount, sub
table shown:
    from renamed
    where not sub and {tested} is not None
    select token = {kept}, amount
query answer:
    from shown
    select amount
    order by token nulls first
    limit 1
"""
    _check_detail_order(source, unique, ["lots.code"])


@pytest.mark.parametrize(
    ("width", "guard", "unique"),
    [
        (1, "level == 0 and y is not None and t is not None", True),
        (9, "level == 0 and y is not None and t is not None", True),
        (9, "level == 0 and y is not None and t is None", False),
        (1, "y is not None and t is not None", False),
    ],
)
def test_only_detail_rows_can_restore_the_required_side_of_a_join_key(
    width: int, guard: str, unique: bool
) -> None:
    copies = [f"x{i} = lg, z{i} = rg" for i in range(width)]
    source = _PARCEL_PAIR.format(group="red.grp")
    source += f"""table grouped:
    from paired
    group by grouping sets((lg, ls, rg, rs, mixed), (lg, ls, rg, rs))
    select lg, ls, rg, rs, mixed, level = grouping_id(lg, ls, rg, rs, mixed), n = count()
table copied:
    from grouped
    select {", ".join(copies)}, y = ls, t = rs, mixed, level
table shown:
    from copied
    select x = x{width - 1}, y, z = z{width - 1}, t, mixed, level
query answer:
    from shown
    where {guard}
    select mixed
    order by x, y, z, t
    limit 1
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize("join", ["left", "right", "full"])
@pytest.mark.parametrize("present", [True, False])
def test_an_outer_join_match_does_not_unmask_a_detail_key(
    join: str, present: bool
) -> None:
    source = _PARCEL_PAIR.format(group="red.grp").replace("left join", f"{join} join")
    source += f"""table grouped:
    from paired
    where ls is not None and rs is not None
    group by grouping sets((lg, ls, rg, rs, mixed), (ls, rg, rs, mixed), (lg, ls, rs, mixed))
    select lg, ls, rg, rs, mixed, subleft = grouping(lg), subright = grouping(rg), n = count()
table parcels:
    from grouped
    where not subleft
    select east = rg if mixed > -100 else None, rs, lg, ls, mixed, sub = subright
query answer:
    from parcels
    where not sub and east is {"not " if present else ""}None
    select mixed
    order by lg, ls, east, rs
    limit 5
"""
    _check_detail_order(source, present, ["red.chosen", "blue.chosen"])


@pytest.mark.parametrize("details", [True, False])
def test_the_detail_set_recovers_both_join_keys_without_their_backups(
    details: bool,
) -> None:
    source = _PARCEL_PAIR.format(group="red.grp")
    source += f"""table grouped:
    from paired
    where ls is not None and rs is not None
    group by grouping sets((lg, ls, rg, rs, mixed), (lg, ls, rs, mixed))
    select lg, ls, rg, rs, mixed, sub = grouping(rg), n = count()
query answer:
    from grouped
    where {"not " if details else ""}sub
    select mixed
    order by lg, ls, rg, rs
    limit 5
"""
    _check_detail_order(source, details, ["red.chosen", "blue.chosen"])


def _check_detail_order(source: str, unique: bool, keys: list[str]) -> None:
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])
    if unique:
        doc = run_json(
            "emit-sql",
            source,
            "--kind",
            "check",
            "--name",
            "answer",
            "--dialect",
            "sqlite",
        )
        assert [
            item["name"]
            for item in doc["checks"]
            if item["kind"] == "unique" and "total_order" in item["roles"]
        ] == keys


@pytest.mark.parametrize("early", [True, False])
@pytest.mark.parametrize("present", [True, False])
def test_a_conditional_can_be_the_only_projection_of_a_join_key_field(
    early: bool, present: bool
) -> None:
    group = "red.grp if red.amount > 100 else None" if early else "red.grp"
    source = _PARCEL_PAIR.format(group=group)
    if not early:
        source += """table masked:
    from paired
    select lo, ro, ls, rs, mixed, rg, tag = lg if x > 100 else None
"""
    name = "lg" if early else "tag"
    source += f"""query answer:
    from {"paired" if early else "masked"}
    where ls is not None and rs is not None and {name} is {"not " if present else ""}None
    select mixed
    order by {name}, ls, rg, rs
    limit 5
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if present else ["PIE-S2389"])


@pytest.mark.parametrize("inner", ["rs is not None", "rs is None"])
def test_a_nested_join_needs_a_complete_key_of_each_inner_input(inner: str) -> None:
    source = _PARCEL_PAIR.format(group="red.grp")
    source += f"""source green: Parcel = sqlite.table("green")
table trio:
    from paired
    right join green on paired.route == green.region
    select:
        paired.lo
        paired.lg
        paired.ls
        paired.ro
        paired.rg
        paired.rs
        zo = green.ident
        zg = green.grp
        zs = green.seq
        mixed = paired.mixed - green.amount
query answer:
    from trio
    where ls is not None and {inner} and zs is not None
    select mixed
    order by lg, ls, rg, rs, zg, zs
    limit 5
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if inner == "rs is not None" else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("join", "predicate", "guard", "unique"),
    [
        ("inner", "ranked.hot == sales.seq", "", True),
        ("left", "ranked.hot == sales.seq", "sales.seq is not None", True),
        ("inner", "same_value(ranked.hot, sales.seq)", "sales.seq is None", False),
    ],
)
def test_a_non_null_join_test_identifies_a_conditional_key(
    join: str, predicate: str, guard: str, unique: bool
) -> None:
    where = f"    where {guard}\n" if guard else ""
    source = f"""shape Sale:
    seq: Int | None
    tag: Int
    number = unique(seq)
source sales: Sale = sqlite.table("sales")
table ranked:
    from sales
    select seq, hot = seq if tag < 0 else None, tag
query result:
    from sales
    {join} join ranked on {predicate}
{where}    select sales.tag, peer = ranked.tag
    order by sales.seq
    limit 2
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(
    ("other", "unique"),
    [("seq, blank = None", True), ("blank = None, seq", False)],
)
def test_a_conditional_key_can_distinguish_set_branches(
    other: str, unique: bool
) -> None:
    source = f"""shape Sale:
    org: Int
    seq: Int | None
    tag: Int
    pair = unique(org, seq)
source sales: Sale = sqlite.table("sales")
table ranked:
    from sales
    select org, seq, hot = seq if tag < 0 else None, tag
table others:
    from sales
    select org, {other}, value = 300
table combined:
    union all ranked, others
query result:
    from combined
    where hot is not None
    select tag
    order by org, hot
    limit 2
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


@pytest.mark.parametrize(("last", "unique"), [("gaps", True), ("overlap", False)])
def test_a_set_order_checks_the_branches_after_the_first(
    last: str, unique: bool
) -> None:
    source = f"""shape Sale:
    seq: Int | None
    tag: Int
    number = unique(seq)
source sales: Sale = sqlite.table("sales")
table gaps:
    from sales
    select slot = None, payload = 0
table ranked:
    from sales
    select seq, tag
table overlap:
    from sales
    select seq, payload = 300
table combined:
    union all gaps, ranked, {last}
query result:
    from combined
    where slot is not None
    select payload
    order by slot
    limit 1
"""
    for check in (diagnostics, project_diagnostics):
        errors = [item.code for item in check(source) if item.severity == "error"]
        assert errors == ([] if unique else ["PIE-S2389"])


def test_a_visible_conditional_does_not_displace_a_later_key() -> None:
    items = [f"t{i} = tid if zone > {i} else None" for i in range(7)] + [
        f"r{i} = cost if tid > {i} else None" for i in range(9)
    ]
    source = f"""shape Parcel:
    zone: Int
    idx: Int | None
    cost: Int | None
    tid: Int
    tag: Int
    route = unique(zone, idx)
    number = unique(tid, cost)
source parcels: Parcel = sqlite.table("parcels")
table stage:
    from parcels
    select zone, idx, hot = idx if cost > 0 else None, cost, tid, tag
table ranked:
    from stage
    select zone, idx, hot, {", ".join(items)}, tag
query answer:
    from ranked
    where t2 is not None and r4 is not None
    select tag
    order by t2, r4 desc
    limit 4
"""
    for check in (diagnostics, project_diagnostics):
        assert check(source) == ()


@pytest.mark.parametrize(
    ("body", "lacking"),
    [
        ("group by week\n    select week, n = count()\n    order by week", None),
        ("group by week\n    select week, n = count()\n    order by week, n", None),
        ("group by same\n    select same, n = count()\n    order by same", None),
        (
            "group by week, twice\n    select week, twice, n = count()\n    order by twice, week",
            None,
        ),
        (
            "group by week, twice\n    select week, twice, n = count()\n    order by week",
            "twice",
        ),
    ],
)
def test_a_computed_group_key_ends_an_order_by_its_own_name(
    body: str, lacking: str | None
) -> None:
    document = run_json(
        "check",
        "shape Order:\n    id: Int\n    placed: Date\n    total: Int\n"
        '    id_key = unique(id)\nsource orders: Order = postgres.table("orders")\n'
        'query result:\n    from orders\n    let week = date_trunc("week", placed)\n'
        "    let twice = total * 2\n    let same = total\n"
        f"    {body}\n    limit 5\n",
    )
    errors = [item for item in document["diagnostics"] if item["severity"] == "error"]
    assert [item["code"] for item in errors] == (
        [] if lacking is None else ["PIE-S2389"]
    )
    if errors:
        assert f"end it with `{lacking}`," in errors[0]["message"]


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
@pytest.mark.parametrize(
    ("condition", "fixed"),
    [
        ("price == 1.5", True),
        ("price == -1", True),
        ("score == 1", True),
        ("score == -1.5", True),
        ("price > 1.5", False),
        # Two prices may be one Float.
        ("price == Float(1.5)", False),
    ],
)
def test_a_number_literal_fixes_a_key_field_of_its_type(
    condition: str, fixed: bool, mode: str
) -> None:
    # The field that the literal fixes leaves `region` alone to tell the rows apart.
    document = run_json(
        "check",
        "shape Order:\n    region: Text\n    price: Decimal(6, 2)\n    score: Float\n"
        "    price_key = unique(price, region)\n"
        "    score_key = unique(score, region)\n"
        'source orders: Order = postgres.table("orders")\n'
        "query result:\n    from orders\n"
        f"    where {condition}\n    select region, price, score\n"
        "    order by region\n    limit 1\n",
        "--check-mode",
        mode,
    )
    found = [item["code"] for item in document["diagnostics"]]
    assert found == ([] if fixed else ["PIE-S2389"])


_GROUPS = """shape Sale:
    id: Int
    region: Int | None
    code: Int | None
    id_key = unique(id)
    code_key = unique(code)
source sales: Sale = postgres.table("sales")
table sold:
    from sales
    group by region
    select region, n = count()
table best:
    from sales
    where id > 0
    group by region
    select region, top = max(id)
query result:
    from sold
"""


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
@pytest.mark.parametrize(
    ("join", "ends"),
    [
        ("left join best on sold.region == best.region", True),
        ("left join best on same_value(sold.region, best.region)", True),
        ("inner join best on same_value(best.region, sold.region)", True),
        ("cross join best\n    where same_value(sold.region, best.region)", True),
        # Not under `or`, nor on a field that names no group.
        (
            "left join best on same_value(sold.region, best.region) or best.top == 1",
            False,
        ),
        ("left join best on same_value(sold.n, best.top)", False),
        # Many sales may have no code: `==` finds none of them, `same_value` each.
        ("left join sales on sold.region == sales.code", True),
        ("left join sales on same_value(sold.region, sales.code)", False),
        ("left join sales on same_value(sold.region, sales.id)", True),
        # Beside a value that is never None `same_value` is an `==`.
        ("left join best on same_value(best.region, 7)", True),
        ("left join sales on same_value(sales.code, 7)", True),
        ("left join sales on same_value(sold.n, sales.code)", True),
        ("cross join sales\n    where same_value(sales.code, sold.n)", True),
    ],
)
def test_a_null_safe_join_ends_an_order_where_one_row_at_most_has_none(
    join: str, ends: bool, mode: str
) -> None:
    other = "best.top" if "best" in join else "sales.region"
    document = run_json(
        "check",
        f"{_GROUPS}    {join}\n    select n = sold.n, other = {other}\n"
        "    order by sold.region\n    limit 2\n",
        "--check-mode",
        mode,
    )
    found = [item["code"] for item in document["diagnostics"]]
    assert found == ([] if ends else ["PIE-S2389"])


def test_limit_diagnostic_span_covers_only_complete_operand() -> None:
    source = POSTGRES_PREFIX + _relation_source("", "missing(unknown)")
    diagnostic = next(item for item in diagnostics(source) if item.code == "PIE-S2307")
    line, column, end_line, end_column = diagnostic.location
    assert line is not None and column is not None and end_column is not None

    assert (line, column, end_line) == (10, 11, 10)
    assert source.splitlines()[line - 1][column - 1 : end_column - 1] == (
        "missing(unknown)"
    )


def test_ir_limit_defaults_to_none_and_stores_canonical_integer() -> None:
    (no_limit,) = emitted_sql(POSTGRES_PREFIX + _relation_source("", None)).values()

    assert no_limit == 'SELECT\n    "id" AS "id"\nFROM "users"'


def test_postgres_and_mysql_render_exact_canonical_limit_sql() -> None:
    (postgres,) = emitted_sql(POSTGRES_PREFIX + _relation_source("", "0007")).values()
    (mysql,) = emitted_sql(
        MYSQL_PREFIX + _relation_source("", "0007"), "mysql"
    ).values()

    assert postgres == (
        'SELECT\n    "id" AS "id"\nFROM "users"\nORDER BY\n    "id" ASC\nLIMIT 7'
    )
    assert (
        mysql
        == "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`\nFROM `users`\nORDER BY\n    `id` ASC\nLIMIT 7"
    )


def test_cli_text_and_json_v1_carry_limit_without_new_options(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    postgres_path = tmp_path / "postgres-limit.pietto"
    postgres_path.write_text(
        POSTGRES_PREFIX + _relation_source("", "10"),
        encoding="utf-8",
    )
    mysql_path = tmp_path / "mysql-limit.pietto"
    mysql_path.write_text(
        MYSQL_PREFIX + _relation_source("", "10"),
        encoding="utf-8",
    )

    assert cli.main(["emit-sql", str(postgres_path), "--dialect", "postgres"]) == 0
    text = capsys.readouterr()
    assert text.out.endswith('FROM "users"\nORDER BY\n    "id" ASC\nLIMIT 10;\n')
    assert text.err == ""

    assert (
        cli.main(
            [
                "emit-sql",
                str(mysql_path),
                "--dialect",
                "mysql",
                "--format",
                "json",
            ]
        )
        == 0
    )
    json_output = capsys.readouterr()
    document = json.loads(json_output.out)
    assert json_output.err == ""
    assert document["schema_version"] == 1
    assert document["artifacts"][0]["sql"].endswith(
        "FROM `users`\nORDER BY\n    `id` ASC\nLIMIT 10"
    )


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("operand", PROJECT_INVALID_LIMITS)
def test_project_check_and_emit_sql_report_one_limit_diagnostic(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    operand: str,
    target: str,
) -> None:
    # The same single PIE-S2307 as single-file check, never a traceback; the
    # no-JOIN downstream consumer of the invalid relation adds no cascade.
    root, line = _limit_project(tmp_path / "project", target, operand)
    rendered = f"main.pietto:{line}:11 PIE-S2307 error: {LIMIT_MESSAGE}\n"
    diagnostic = {
        "code": "PIE-S2307",
        "severity": "error",
        "message": LIMIT_MESSAGE,
        "location": {
            "path": "main.pietto",
            "line": line,
            "column": 11,
            "end_line": line,
            "end_column": 11 + len(operand),
        },
        "suggestion": None,
    }

    assert cli.main(["check", "--project", str(root)]) == 1
    text = capsys.readouterr()
    assert (text.out, text.err) == ("", rendered)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    document = json.loads(capsys.readouterr().out)
    assert (document["ok"], document["cli_errors"]) == (False, [])
    assert document["diagnostics"] == [{**diagnostic, "related_locations": []}]

    emit = _limit_emit_argv(root, target)
    assert cli.main([*emit, "--format", "text"]) == 1
    text = capsys.readouterr()
    assert (text.out, text.err) == ("", "pietto.sql-emission.v1 BLOCKED\n" + rendered)
    assert cli.main(emit) == 1
    output = capsys.readouterr()
    assert output.err == ""
    assert emission_public.decode_public(output.out.encode("utf-8")) == {
        "artifact": None,
        "blockers": [],
        "cli_errors": [],
        "diagnostics": [diagnostic],
        "format": "pietto.sql-emission.v1",
        "status": "BLOCKED",
    }


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_project_limit_boundaries_emit_valid_values_and_reject_overflow(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
) -> None:
    for value in ("0", "10", str(MAX_LIMIT)):
        root, _ = _limit_project(tmp_path / value, target, value)
        assert cli.main(["check", "--project", str(root)]) == 0
        assert capsys.readouterr().err == ""
        assert cli.main(_limit_emit_argv(root, target)) == 0
        document = emission_public.decode_public(
            capsys.readouterr().out.encode("utf-8")
        )
        assert document["status"] == "VERIFIED"
        assert document["sql"].endswith(f" LIMIT {value}")

    overflow = str(MAX_LIMIT + 1)
    root, line = _limit_project(tmp_path / "overflow", target, overflow)
    assert cli.main(["check", "--project", str(root)]) == 1
    assert capsys.readouterr().err == (
        f"main.pietto:{line}:11 PIE-S2307 error: {LIMIT_MESSAGE}\n"
    )


def _relation_source(prefix: str, limit: str | None) -> str:
    limit_clause = "" if limit is None else f"    order by id\n    limit {limit}\n"
    return (
        prefix + "query selected:\n"
        "    from users\n"
        "    select:\n"
        "        id\n" + limit_clause
    )


def _limit_project(root: Path, target: str, operand: str) -> tuple[Path, int]:
    """One explicit-module project over the probe's LIMIT source and contract."""
    fixture = probe.fixture(target, "O_result_limit", "zero")
    let = "    let n = 10\n" if operand == "n" else ""
    source = (
        fixture["source"].split("query result:", 1)[0]
        + f"query result:\n    from rows\n{let}    select:\n        record_id = id\n"
        + f"    order by record_id\n    limit {operand}\n"
        + "query downstream:\n    from result\n    select:\n        record_id\n"
    )
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(probe.CONFIG, encoding="utf-8")
    (root / "main.pietto").write_text(source, encoding="utf-8")
    (root / "contract.json").write_text(fixture["contract"], encoding="utf-8")
    return root, source.splitlines().index(f"    limit {operand}") + 1


def _limit_emit_argv(root: Path, target: str) -> list[str]:
    return [
        "emit-sql",
        "--project",
        str(root),
        "--module",
        "main.pietto",
        "--kind",
        "query",
        "--name",
        "result",
        "--dialect",
        target,
        "--emission-contract",
        "contract.json",
    ]
