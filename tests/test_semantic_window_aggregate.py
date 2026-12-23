"""Aggregate windows (sum, count, avg, min, max over a window) as `pietto check`,
`explain` and `emit-sql` report them.

The aggregate-window analyses and their order bindings have no public output;
explain's projection types and nullability are their public result contract.
"""

from pathlib import Path

import pytest

from _pietto_cli_public import Run, check, emit_sql, run
from _pietto_semantic_messages import aggregate_argument

SOURCE = """shape Row:
    id: Int
    value: Int
source rows: Row = postgres.table("rows")
table totals:
    from rows
    select:
        running = sum(value) window(order by id)
        all_rows = count() window()
"""
TOTALS = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
table totals:
    from rows
"""


def _found(result: Run) -> list[tuple[str, str, int, int]]:
    return [
        (
            item["code"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in result.json["diagnostics"]
    ]


def _projections(directory: Path, text: str) -> list[tuple[str, str, str]]:
    """Check is clean; explain's projections as (name, type, nullability)."""
    checked = check(directory, text)
    assert (checked.code, checked.json["diagnostics"]) == (0, [])
    explained = run("explain", "main.pietto", "--format", "json", cwd=directory)
    assert explained.code == 0
    return [
        (item["name"], item["type"]["name"], item["type"]["nullability"])
        for relation in explained.json["metadata"]["relations"]
        for item in relation["projections"]
    ]


@pytest.mark.parametrize("window_first", (True, False))
def test_grouped_window_sees_complete_string_agg_inputs_regardless_of_select_order(
    tmp_path, window_first: bool
) -> None:
    picked = "        picked = first_value(summary) window(order by category)\n"
    summary = '        summary = string_agg(label, ",", order by id)\n'
    source = (
        "shape Row:\n    id: Int\n    category: Int\n    label: Text\n"
        'source rows: Row = postgres.table("rows")\n'
        "table totals:\n    from rows\n    group by category\n    select:\n"
        "        category\n" + (picked + summary if window_first else summary + picked)
    )
    projections = _projections(tmp_path, source)
    assert ("picked", "Text", "nullable") in projections
    assert ("summary", "Text", "nullable") in projections


def test_aggregate_windows_reuse_ordinary_result_contracts_and_allow_default_frames(
    tmp_path,
):
    assert _projections(tmp_path, SOURCE) == [
        ("running", "Int", "nullable"),
        ("all_rows", "Int", "non_null"),
    ]


@pytest.mark.parametrize(
    ("call", "result"),
    (
        ("sum(value)", ("Int", "nullable")),
        ("count()", ("Int", "non_null")),
        ("count(value)", ("Int", "non_null")),
        ("avg(value)", ("Float", "nullable")),
        ("min(value)", ("Int", "nullable")),
        ("max(value)", ("Int", "nullable")),
    ),
)
def test_every_admitted_aggregate_window_reuses_the_ordinary_result_contract(
    tmp_path, call, result
):
    source = (
        'shape Row:\n    id: Int\n    value: Int\nsource rows: Row = postgres.table("rows")\n'
        f"table totals:\n    from rows\n    select:\n        value = {call} window(order by id)\n"
    )
    assert _projections(tmp_path, source) == [("value", *result)]


@pytest.mark.parametrize(
    "call",
    (
        "sum()",
        "avg()",
        "min()",
        "max()",
        'sum("x")',
        "sum(id) ignore nulls",
        "avg(id) from last",
    ),
)
def test_bad_aggregate_window_arguments_and_modifiers_remain_rejected(tmp_path, call):
    source = TOTALS + f"    select:\n        value = {call} window(order by id)\n"
    assert check(tmp_path, source).codes == ["PIE-S2104"]


@pytest.mark.parametrize(
    ("bound", "codes"),
    (
        ("9223372036854775807", []),
        ("9223372036854775808", ["PIE-S2104"]),
    ),
)
def test_aggregate_window_frame_bounds_keep_the_shared_signed_int64_contract(
    tmp_path, bound, codes
):
    source = TOTALS + (
        "    select:\n"
        f"        value = sum(id) window(order by id rows between {bound} preceding"
        " and current row)\n"
    )
    assert check(tmp_path, source).codes == codes


