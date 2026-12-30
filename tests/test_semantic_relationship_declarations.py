from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
from typing import Any

import pytest

import pietto.cli as cli

from _pietto_semantic_expressions import diagnostics, emitted_sql
from _pietto_semantic_relationship_rows import CANONICAL, ROWS


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase62-slice2-relationship-declaration-identity-endpoint-roles-module-local-resolution-construction-states-v1.md"
)

SPEC_HEADINGS = (
    "Answer And Exact Owner",
    "Starting Authority",
    "Frozen Reader And Changed-path Closure",
    "Existing Semantic And Project Authority",
    "Private Carriers And Identity Laws",
    "Module Ownership Endpoint Roles And Resolution",
    "Construction States Completeness And Ordering",
    "Implementation Boundary And Non-goals",
    "Focused Assurance",
    "Compatibility And Production Delta",
    "Later-owner Boundaries",
    "Slice 3 Handoff",
    "Review And Repair Accounting",
    "Gate Lifecycle And Publication",
)


def _located(diagnostics: tuple[Any, ...]) -> list[tuple[str, str, int, int]]:
    return [
        (item.code, item.message, item.location.line, item.location.column)
        for item in diagnostics
    ]


def test_contract_locks_slice_owner_non_goals_handoff_and_gate() -> None:
    document = SPEC.read_text(encoding="utf-8")
    assert (
        tuple(
            line.removeprefix("## ")
            for line in document.splitlines()
            if line.startswith("## ")
        )
        == SPEC_HEADINGS
    )
    normalized = " ".join(document.split())
    for evidence in (
        "998eaa5655bbe64d4ae13b8ac03f413ce84343ff",
        "d3a698a3a4916cac39a0852bb43ef4243876b18e",
        "33463294917",
        "existing public RelationshipSemanticInfo != private Project relationship occurrence",
        "relationship declaration occurrence != endpoint occurrence",
        "endpoint local role/name != endpoint identity",
        "CONCRETE UNKNOWN DEFERRED BLOCKED AMBIGUOUS",
        "deterministic order != semantic identity",
        "field correspondences",
        "UNIQUE/key semantics",
        "value FD engine",
        "grain",
        "referential coverage/cardinality",
        "relationship paths/fanout",
        "authored JOIN syntax/use",
        "Project IR JOIN region",
        "multi-fact alignment",
        "relationship import/export",
        "public relationship schema",
        "Phase 62 Slice 3 — Exact Field Correspondences, ON/WHERE Separation, Equality/Null Behavior, And Constraint-Scope Boundary",
        "Add Phase 62 relationship identity foundation",
        "PASS — PHASE62_SLICE2_RELATIONSHIP_DECLARATION_IDENTITY_ENDPOINT_ROLES_MODULE_LOCAL_RESOLUTION_CONSTRUCTION_STATES_END_TO_END",
    ):
        assert evidence in normalized


_MODERN_PREDICATE_INPUTS = """shape Item:
    id: Int
    owner_id: Int
    item_key = unique(id)
shape Owner:
    id: Int
    status: Text | None
    owner_key = unique(id)
source items: Item = postgres.table("shop.items")
source owners: Owner = postgres.table("shop.owners")
relationship ActiveOwner(item: Item, owner: Owner):
    item.owner_id == owner.id and owner.status == "active"
"""


def _checked(source: str) -> SimpleNamespace:
    """`check`'s diagnostics of one source (the public half of a SemanticResult)."""
    return SimpleNamespace(diagnostics=diagnostics(source))


def _project_nullability(source: str, relation: str) -> list[tuple[str, str]]:
    """The columns of one relation from `explain --project`."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
        )
        (root / "main.pietto").write_text(source, encoding="utf-8")
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            cli.main(["explain", "--project", str(root), "--format", "json"])
    (found,) = (
        item
        for item in json.loads(stdout.getvalue())["relations"]
        if item["name"] == relation
    )
    return [(column["name"], column["nullability"]) for column in found["columns"]]


def test_modern_predicate_normalization_keeps_actual_join_occurrences_and_sql(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (
        _MODERN_PREDICATE_INPUTS
        + """query result:
    let base = items
    from base
    let buyer = owners
    left join buyer on ActiveOwner(base, buyer)
    select:
        item_id = base.id
        owner_id = buyer.id
        accepted = coalesce(ActiveOwner(base, buyer), False)
"""
    )
    result = _checked(text)
    assert result.diagnostics == ()
    assert dict(_project_nullability(text, "result"))["owner_id"] == "nullable"
    path = tmp_path / "joined.pietto"
    path.write_text(text, encoding="utf-8")
    assert cli.main(["explain", str(path), "--format=json"]) == 0
    output = capsys.readouterr().out
    assert "shop.items" not in output and "shop.owners" not in output
    assert '"active"' not in output
    (relation,) = json.loads(output)["metadata"]["relations"]
    assert relation["input"] == {"name": "items", "kind": "source"}
    (join,) = relation["joins"]
    reads = join["condition"]["field_leaves"]
    assert [(read["input"], read["field"]) for read in reads] == [
        (0, "owner_id"),
        (1, "id"),
        (1, "status"),
    ]
    for read in reads:
        at = read["location"]
        assert at["line"] == join["location"]["line"]
        line = text.splitlines()[at["line"] - 1]
        assert (
            line[at["column"] - 1 : at["end_column"] - 1] == "ActiveOwner(base, buyer)"
        )
    emitted = [
        emitted_sql(source)
        for source in (
            text,
            text.replace(
                "ActiveOwner(base, buyer)",
                '(base.owner_id == buyer.id and buyer.status == "active")',
            ),
        )
    ]
    assert emitted[0] == emitted[1]
    assert '"shop"."items"' in emitted[0]["result"]
    assert '"shop"."owners"' in emitted[0]["result"]


@pytest.mark.parametrize("context", ("on", "where"))
def test_required_predicate_equalities_protect_fanout_without_fabricating_legacy_facts(
    context: str,
) -> None:
    joining = (
        "left join buyer on ActiveOwner(items, buyer)"
        if context == "on"
        else "cross join buyer\n    where ActiveOwner(items, buyer)"
    )
    result = _checked(
        _MODERN_PREDICATE_INPUTS
        + f"""query result:
    from items
    let buyer = owners
    {joining}
    select:
        n = count(items.id)
"""
    )
    assert result.diagnostics == ()


@pytest.mark.parametrize(
    "condition",
    (
        "ActiveOwner(items, buyer) or False",
        "not ActiveOwner(items, buyer)",
        "coalesce(ActiveOwner(items, buyer), False)",
        "ActiveOwner(items, buyer) if items.id > 0 else False",
    ),
)
def test_nonmandatory_calls_do_not_gain_key_proofs(
    condition: str,
) -> None:
    result = _checked(
        _MODERN_PREDICATE_INPUTS
        + f"""query result:
    from items
    let buyer = owners
    left join buyer on {condition}
    select:
        n = count(items.id)
"""
    )
    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2381"]


@pytest.mark.parametrize("order", ((0, 1, 2, 3), (3, 2, 1, 0), (2, 0, 3, 1)))
def test_predicate_composite_key_uses_all_calls_and_alternative_determinants(
    order: tuple[int, ...],
) -> None:
    source = """shape Seed:
    id: Int
    seed_key = unique(id)
shape Pair:
    x: Int
    y: Int
    pair_key = unique(x, y)
source seeds: Seed = postgres.table("seeds")
source pairs: Pair = postgres.table("pairs")
relationship MatchX(seed: Seed, pair: Pair):
    seed.id == pair.x
relationship MatchY(seed: Seed, pair: Pair):
    seed.id == pair.y
query result:
    from seeds
    let alternative = seeds
    cross join alternative
    let other = seeds
    cross join other
    let pair = pairs
    inner join pair on MatchX(seeds, pair) and MatchX(alternative, pair) and MatchY(other, pair) and MatchX(alternative, pair)
    select:
        n = count(alternative.id + other.id)