def test_aggregate_window_in_a_hidden_qualify_keeps_the_selected_outputs(tmp_path):
    source = TOTALS + (
        "    select:\n        id\n    qualify:\n"
        "        sum(id) window(order by id rows between 1 preceding and current row) > 0\n"
    )
    assert _projections(tmp_path, source) == [("id", "Int", "non_null")]


def test_aggregate_window_keeps_single_file_admission_and_ordinary_let_contracts(
    tmp_path,
):
    source = TOTALS + (
        "    let shifted = id + 1\n"
        "    select:\n        value = sum(shifted) window(order by id)\n"
    )
    assert _projections(tmp_path, source) == [("value", "Int", "nullable")]
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    project = run("check", "--project", ".", "--format", "json", cwd=tmp_path)
    assert (project.code, _found(project)) == (
        1,
        [
            (
                "PIE-S2103",
                "Unsupported window computation for function sum: argument must "
                "be a direct field in a project",
                8,
                17,
            )
        ],
    )


@pytest.mark.parametrize(
    ("body", "codes"),
    (
        # A window's `min` or `max` reads no `let:` name (PIE-S2104), as in a
        # project, although an ordinary `min(alias)` does (PL.48 (3)).
        (
            "    let alias = id\n    select:\n        value = min(alias) window(order by id)\n",
            ["PIE-S2104"],
        ),
        # As in every window: a key may name a `let` computed from input fields.
        (
            "    let shifted = id + 1\n"
            "    select:\n        value = sum(id) window(order by shifted)\n",
            [],
        ),
        # No argument error is added to a failed `let` read.
        (
            "    let broken = missing\n"
            "    select:\n        value = sum(broken) window(order by id)\n",
            ["PIE-S2102"],
        ),
        ("    select:\n        value = count(missing) window()\n", ["PIE-S2102"]),
        (
            "    select:\n        id\n    qualify:\n        sum(missing) window() > 0\n",
            ["PIE-S2102"],
        ),
    ),
    ids=(
        "min_let",
        "computed_let_key",
        "failed_let",
        "count_unknown",
        "hidden_unknown",
    ),
)
def test_aggregate_window_let_and_unknown_argument_diagnostics(tmp_path, body, codes):
    assert check(tmp_path, TOTALS + body).codes == codes


_NESTED = "Nested aggregate {}() is not supported"
_NOT_DIRECT = (
    "Unsupported window computation for function {{}}: window {} expression "
    "must be a direct field"
)
_UNADMITTED = (
    "Aggregate function {} requires a direct field argument; expression "
    "arguments are not supported yet"
)