"""
    conditions = (
        "MatchX(seeds, pair)",
        "MatchX(alternative, pair)",
        "MatchY(other, pair)",
        "MatchX(alternative, pair)",
    )
    source = source.replace(
        " and ".join(conditions), " and ".join(conditions[index] for index in order)
    )
    result = _checked(source)
    assert result.diagnostics == ()
    partial = _checked(
        source.replace(
            " and ".join(conditions[index] for index in order),
            " and ".join(conditions[index] for index in order if index != 2),
        )
    )
    assert [diagnostic.code for diagnostic in partial.diagnostics] == ["PIE-S2381"]


def test_from_alias_reads_through_let_grouping_satisfying_and_ir() -> None:
    checked_source = (
        _MODERN_PREDICATE_INPUTS
        + """query result:
    let chosen = items
    from chosen
    let group_key = chosen.id
    where chosen.id > 0
    group by:
        group_key
    select:
        id = chosen.id
        n = count()
    having:
        n > 0
    order by:
        id
"""
    )
    result = _checked(checked_source)
    assert result.diagnostics == ()
    assert '"shop"."items"' in emitted_sql(checked_source)["result"]


def test_where_and_select_predicate_wrappers_keep_all_value_occurrences() -> None:
    result = _checked(
        _MODERN_PREDICATE_INPUTS
        + """query result:
    from items
    let buyer = owners
    left join buyer on ActiveOwner(items, buyer)
    where ActiveOwner(items, buyer) or not ActiveOwner(items, buyer)
    select:
        accepted = coalesce(ActiveOwner(items, buyer), False)
        conditional = ActiveOwner(items, buyer) if items.id > 0 else None
"""
    )
    assert result.diagnostics == ()


def test_modern_multi_join_predicates_keep_accumulated_left_occurrences() -> None:
    checked_source = """shape Order:
    id: Int
    customer_id: Int
    order_key = unique(id)
shape Customer:
    id: Int
    status: Text | None
    region_id: Int | None
    customer_key = unique(id)
shape Region:
    id: Int
    name: Text
    region_key = unique(id)
source orders: Order = postgres.table("shop.orders")
source customers: Customer = postgres.table("shop.customers")
source regions: Region = postgres.table("shop.regions")
relationship ActiveOrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id and customer.status == "active"
relationship CustomerRegion(customer: Customer, region: Region):
    customer.region_id == region.id
query order_customers:
    from orders
    let buyer = customers
    left join buyer on ActiveOrderCustomer(orders, buyer)
    let region = regions
    left join region on CustomerRegion(buyer, region)
    select:
        order_id = orders.id
        customer_id = buyer.id
        region_name = region.name
"""
    result = _checked(checked_source)
    assert result.diagnostics == ()
    assert _project_nullability(checked_source, "order_customers") == [
        ("order_id", "non_null"),
        ("customer_id", "nullable"),
        ("region_name", "nullable"),
    ]
    sql = emitted_sql(checked_source)["order_customers"]
    assert sql.count("LEFT JOIN") == 2
    assert "'active'" in sql


@pytest.mark.parametrize("reversed_calls", (False, True))
def test_predicate_dependency_cycle_cannot_borrow_same_relation_occurrence(
    reversed_calls: bool,
) -> None:
    calls: tuple[str, ...] = ("Same(first, second)", "Same(second, first)")
    if reversed_calls:
        calls = tuple(reversed(calls))
    result = _checked(
        """shape Row:
    id: Int
    row_key = unique(id)
source rows: Row = postgres.table("rows")
relationship Same(a: Row, b: Row):
    a.id == b.id
query result:
    from rows
    let first = rows
    cross join first
    let second = rows
    inner join second on """
        + " and ".join(calls)
        + """
    select:
        n = count(rows.id)
"""
    )
    assert [item.code for item in result.diagnostics] == ["PIE-S2381"]


def test_modern_join_satisfying_resolves_a_let_renamed_group_key() -> None:
    checked_source = (
        _MODERN_PREDICATE_INPUTS
        + """query result:
    let chosen = items
    from chosen
    let buyer = owners
    left join buyer on ActiveOwner(chosen, buyer)
    let grouped_id = chosen.id
    group by:
        grouped_id
    select:
        key = chosen.id
        n = count()
    having:
        key > 0 and n > 0