# A window keeps the ordinary aggregate argument contract: a call outside it
# reports the ordinary diagnostic there, and `emit-sql` reports it as well
# instead of reaching IR lowering.
@pytest.mark.parametrize(
    ("call", "offset", "code", "message"),
    (
        ("sum(sum(n)) window(order by id)", 4, "PIE-S2311", _NESTED.format("sum")),
        ("sum(count()) window(order by id)", 4, "PIE-S2311", _NESTED.format("count")),
        ("count(sum(n)) window()", 6, "PIE-S2311", _NESTED.format("sum")),
        ("avg(sum(n)) window()", 4, "PIE-S2311", _NESTED.format("sum")),
        ("sum(n + sum(n)) window(order by id)", 8, "PIE-S2311", _NESTED.format("sum")),
        (
            "sum(None) window(order by id)",
            0,
            "PIE-S2315",
            aggregate_argument("sum", ""),
        ),
        ("count(None) window()", 0, "PIE-S2315", _UNADMITTED.format("count")),
        ("max(None) window(partition by g)", 0, "PIE-S2315", _UNADMITTED.format("max")),
        ("min(None) window()", 0, "PIE-S2315", _UNADMITTED.format("min")),
        ("avg(None) window()", 0, "PIE-S2315", aggregate_argument("avg", "")),
        # A name bound to None reads as `None`: no way, as for `sum(None)`.
        ("sum(nz) window(order by id)", 0, "PIE-S2315", aggregate_argument("sum", "")),
        ("count(nz) window()", 0, "PIE-S2315", _UNADMITTED.format("count")),
        # A `let:` name whose value is a bare literal is no window key.
        (
            "sum(n) window(partition by kc)",
            0,
            "PIE-S2103",
            _NOT_DIRECT.format("partition"),
        ),
        ("sum(n) window(order by kc)", 0, "PIE-S2103", _NOT_DIRECT.format("order")),
    ),
)
@pytest.mark.parametrize("hidden", (False, True))
def test_aggregate_window_arguments_keep_the_ordinary_aggregate_diagnostics(
    tmp_path, call, offset, code, message, hidden
):
    source = (
        "shape Row:\n    id: Int\n    n: Int\n    g: Text\n"
        'source rows: Row = postgres.table("rows")\n'
        "table t:\n    from rows\n"
        "    let nz = None\n    let kl = lower(g)\n    let kc = 3\n"
        "    select:\n        id\n"
        + (f"    qualify:\n        {call} > 0\n" if hidden else f"        x = {call}\n")
    )
    if code == "PIE-S2103":
        message = message.format(call.partition("(")[0])
    expected = (code, message, *((14, 9 + offset) if hidden else (13, 13 + offset)))
    checked = check(tmp_path, source)
    assert (checked.code, _found(checked)) == (1, [expected])
    emitted = emit_sql(tmp_path, source, "postgres", "--format", "json")
    assert (emitted.code, _found(emitted)) == (1, [expected])


# A window counts a value of a built-in type only, so a field typed by a
# shape, also through an alias, is refused at the call, by `emit-sql` too.
@pytest.mark.parametrize("field", ("home", "maybe", "aliased"))
def test_aggregate_window_count_refuses_a_field_typed_by_a_shape(tmp_path, field):
    source = (
        "shape Address:\n    city: Text\n"
        "type Place = Address\n"
        "shape Row:\n    id: Int\n    home: Address\n    maybe: Address | None\n"
        "    aliased: Place\n"
        'source rows: Row = postgres.table("rows")\n'
        "table t:\n    from rows\n    select:\n"
        f"        x = count({field}) window()\n"
    )
    expected = [("PIE-S2104", "Invalid arguments for function count", 13, 13)]
    checked = check(tmp_path, source)
    assert (checked.code, _found(checked)) == (1, expected)
    emitted = emit_sql(tmp_path, source, "postgres", "--format", "json")
    assert (emitted.code, _found(emitted)) == (1, expected)


@pytest.mark.parametrize(
    "call",
    (
        "sum(qty) window(order by id)",
        "count(qty) window(order by id)",
        "count(qty) window()",
        "count() window(partition by g)",
        "max(qty) window(partition by g)",
    ),
)
def test_aggregate_window_over_a_row_of_unknown_type_is_refused_as_any_window(
    tmp_path, call
):
    source = (
        'source rows = postgres.table("rows")\n'
        f"table t:\n    from rows\n    select:\n        id\n        x = {call}\n"
    )
    assert _found(check(tmp_path, source)) == [
        (
            "PIE-S2303",
            "Source rows has no bound shape; row schema is unknown",
            1,
            1,
        ),
        (
            "PIE-S2103",
            f"Unsupported window computation for function {call.partition('(')[0]}: "
            "window input schema must be concrete",
            6,
            13,
        ),
    ]


@pytest.mark.parametrize("call", ("first_value(id)", "sum(id)"))
@pytest.mark.parametrize(
    ("bound", "codes"),
    (
        ("9223372036854775807", []),
        ("9223372036854775808", ["PIE-S2104"]),
        ("-1", ["PIE-S2104"]),
        ("id", ["PIE-S2104"]),
    ),
)
@pytest.mark.parametrize("hidden", (False, True))
def test_hidden_qualify_and_selected_windows_share_single_file_frame_literal_ranges(
    tmp_path, call, bound, codes, hidden
):
    window = (
        f"{call} window(order by id rows between {bound} preceding and current row)"
    )
    body = (
        f"    select:\n        id\n    qualify:\n        {window} > 0\n"
        if hidden
        else f"    select:\n        value = {window}\n"
    )
    assert check(tmp_path, TOTALS + body).codes == codes


@pytest.mark.parametrize("call", ("first_value(id)", "sum(id)"))
@pytest.mark.parametrize("site", ("selected", "hidden", "named"))
@pytest.mark.parametrize("ordered", (False, True))
def test_groups_frames_require_order_for_old_and_aggregate_windows(
    tmp_path, call, site, ordered
):
    order = " order by id" if ordered else ""
    frame = "groups between unbounded preceding and current row"
    window = f"{call} window({order.strip()} {frame})"
    if site == "selected":
        body = f"    select:\n        value = {window}\n"
    elif site == "hidden":
        body = f"    select:\n        id\n    qualify:\n        {window} > 0\n"
    else:
        body = (
            f"    let frame = window({order.strip()} {frame})\n"
            "    select:\n"
            f"        value = {call} window frame\n"
        )
    assert check(tmp_path, TOTALS + body).codes == (
        [] if ordered else ["PIE-S2103" if call == "first_value(id)" else "PIE-S2104"]
    )


def test_hidden_aggregate_windows_keep_a_qualified_join_group_key_origin(tmp_path):
    source = """shape Row:
    id: Int
    row_key = unique(id)
    label: Text
    amount: Int
source rows: Row = postgres.table("rows")
query result:
    from rows
    let right = rows
    inner join right on rows.id == right.id
    group by rows.label
    select:
        key = rows.label
        total = sum(right.amount)
    qualify:
        sum(total) window(order by key) > 0 and count(len(key)) window(order by key) > 0
"""
    checked = check(tmp_path, source)
    assert (checked.code, checked.json["diagnostics"]) == (0, [])


_PROJECT_HEADER = """shape Row:
    id: Int
    amount: Int
    category: Text | None
    k = unique(id)
source rows: Row = postgres.table("rows")
"""
_PROJECT_WINDOWS = """query selected:
    from rows
    select:
        id
        total = sum(amount) window(partition by category order by id)
        n = count() window(partition by category)
        mean = avg(amount) window(order by id rows between 1 preceding and current row)
        low = min(amount) window(order by id)
        high = max(amount) window(order by id)
query grouped:
    from rows
    group by:
        category
    select:
        category
        total = sum(amount)
        running = sum(total) window(order by category)
query hidden:
    from rows
    select:
        id
    qualify:
        count(amount) window(partition by category) > 1
query joined:
    from rows
    let other = rows
    inner join other on rows.id == other.id
    select:
        id = rows.id
        total = sum(other.amount) window(partition by rows.category order by rows.id)
query hidden_let:
    from rows
    let value = amount
    select:
        id
    qualify:
        sum(value) window(order by id) > 1
"""


def _project_and_single_file_check(tmp_path, source):
    """`check --project` and `check` of the same one-module source, as
    (exit code, [(code, message, line, column)]) each."""
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    path = tmp_path / "main.pietto"
    path.write_text(source, encoding="utf-8")
    results = []
    for target in (["--project", tmp_path], [path]):
        result = run("check", *target, "--format", "json")
        results.append((result.code, _found(result)))
    return results


def test_a_project_admits_the_aggregate_windows_a_single_file_admits(tmp_path):
    """An explicit-module project admits sum, count, avg, min and max over a
    window as a single file does: selected, over grouped rows, in a hidden
    QUALIFY window, also of a `let:` name bound to a field, and over JOIN
    rows."""

    project, single_file = _project_and_single_file_check(
        tmp_path, _PROJECT_HEADER + _PROJECT_WINDOWS
    )
    assert project == single_file == (0, [])