"""
    )
    result = _checked(checked_source)
    assert result.diagnostics == ()
    assert "result" in emitted_sql(checked_source)


@pytest.mark.parametrize("with_join", (False, True))
def test_modern_from_alias_separates_sql_binding_and_relation_identity(
    with_join: bool,
) -> None:
    join = (
        "    let buyer = owners\n    left join buyer on ActiveOwner(base, buyer)\n"
        if with_join
        else ""
    )
    checked_source = (
        _MODERN_PREDICATE_INPUTS
        + "query q:\n    let base = items\n    from base\n"
        + join
        + "    select:\n        id = base.id\n"
    )
    result = _checked(checked_source)
    assert result.diagnostics == ()
    sql = emitted_sql(checked_source)["q"]
    assert 'FROM "shop"."items" AS "base"' in sql
    assert '"base"."id"' in sql


@pytest.mark.parametrize("window", (None, "inline", "named"))
def test_modern_alias_grouped_let_order_and_window_keep_actual_field_owner(
    window: str | None,
) -> None:
    window_item = (
        ""
        if window is None
        else "        rn = row_number() window ordered\n"
        if window == "named"
        else "        rn = row_number() window(order by grouped_id)\n"
    )
    declaration = (
        "    let ordered = window(order by grouped_id)\n" if window == "named" else ""
    )
    checked_source = (
        _MODERN_PREDICATE_INPUTS
        + """query q:
    let base = items
    from base
    let grouped_id = base.id
"""
        + declaration
        + """    group by:
        grouped_id
    select:
        id = base.id
        n = count()
"""
        + window_item
        + "    order by:\n        grouped_id\n"
    )
    result = _checked(checked_source)
    assert result.diagnostics == ()
    assert 'FROM "shop"."items" AS "base"' in emitted_sql(checked_source)["q"]


@pytest.mark.parametrize("projection", ("id", "rows.id"))
def test_modern_input_role_ambiguity_includes_default_derived_output_names(
    projection: str,
) -> None:
    result = _checked(
        """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
source id: Row = postgres.table("other_rows")
query base:
    from rows
    select:
        """
        + projection
        + """
query q:
    from base
    let chosen = id
    cross join chosen
    select:
        value = base.id
"""
    )
    assert [(item.code, item.message) for item in result.diagnostics] == [
        ("PIE-S2604", "Ambiguous relation or scalar name: id")
    ]


@pytest.mark.parametrize("placement", ("absent", "before", "after"))
def test_unrelated_shape_fields_do_not_change_row_predicate_argument_binding(
    placement: str,
) -> None:
    unused = "shape Unused:\n    rows: Int\n"
    source = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
relationship Positive(row: Row):
    row.id > 0
query q:
    from rows
    let accepted = Positive(rows)
    select:
        ok = accepted
"""
    if placement == "before":
        source = unused + source
    elif placement == "after":
        source += unused
    result = _checked(source)
    assert result.diagnostics == ()
    assert emitted_sql(source) == emitted_sql(source.replace(unused, ""))


@pytest.mark.parametrize("before", ("from", "join"))
def test_scalar_query_let_cannot_move_across_an_input_boundary(before: str) -> None:
    body = (
        "    let value = 1\n    from items\n"
        if before == "from"
        else "    from items\n    let value = 1\n    let buyer = owners\n    cross join buyer\n"
    )
    result = _checked(
        _MODERN_PREDICATE_INPUTS
        + "query q:\n"
        + body
        + "    select:\n        out = value\n"
    )
    assert [(item.code, item.message) for item in result.diagnostics] == [
        (
            "PIE-S2604",
            "A row-value let must follow FROM and every JOIN and precede WHERE",
        )
    ]


@pytest.mark.parametrize("argument", ("future", "Missing()"))
def test_failed_predicate_on_keeps_real_errors_and_no_join_facts(argument: str) -> None:
    source = (
        _MODERN_PREDICATE_INPUTS
        + f"""query q:
    from items
    let current = owners
    inner join current on ActiveOwner(items, {argument}) and Missing()
    let future = owners
    inner join future on items.owner_id == future.id
    select:
        id = items.id
"""
    )
    result = _checked(source)
    unavailable = (
        "Unavailable row argument for relationship ActiveOwner parameter owner"
    )
    missing = "Unknown function: Missing"
    expected = (
        [("PIE-S2604", unavailable, 16, 46), ("PIE-S2103", missing, 16, 58)]
        if argument == "future"
        else [
            ("PIE-S2103", missing, 16, 46),
            ("PIE-S2604", unavailable, 16, 46),
            ("PIE-S2103", missing, 16, 61),
        ]
    )
    assert _located(result.diagnostics) == expected


def test_failed_predicates_preserve_occurrences_and_invalid_body_order() -> None:
    source = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
relationship Broken(row: Row):
    row.missing > 0
query q:
    from rows
    let n = 1
    let answer = Broken(n + Missing()) and Broken(rows) and Missing()
    select:
        id = rows.id
"""
    result = _checked(source)
    refused = "Relationship predicate Broken has no unambiguous checked declaration"
    assert _located(result.diagnostics) == [
        ("PIE-S2604", "Unknown relationship parameter field: row.missing", 5, 5),
        ("PIE-S2604", refused, 9, 18),
        ("PIE-S2103", "Unknown function: Missing", 9, 29),
        ("PIE-S2604", refused, 9, 44),
        ("PIE-S2103", "Unknown function: Missing", 9, 61),
    ]


def test_failed_predicate_cannot_read_a_hidden_semi_join_row() -> None:
    result = _checked(
        _MODERN_PREDICATE_INPUTS
        + """query q:
    from items
    let hidden = owners
    where any(items.owner_id == hidden.id for hidden in hidden)
    let current = owners
    inner join current on ActiveOwner(items, hidden)
    select:
        id = items.id
"""
    )
    assert _located(result.diagnostics) == [
        (
            "PIE-S2604",
            "Unavailable row argument for relationship ActiveOwner parameter owner",
            18,
            46,
        )
    ]


def test_failed_predicate_identity_survives_a_written_def_argument() -> None:
    result = _checked("""shape Row:
    id: Int
source rows: Row = postgres.table("rows")
relationship Same(a: Row, b: Row):
    a.id == b.id
def Identity(value: Bool) -> Bool:
    return value
query q:
    from rows
    let n = None
    where Identity(Same(rows, n + Missing()) and n > 0) and Missing()
    select:
        id = rows.id
""")
    assert _located(result.diagnostics) == [
        (
            "PIE-S2604",
            "Unavailable row argument for relationship Same parameter b",
            11,
            31,
        ),
        ("PIE-S2103", "Unknown function: Missing", 11, 35),
        (
            "PIE-S2105",
            "Invalid operands for operator >: comparison with null is never true",
            11,
            50,
        ),
        ("PIE-S2103", "Unknown function: Missing", 11, 61),
    ]


def test_failed_predicate_aggregate_argument_keeps_its_scanned_child_error() -> None:
    result = _checked("""shape Row:
    id: Int
source rows: Row = postgres.table("rows")
relationship Same(a: Row, b: Row):
    a.id == b.id
query q:
    from rows
    select:
        total = sum(Same(1 + Missing(), 2))
""")
    assert _located(result.diagnostics) == [
        (
            "PIE-S2315",
            # A failed relationship call has no type: no way, as the message says.
            "Aggregate function sum takes a field, fields and number literals joined by `+`, `-` and `*`, `Float(...)` of these, or a conditional of these, of an Int, Float, Decimal or Duration type; the argument has no type, and no sum of it exists yet",
            9,
            17,
        ),
        (
            "PIE-S2604",
            "Unavailable row argument for relationship Same parameter a",
            9,
            26,
        ),
        ("PIE-S2103", "Unknown function: Missing", 9, 30),
        (
            "PIE-S2604",
            "Unavailable row argument for relationship Same parameter b",
            9,
            41,
        ),
    ]


def test_failed_predicate_row_argument_is_no_scalar_read_or_let_dependency() -> None:
    ambiguous = _checked("""shape Row:
    id: Int
source rows: Row = postgres.table("rows")
relationship Positive(row: Row):
    row.id > 0
query q:
    from rows
    let other = rows
    inner join other on True
    where Positive(id) and Missing()
    select:
        id = rows.id