def test_an_aggregate_window_over_groups_reads_a_key_by_its_qualified_name(tmp_path):
    """`rows.amount` is the key `amount` for a selected and a hidden aggregate
    window, also where a `let` names it. An output that is no key has no such name,
    nor has a field that is no key; the window's other errors stay beside it."""

    keyed = "    select:\n        amount = {}\n        n = count()\n"
    selected = "        last = max({}) window(order by {})\n"
    grouped = "    from rows\n    group by rows.amount\n" + keyed.format("rows.amount")
    source = _PROJECT_HEADER + (
        "query selected:\n"
        + grouped
        + selected.format("rows.amount", "amount")
        + "query bound:\n    from rows\n    let kind = amount\n    group by kind\n"
        + keyed.format("kind")
        + selected.format("rows.amount", "amount")
        + "query hidden:\n"
        + grouped
        + "    qualify:\n        count(rows.amount) window(order by amount) > 1\n"
    )
    project, single_file = _project_and_single_file_check(tmp_path, source)
    assert project == single_file == (0, [])

    source = _PROJECT_HEADER + (
        "query selected:\n"
        + grouped
        + selected.format("rows.n", "nothing")
        + "query unkeyed:\n"
        + grouped
        + selected.format("rows.id", "amount")
        + "query hidden:\n"
        + grouped
        + "    qualify:\n        max(rows.n) window(order by amount) > 1\n"
    )
    project, single_file = _project_and_single_file_check(tmp_path, source)
    assert (
        project
        == single_file
        == (
            1,
            [
                ("PIE-S2102", "Unknown field: rows.n", 13, 20),
                ("PIE-S2102", "Unknown field: nothing", 13, 44),
                ("PIE-S2102", "Unknown field: rows.id", 20, 20),
                ("PIE-S2102", "Unknown field: rows.n", 28, 13),
            ],
        )
    )


def test_a_project_aggregate_window_reads_only_direct_fields(tmp_path):
    """A project's aggregate window reads each argument as one input column,
    so a computed argument, also through a computed `let:` name, is PIE-S2103
    at the call in a selected, hidden or joined window; a single file admits
    each."""

    source = _PROJECT_HEADER + (
        "query selected:\n    from rows\n    let doubled = amount * 2\n"
        "    select:\n        id\n"
        "        a = sum(amount * 2) window(order by id)\n"
        "        b = sum(doubled) window(order by id)\n"
        "query hidden:\n    from rows\n    select:\n        id\n"
        "    qualify:\n        count(amount + 1) window(order by id) > 1\n"
        "query joined:\n    from rows\n    let other = rows\n"
        "    inner join other on rows.id == other.id\n"
        "    select:\n        id = rows.id\n"
        "        c = avg(other.amount - 1) window(order by rows.id)\n"
        "query hidden_let:\n    from rows\n    let bumped = amount + 1\n"
        "    select:\n        id\n"
        "    qualify:\n        sum(bumped) window(order by id) > 1\n"
    )
    message = (
        "Unsupported window computation for function {}: argument must be a "
        "direct field in a project"
    )
    project, single_file = _project_and_single_file_check(tmp_path, source)
    assert single_file == (0, [])
    assert project == (
        1,
        [
            ("PIE-S2103", message.format("sum"), 12, 13),
            ("PIE-S2103", message.format("sum"), 13, 13),
            ("PIE-S2103", message.format("count"), 19, 9),
            ("PIE-S2103", message.format("avg"), 26, 13),
            ("PIE-S2103", message.format("sum"), 33, 9),
        ],
    )