""")
    assert _located(ambiguous.diagnostics) == [
        (
            "PIE-S2604",
            "Unavailable row argument for relationship Positive parameter row",
            10,
            20,
        ),
        ("PIE-S2103", "Unknown function: Missing", 10, 28),
    ]
    itself = _checked(
        _MODERN_PREDICATE_INPUTS
        + """query q:
    from items
    let a = ActiveOwner(items, a)
    select:
        id = items.id
        flag = a
"""
    )
    assert _located(itself.diagnostics) == [
        (
            "PIE-S2604",
            "Unavailable row argument for relationship ActiveOwner parameter owner",
            15,
            32,
        )
    ]


_FAILED_ANY = (
    "any(ActiveOwner(items, candidate.id + Missing()) and items.id > 0 "
    "for candidate in owners)"
)
# Each query body after `from items`, with the ANY line and the columns of the
# rejected call's complex row argument and of the real unknown call inside it.
_FAILED_ANY_QUERIES = {
    "on": (
        "    let buyer = owners\n"
        f"    inner join buyer on {_FAILED_ANY}\n"
        "    select:\n"
        "        id = items.id\n",
        (16, 48, 63),
    ),
    "where": (
        f"    where {_FAILED_ANY}\n    select:\n        id = items.id\n",
        (15, 34, 49),
    ),
    "select": (
        f"    select:\n        id = items.id\n        ok = {_FAILED_ANY}\n",
        (17, 37, 52),
    ),
    "let": (
        f"    let ok = {_FAILED_ANY}\n"
        "    select:\n"
        "        id = items.id\n"
        "        flag = ok\n",
        (15, 37, 52),
    ),
    "joined_where": (
        "    let buyer = owners\n"
        "    inner join buyer on ActiveOwner(items, buyer)\n"
        f"    where {_FAILED_ANY}\n"
        "    select:\n"
        "        id = items.id\n",
        (17, 34, 49),
    ),
}


@pytest.mark.parametrize("placement", tuple(_FAILED_ANY_QUERIES))
def test_failed_predicate_in_any_keeps_real_errors_without_scalar_cascade(
    placement: str,
) -> None:
    body, (line, argument, missing) = _FAILED_ANY_QUERIES[placement]
    result = _checked(_MODERN_PREDICATE_INPUTS + "query q:\n    from items\n" + body)
    assert _located(result.diagnostics) == [
        (
            "PIE-S2604",
            "Unavailable row argument for relationship ActiveOwner parameter owner",
            line,
            argument,
        ),
        ("PIE-S2103", "Unknown function: Missing", line, missing),
    ]


_TABLE_ROW_BODY = """table owner_rows:
    from owners
    select:
        id
        {target}
query q:
    from items
    {reader}
    select:
        id = items.id
        {own}
query ranked:
    from items
    select:
        id
        {other}