def test_a_project_refuses_what_a_single_file_refuses_at_the_call(tmp_path):
    """A QUALIFY window of a query with aggregates and no GROUP BY, also over
    JOIN rows, is PIE-S2103 at the call in a project as in a single file, and
    an argument the ordinary aggregate rules refuse keeps their PIE-S2104,
    PIE-S2311 or PIE-S2315, also over JOIN rows. A comparison with None beside a JOIN
    ended the project compiler with a panic."""

    source = _PROJECT_HEADER + (
        "query hidden:\n    from rows\n    select:\n        total = sum(amount)\n"
        "    qualify:\n        count(amount) window(order by id) > 1\n"
        "query ranked:\n    from rows\n    select:\n        total = sum(amount)\n"
        "    qualify:\n        row_number() window(order by id) <= 1\n"
        "query joined:\n    from rows\n    let other = rows\n"
        "    inner join other on rows.id == other.id\n"
        "    select:\n        total = sum(rows.amount)\n"
        "    qualify:\n        sum(other.amount) window(order by rows.id) > 1\n"
        "query literal:\n    from rows\n    select:\n        id\n"
        "        n = count(1) window(order by id)\n"
        "query nested:\n    from rows\n    select:\n        id\n"
        "        n = sum(count()) window(order by id)\n"
        "query unadmitted:\n    from rows\n    select:\n        id\n"
        "        n = sum(None) window(order by id)\n"
        "query joined_nested:\n    from rows\n    let other = rows\n"
        "    inner join other on rows.id == other.id\n"
        "    select:\n        id = rows.id\n"
        "        n = max(other.amount + sum(other.amount)) window(order by rows.id)\n"
        "query joined_null:\n    from rows\n    let other = rows\n"
        "    inner join other on rows.id == other.id\n"
        "    select:\n        id = rows.id\n"
        "        n = max(other.amount == None) window(order by rows.id)\n"
    )
    hidden = (
        "Unsupported window computation for function {}: a query with "
        "aggregates and no GROUP BY admits no hidden QUALIFY window"
    )
    project, single_file = _project_and_single_file_check(tmp_path, source)
    assert (
        project
        == single_file
        == (
            1,
            [
                ("PIE-S2103", hidden.format("count"), 12, 9),
                ("PIE-S2103", hidden.format("row_number"), 18, 9),
                ("PIE-S2103", hidden.format("sum"), 26, 9),
                ("PIE-S2104", "Invalid arguments for function count", 31, 13),
                ("PIE-S2311", "Nested aggregate count() is not supported", 36, 17),
                ("PIE-S2315", aggregate_argument("sum", ""), 41, 13),
                ("PIE-S2311", "Nested aggregate sum() is not supported", 48, 32),
                ("PIE-S2315", aggregate_argument("max", ""), 55, 13),
            ],
        )
    )


def test_a_window_partition_by_a_computed_let_key_names_the_staged_form(tmp_path):
    source = (
        "shape Line:\n    flag: Text\n    qty: Int\n    shipped: Date\n"
        'source lines: Line = postgres.table("lines")\n'
        "query q:\n    from lines\n    let yr = year(shipped)\n    group by yr, flag\n"
        "    select:\n        yr\n        flag\n        total = sum(qty)\n"
        "        yr_total = sum(total) window(partition by yr)\n"
    )
    hint = (
        "yr is a computed `let` GROUP BY key, and a window over the grouped rows "
        "partitions only by GROUP BY key fields: select yr in one query, then group "
        "and partition by that field in another that reads it with `from`"
    )
    found = check(tmp_path, source).json["diagnostics"]
    assert [(d["code"], d["message"], d["suggestion"]) for d in found] == [
        ("PIE-S2102", f"Unknown field: yr; {hint}", hint)
    ]
    staged = (
        "shape Line:\n    flag: Text\n    qty: Int\n    shipped: Date\n"
        'source lines: Line = postgres.table("lines")\n'
        "query staged:\n    from lines\n    select yr = year(shipped), flag, qty\n"
        "query q:\n    from staged\n    group by yr, flag\n"
        "    select:\n        yr\n        flag\n        total = sum(qty)\n"
        "        yr_total = sum(total) window(partition by yr)\n"
    )
    assert check(tmp_path, staged).json["diagnostics"] == []
    # A computed `let` that is no GROUP BY key keeps the bare message.
    unkeyed = source.replace("group by yr, flag", "group by flag").replace(
        "        yr\n", ""
    )
    found = check(tmp_path, unkeyed).json["diagnostics"]
    assert [(d["code"], d["message"], d["suggestion"]) for d in found] == [
        ("PIE-S2102", "Unknown field: yr", None)
    ]