"""
_TABLE_ROW_UNAVAILABLE = (
    "Unavailable row argument for relationship ActiveOwner parameter owner: "
    "no column status"
)
# Each reader passes the same-file table `owner_rows`, which has no `status`
# column, as the Owner row on line 20, with what the file reports without a
# window.
_TABLE_ROW_READERS = {
    "on": (
        "left join owner_rows on ActiveOwner(items, owner_rows)",
        [("PIE-S2604", _TABLE_ROW_UNAVAILABLE, 20, 48)],
    ),
    "any": (
        "where any(ActiveOwner(items, candidate) for candidate in owner_rows)",
        [("PIE-S2604", _TABLE_ROW_UNAVAILABLE, 20, 34)],
    ),
}
# A selected window in the table the call reads (line 17), in the reader's own
# query (line 23) or in an unrelated query (line 28).
_TABLE_ROW_WINDOWS = {
    "target": ("target", "n = row_number() window(order by id)"),
    "own": ("own", "n = row_number() window(order by items.id)"),
    "other": ("other", "n = row_number() window(order by id)"),
}


def _table_row_source(reader: str, slot: str = "", text: str = "") -> str:
    slots: dict[str, str] = dict.fromkeys(("target", "own", "other"), "# no window")
    if slot:
        slots[slot] = text
    return _MODERN_PREDICATE_INPUTS + _TABLE_ROW_BODY.format(
        reader=_TABLE_ROW_READERS[reader][0], **slots
    )


@pytest.mark.parametrize("window", tuple(_TABLE_ROW_WINDOWS))
@pytest.mark.parametrize("reader", tuple(_TABLE_ROW_READERS))
def test_failed_predicate_reports_alike_beside_a_selected_window(
    reader: str, window: str
) -> None:
    expected = _TABLE_ROW_READERS[reader][1]
    control = _checked(_table_row_source(reader))
    assert _located(control.diagnostics) == expected
    result = _checked(_table_row_source(reader, *_TABLE_ROW_WINDOWS[window]))
    assert _located(result.diagnostics) == expected


def test_failed_predicate_in_a_window_argument_keeps_both_errors() -> None:
    result = _checked(
        _table_row_source(
            "any",
            "other",
            "n = lag(ActiveOwner(items, owner_rows)) window(order by id)",
        )
    )
    assert _located(result.diagnostics) == [
        ("PIE-S2604", _TABLE_ROW_UNAVAILABLE, 20, 34),
        # `ranked` reads no `owner_rows` row at all.
        (
            "PIE-S2604",
            "Unavailable row argument for relationship ActiveOwner parameter owner",
            28,
            36,
        ),
    ]


@pytest.mark.parametrize(
    "command",
    (
        ("check",),
        ("emit-sql", "--dialect", "postgres"),
        ("emit-sql", "--dialect", "mysql"),
        ("explain",),
    ),
)
def test_failed_predicate_beside_a_window_reports_in_each_command(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], command: tuple[str, ...]
) -> None:
    from pietto import cli

    path = tmp_path / "main.pietto"
    path.write_text(
        _table_row_source("on", *_TABLE_ROW_WINDOWS["other"]), encoding="utf-8"
    )
    assert cli.main([command[0], str(path), *command[1:]]) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == f"{path}:20:48 PIE-S2604 error: {_TABLE_ROW_UNAVAILABLE}\n"


def test_failed_predicate_beside_a_window_reports_in_a_legacy_flat_project(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(
        _table_row_source("on", *_TABLE_ROW_WINDOWS["other"]), encoding="utf-8"
    )
    assert cli.main(["check", "--project", str(tmp_path)]) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == (
        "main.pietto:20:26 PIE-S2334 error: JOIN owner_rows: a schema_version = 1 "
        "project has no JOIN in the current syntax; set schema_version = 2 to "
        "check it.\n"
    )


@pytest.mark.parametrize("name", tuple(ROWS))
def test_a_table_or_query_row_binds_a_relationship_by_field_name(name: str) -> None:
    """Each parameter field needs an output column of its name and type, after
    alias expansion and with an enum's own declaration, which is never None
    unless the field may be; extra columns are ignored. A source's row still
    needs the parameter's shape, and a shape's `unique` is no key of a
    query's rows: only a grouped query's GROUP BY key is (B14)."""
    source, expected = ROWS[name]
    assert _located(_checked(source).diagnostics) == expected


def test_a_left_joined_query_row_keeps_its_nullability_and_identity() -> None:
    result = _checked(CANONICAL)
    assert result.diagnostics == ()
    # A LEFT JOIN's row may be None, whatever the parameter shape says.
    assert dict(_project_nullability(CANONICAL, "result"))["region_id"] == "nullable"


def test_relationship_composition_binds_each_occurrence_in_the_callers_order() -> None:
    source = """shape Order:
    id: Int
    customer_id: Int
    order_key = unique(id)
source orders: Order = postgres.table("shop.orders")
relationship pair(a: Order, b: Order): same(a, b) and earlier(b, a)
relationship earlier(x: Order, y: Order): x.id < y.id
relationship same(x: Order, y: Order): x.customer_id == y.customer_id
query pairs:
    from orders
    let other = orders
    inner join other on pair(orders, other)
    select id = orders.id, other_id = other.id, self_pair = pair(other, other)
"""
    flat = source.replace(
        "same(a, b) and earlier(b, a)", "a.customer_id == b.customer_id and b.id < a.id"
    )
    assert emitted_sql(source) == emitted_sql(flat)
    assert _project_nullability(source, "pairs") == _project_nullability(flat, "pairs")


def test_relationship_composition_keeps_scalar_and_row_calls_distinct() -> None:
    source = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
def test(x: Int) -> Bool | None: return x > 0
relationship test(x: Row): x.id < 10
relationship valid(a: Row): test(a) and test(a.id)
query q:
    from rows
    select accepted = valid(rows)
"""
    assert emitted_sql(source) == emitted_sql(source.replace("test(a)", "a.id < 10"))


@pytest.mark.parametrize(
    ("expression", "error"),
    (
        ("related(a)", "expected 2"),
        ("related(a, a)", "different shape identity"),
        ("related(a, b.id)", "row parameter"),
        ("related(a, owners)", "row parameter"),
        ("outer(a, b)", "cycle"),
    ),
)
def test_relationship_composition_checks_unused_declarations(
    expression: str, error: str
) -> None:
    source = _MODERN_PREDICATE_INPUTS + (
        "relationship related(x: Item, y: Owner): ActiveOwner(x, y)\n"
        f"relationship outer(a: Item, b: Owner): {expression}\n"
    )
    found = diagnostics(source)
    assert found[0].code == "PIE-S2604"
    assert error in found[0].message
    assert found[0].location.line == len(source.splitlines())


@pytest.mark.parametrize(
    ("count", "body", "limit"),
    (
        (65, "p{i}(a)", "64"),
        (10, "p{i}(a) and p{i}(a)", "1000"),
        (34, "not not p{i}(a)", "64"),
    ),
)
def test_relationship_composition_is_bounded_before_copying(
    count: int, body: str, limit: str
) -> None:
    source = "shape Row:\n    id: Int\nrelationship p0(a: Row): a.id > 0\n" + "".join(
        f"relationship p{i + 1}(a: Row): {body.format(i=i)}\n" for i in range(count - 1)
    )
    found = diagnostics(source)
    assert found[0].code == "PIE-S2604"
    assert limit in found[0].message


def test_composition_refuses_a_row_forwarded_through_a_scalar_def() -> None:
    source = """shape Row:
    id: Int
def ident(x: Int) -> Int: return x
relationship positive(a: Row): a.id > 0
relationship invalid(a: Row): positive(ident(a))
"""
    (error,) = diagnostics(source)
    assert error.code == "PIE-S2604"
    assert "row parameter" in error.message


@pytest.mark.parametrize(("count", "limit"), ((200, "100000"), (1, "8 MiB")))
def test_composition_charges_repeated_calls_and_their_row_names(
    count: int, limit: str
) -> None:
    # p7 has 511 nodes and 128 field reads. A single long alias can exhaust
    # the text budget without approaching the cumulative node limit.
    name = "rows" if count > 1 else "r" * 65537
    source = (
        "shape Row:\n    id: Int\n"
        + f'source {name}: Row = postgres.table("rows")\n'
        + "relationship p0(a: Row): a.id > 0\n"
        + "".join(
            f"relationship p{i + 1}(a: Row): p{i}(a) and p{i}(a)\n" for i in range(7)
        )
        + f"query q:\n    from {name}\n    select:\n"
        + "".join(f"        value{i} = p7({name})\n" for i in range(count))
    )
    (error,) = diagnostics(source)
    assert error.code == "PIE-S2604"
    assert limit in error.message


def test_composition_reports_inner_field_errors_once_in_the_declaring_scope() -> None:
    source = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
relationship pos(x: Row): x.missing < 10
relationship valid(a: Row): pos(a) and pos(a)
query q:
    from rows
    select accepted = valid(rows)
"""
    assert [(e.code, e.location.line, e.message) for e in diagnostics(source)] == [
        ("PIE-S2604", 4, "Unknown relationship parameter field: x.missing"),
        ("PIE-S2604", 5, "Cannot compose invalid relationship pos"),
    ]


def test_composition_charges_repeated_bindings_of_a_long_formal_name() -> None:
    role = "r" * 65537
    source = (
        "shape Row:\n    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "relationship pos(a: Row): a.id > 0\n"
        f"relationship valid({role}: Row): pos({role})\n"
        "query q:\n    from rows\n    select:\n"
        + "".join(f"        flag{i} = valid(rows)\n" for i in range(128))
    )
    (error,) = diagnostics(source)
    assert error.code == "PIE-S2604"
    assert "8 MiB" in error.message
