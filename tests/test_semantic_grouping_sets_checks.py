"""What `check` says of subtotals, in a single file and in a project of one module: which None is a
total, sets that come twice, flags outside their query, and totals that would be added up again."""

from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli

SHAPE = """\
shape Sale:
    id: Int
    region: Text
    nation: Text | None
    amount: Int
    sale_key = unique(id)

source sales: Sale = postgres.table("sales")

"""
TOTALS = """\
table by_nation:
    from sales
    group by rollup(region, nation)
    select:
        region
        nation
        all_nations = grouping(nation)
        all_regions = grouping(region)
        level = grouping_id(region, nation)
        revenue = sum(amount)

"""


@pytest.fixture(autouse=True, params=["file", "project"])
def mode(request: pytest.FixtureRequest, monkeypatch: pytest.MonkeyPatch) -> None:
    """Each check of a file here is a check of the same text in a project too."""

    def of_project(directory: Path, text: str, *options: str) -> cli.Run:
        root = cli.project(directory, {"main.pietto": text})
        run = cli.run("check", "--project", root, "--format", "json", *options)
        # A project has its own code for rows that are counted again.
        return cli.Run(run.code, run.out.replace(b"PIE-S2333", b"PIE-S2381"), run.err)

    if request.param == "project":
        monkeypatch.setattr(cli, "check", of_project)


def found(directory: Path, body: str) -> list[tuple[str, int]]:
    """Each code with its line in `body`."""
    result = cli.check(directory, SHAPE + body)
    before = SHAPE.count("\n")
    return [
        (item["code"], item["location"]["line"] - before)
        for item in result.json["diagnostics"]
    ]


def refused(directory: Path, body: str) -> list[str]:
    """Each error of `body` as `LINE CODE MESSAGE`, its lines counted from the body's first."""
    result = cli.check(directory, SHAPE + body)
    before = SHAPE.count("\n")
    return [
        f"{item['location']['line'] - before} {item['code']} {item['message']}"
        for item in result.json["diagnostics"]
        if item["severity"] == "error"
    ]


def grouped(*items: str, by: str = "rollup(region, nation)", more: str = "") -> str:
    selected = "".join(f"        {item}\n" for item in items)
    return f"query q:\n    from sales\n    group by {by}\n    select:\n{selected}{more}"


FLAG = "all_nations = grouping(nation)"
TOTAL = "revenue = sum(amount)"


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        # A key that is never None: None is the total.
        (grouped("region", TOTAL, by="rollup(region)"), []),
        (
            grouped('label = coalesce(region, "All")', TOTAL, by="rollup(region)"),
            [],
        ),
        (grouped("region", "nation", FLAG, TOTAL), []),
        # The two kinds of None cannot be told apart.
        (grouped("region", "nation", TOTAL), [("PIE-S2393", 6)]),
        (
            grouped("region", FLAG, 'label = coalesce(nation, "All")', TOTAL),
            [("PIE-S2390", 7)],
        ),
        (
            grouped("region", FLAG, "named = nation is not None", TOTAL),
            [("PIE-S2390", 7)],
        ),
        (
            grouped("region", 'label = nation if nation is not None else "All"', TOTAL),
            [("PIE-S2390", 6)],
        ),
        # The same expression reads the flag.
        (
            grouped(
                "region",
                'label = "All" if grouping(nation) else coalesce(nation, "(none)")',
                TOTAL,
            ),
            [],
        ),
        # A filter drops the total with the group of None.
        (
            grouped("region", FLAG, TOTAL, more="    having nation is not None\n"),
            [("PIE-S2390", 8)],
        ),
        (
            grouped(
                "region",
                FLAG,
                TOTAL,
                more="    having grouping(nation) or nation is not None\n",
            ),
            [],
        ),
        # A key of every set is never totalled.
        (grouped("nation", TOTAL, by="nation, rollup(region)"), []),
        (
            grouped('label = coalesce(nation, "(none)")', TOTAL, by="nation"),
            [],
        ),
    ],
)
def test_a_none_that_may_be_a_total_is_read_beside_its_flag(
    tmp_path: Path, body: str, expected: list[tuple[str, int]]
) -> None:
    assert found(tmp_path, body) == expected


@pytest.mark.parametrize(
    ("items", "clause", "expected"),
    [
        (["nation"], "", [("PIE-S2393", 5)]),
        ([], "having nation is None", [("PIE-S2390", 7)]),
        (["country = nation", FLAG], "having country is not None", [("PIE-S2390", 9)]),
        ([], "having nation is None and grouping(nation)", []),
        ([], "having nation is None and not grouping(nation)", []),
        ([], "having nation is None and grouping(region)", [("PIE-S2390", 7)]),
        (["nation = region"], "having nation is None", []),
        (["nation = region"], "having sales.nation is None", [("PIE-S2390", 8)]),
        (
            ["pos = rank() window(order by n)"],
            "qualify nation is None",
            [("PIE-S2390", 8)],
        ),
    ],
)
def test_a_total_beside_a_rollup_keeps_the_two_kinds_of_none(
    tmp_path: Path, items: list[str], clause: str, expected: list[tuple[str, int]]
) -> None:
    body = grouped(*items, "n = count()", "a = total(count())", more=f"    {clause}\n")
    assert found(tmp_path, body) == expected


@pytest.mark.parametrize(
    ("test", "flag"),
    [
        ('same_value(nation, "UK")', "grouping(nation)"),
        ('upper(coalesce(nation, "UK")) == "UK"', "all_nations"),
        ('(nation is None if region == "EU" else False)', "grouping(nation)"),
    ],
)
@pytest.mark.parametrize("clause", ["having", "qualify"])
def test_a_total_keeps_a_test_of_none_and_its_flag_in_one_clause(
    tmp_path: Path, clause: str, test: str, flag: str
) -> None:
    body = grouped(
        FLAG,
        "n = count()",
        "a = total(count())",
        "pos = rank() window(order by n)",
        more=f"    {clause} {test}",
    )
    assert found(tmp_path, body + "\n") == [("PIE-S2390", 9)]
    assert found(tmp_path, body + f" and not {flag}\n") == []


def test_a_total_keeps_the_names_of_the_key_and_the_flag(tmp_path: Path) -> None:
    body = grouped(
        "country = nation",
        FLAG,
        "detail = not grouping(nation)",
        "n = count()",
        "a = total(count())",
    )
    assert (
        found(tmp_path, body + '    having detail and same_value(country, "UK")\n')
        == []
    )
    [error] = refused(
        tmp_path, body + "    having country is None and grouping(region)\n"
    )
    assert "PIE-S2390 `country is None`" in error


def test_any_reads_a_totalled_key_beside_a_total(tmp_path: Path) -> None:
    table = TOTALS.replace("revenue = sum(amount)", "a = total(count())")
    body = (
        table
        + """query q:
    from by_nation
    where any(s.region == by_nation.region for s in sales)
    select level
"""
    )
    assert found(tmp_path, body) == [("PIE-S2390", table.count("\n") + 3)]
    assert (
        found(tmp_path, body.replace("where any", "where not all_regions and any"))
        == []
    )


@pytest.mark.parametrize(
    ("reader", "expected"),
    [
        ('select label = coalesce(nation, "All")', [("PIE-S2390", 2)]),
        ('select label = "All" if all_nations else coalesce(nation, "-")', []),
        ("where nation is None\n    select region", [("PIE-S2390", 2)]),
        ("where not all_nations and nation is None\n    select region", []),
        ('where not all_nations\n    select label = coalesce(nation, "-")', []),
    ],
)
def test_a_reader_knows_that_a_none_may_be_a_total(
    tmp_path: Path, reader: str, expected: list[tuple[str, int]]
) -> None:
    lines = TOTALS.count("\n")
    assert found(tmp_path, f"{TOTALS}query q:\n    from by_nation\n    {reader}\n") == [
        (code, lines + 1 + line) for code, line in expected
    ]


@pytest.mark.parametrize(
    ("reader", "accepted"),
    [
        ("select grand = sum(revenue)", False),
        ("select mean = avg(revenue)", False),
        ("group by region\n    select region, grand = sum(revenue)", False),
        ("where not all_nations\n    select grand = sum(revenue)", True),
        ("where all_regions\n    select grand = sum(revenue)", True),
        ("where region is None\n    select grand = sum(revenue)", True),
        # `all_nations` is True in two sets.
        ("where all_nations\n    select grand = sum(revenue)", False),
        ("where nation is None\n    select grand = sum(revenue)", False),
        ("group by level\n    select level, grand = sum(revenue)", True),
        (
            "group by all_regions, all_nations\n    select all_regions, all_nations, grand = sum(revenue)",
            True,
        ),
        ("group by all_nations\n    select all_nations, grand = sum(revenue)", False),
        ("select region, share = sum(revenue) window(partition by level)", True),
        ("select region, share = sum(revenue) window()", False),
        (
            "select n = count(), most = max(revenue), few = min(revenue), k = count_distinct(region)",
            True,
        ),
    ],
)
def test_rows_of_several_sets_are_not_added_up(
    tmp_path: Path, reader: str, accepted: bool
) -> None:
    codes = [
        code
        for code, _ in found(
            tmp_path, f"{TOTALS}query q:\n    from by_nation\n    {reader}\n"
        )
    ]
    assert [code for code in codes if code != "PIE-S2390"] == (
        [] if accepted else ["PIE-S2381"]
    )


def test_a_window_of_the_same_query_adds_up_one_set_at_a_time(tmp_path: Path) -> None:
    share = "share = sum(revenue) window(partition by {})"
    several = grouped("region", "nation", FLAG, TOTAL, share.format("all_nations"))
    assert [code for code, _ in found(tmp_path, several)] == ["PIE-S2381"]
    one = grouped(
        "region",
        "nation",
        FLAG,
        "level = grouping_id(region, nation)",
        TOTAL,
        share.format("level"),
    )
    assert found(tmp_path, one) == []


@pytest.mark.parametrize(
    ("form", "given"),
    [
        ("region, rollup(region, nation)", "(region)"),
        ("grouping sets((region), (region))", "(region)"),
        ("grouping sets((region, nation), (nation, region))", "(region, nation)"),
        ("cube(region), grouping sets((), ())", "(region)"),
    ],
)
def test_a_set_that_comes_twice_is_named(tmp_path: Path, form: str, given: str) -> None:
    result = cli.check(tmp_path, SHAPE + grouped(TOTAL, by=form))
    assert result.code == 1
    assert result.codes == ["PIE-S2317"]
    assert f"gives the grouping set {given} twice" in result.text


@pytest.mark.parametrize(
    ("body", "line"),
    [
        (grouped("region", "f = grouping(amount)", TOTAL), 6),
        (grouped("region", "f = grouping_id(region, amount)", TOTAL), 6),
        ("query q:\n    from sales\n    where grouping(region)\n    select id\n", 3),
        ("query q:\n    from sales\n    select f = grouping(region)\n", 3),
        (
            "query q:\n    from sales\n    let o = sales\n    inner join o on grouping(o.region)\n    select id = o.id\n",
            4,
        ),
    ],
)
def test_a_flag_names_a_key_of_its_query(tmp_path: Path, body: str, line: int) -> None:
    assert found(tmp_path, body) == [("PIE-S2117", line)]


def test_an_order_that_is_total_in_each_set_is_needed(tmp_path: Path) -> None:
    """(region, id) names one row of a region, but the total has the rows of all of them."""
    text = SHAPE.replace("unique(id)", "unique(region, id)")
    first = "first_id = first(amount, order by id)"
    body = (
        "query q:\n    from sales\n    group by {}\n    select region, " + first + "\n"
    )
    plain = cli.check(tmp_path, text + body.format("region"))
    assert plain.code == 0, plain
    several = cli.check(tmp_path, text + body.format("rollup(region)"))
    assert several.codes == ["PIE-S2104"]
    assert "()" in several.json["diagnostics"][0]["message"]


def test_a_row_of_a_total_has_the_key_that_the_total_has_not(tmp_path: Path) -> None:
    """The region is never None in the rows that the aggregate of the set `()` reads."""
    text = SHAPE.replace("unique(id)", "unique(region, id)")
    body = (
        "query q:\n    from sales\n    group by rollup(region)\n"
        '    select region, all = string_agg(nation, ",", order by region, id)\n'
    )
    assert cli.check(tmp_path, text + body).codes == []


@pytest.mark.parametrize(
    ("key", "accepted"),
    [
        ("region, nation", False),
        ("region, all_nations, nation", True),
        ("region, level, nation", True),
    ],
)
def test_the_flags_complete_the_key_of_the_groups(
    tmp_path: Path, key: str, accepted: bool
) -> None:
    body = f"{TOTALS}query q:\n    from by_nation\n    select region, nation, all_nations, level, revenue\n    order by {key}\n    limit 3\n"
    codes = [code for code, _ in found(tmp_path, body)]
    assert (codes == []) is accepted


def test_the_form_that_repeats_a_set_is_the_place(tmp_path: Path) -> None:
    body = grouped(TOTAL, by="grouping sets((), ()), rollup(region)")
    result = cli.check(tmp_path, SHAPE + body)
    [item] = result.json["diagnostics"]
    assert (item["code"], item["location"]["column"]) == ("PIE-S2317", 14)


@pytest.mark.parametrize(
    ("by", "error"),
    [
        ("rollup(region, region)", "3 PIE-S2317 Duplicate GROUP BY key: region"),
        (
            "region, region, rollup(nation)",
            "3 PIE-S2317 Duplicate GROUP BY key: region",
        ),
        ("rollup(region, sales.region)", "3 PIE-S2317 Duplicate GROUP BY key: sales"),
        ("rollup(bogus, region)", "3 PIE-S2102 Unknown field: bogus"),
        ("rollup(part, rest)", "3 PIE-S2317 Duplicate GROUP BY key: rest"),
    ],
)
def test_one_key_stands_once_in_a_list(tmp_path: Path, by: str, error: str) -> None:
    """Two `let`s that compute one value are one key: no server tells them apart."""
    lets = "    let part = id % 3\n    let rest = id % 3\n" if "part" in by else ""
    body = f"query q:\n    from sales\n{lets}    group by {by}\n    select {TOTAL}\n"
    [found] = refused(tmp_path, body)
    assert found.startswith(error.replace("3", "5", 1) if lets else error)


@pytest.mark.parametrize(
    ("select", "clause", "place"),
    [
        ("region, " + TOTAL, "    where grouping(region)\n", "`where`"),
        ("region, " + TOTAL, "    let g = grouping(region)\n", "a `let`"),
        (
            "region, n = sum(1 if grouping(region) else 0)",
            "",
            "the argument of `sum(...)`",
        ),
    ],
)
def test_a_flag_exists_only_after_grouping(
    tmp_path: Path, select: str, clause: str, place: str
) -> None:
    """Where it stands too early the flag alone is refused, not what holds it."""
    body = f"query q:\n    from sales\n{clause}    group by rollup(region)\n    select {select}\n"
    [found] = refused(tmp_path, body)
    assert f" PIE-S2117 `grouping(region)` in {place}: a flag exists only" in found


def test_a_flag_names_a_computed_key_of_a_model_wherever_it_stands(
    tmp_path: Path,
) -> None:
    """Also where the query shows the key under its own name, which a window, `having` and
    `qualify` read first."""
    model = "model sales:\n    big = amount > 10\n    revenue = sum(amount)\n\n"
    body = grouped(
        "big",
        "region",
        "level = grouping_id(big, region)",
        "revenue",
        "share = sum(revenue) window(partition by grouping_id(big, region))",
        "place = rank() window levels",
        by="rollup(big, region)",
        more="    having grouping(big) or count() > 1\n"
        "    qualify place < 3 or grouping(big)\n",
    ).replace(
        "    group by",
        "    let levels = window(partition by grouping_id(big, region) order by revenue)\n"
        "    group by",
    )
    assert refused(tmp_path, model + body) == []


MEMBERS = """\
model regions:
    short = lower(nation)

table regions:
    from sales
    select id, nation

model sales:
    of = regions on of.id == sales.id
    big = amount > 10
    low = lower(nation)
    revenue = sum(amount)

"""


@pytest.mark.parametrize(
    ("key", "name", "can_be_none"),
    [("big", "big", False), ("low", "low", True), ("of.short", "short", True)],
    ids=["computed", "nullable", "of a path"],
)
def test_a_message_names_a_flag_of_a_computed_member_that_works(
    tmp_path: Path, key: str, name: str, can_be_none: bool
) -> None:
    """The three ways that tell a total of such a key from its None: PIE-S2393, PIE-S2390 and PIE-S2381."""
    query = f"query q:\n    from sales\n    group by rollup({key})\n    select {key}, "
    warned = "PIE-S2393" if can_be_none else None
    alone = cli.check(tmp_path, SHAPE + MEMBERS + query + "revenue\n")
    assert [item["code"] for item in alone.json["diagnostics"]] == [
        warned
    ] * can_be_none
    flag = f"all_{name} = grouping({key})"
    if can_be_none:
        assert f"`{flag}`" in alone.json["diagnostics"][0]["message"]
        text = f'label = coalesce({key}, "All"), revenue\n'
        [error] = refused(tmp_path, MEMBERS + query + text)
        assert f" PIE-S2390 `coalesce({key}, ...)`" in error
        assert f"test `grouping({key})`" in error
        text = f'label = "All" if grouping({key}) else coalesce({key}, "-"), revenue\n'
        assert found(tmp_path, MEMBERS + query + text) == []
    table = query.replace("query q", "table t")
    reader = "\nquery q:\n    from t\n    select total = sum(revenue)\n"
    [error] = refused(tmp_path, f"{MEMBERS}{table}{flag}, revenue\n{reader}")
    assert " PIE-S2381 `sum(revenue)` adds rows of 2 grouping sets" in error
    assert f"keep one set with `where not all_{name}`" in error
    twice = refused(tmp_path, MEMBERS + query.replace("(", f"({key}, ") + "revenue\n")
    assert [error.split(" ", 1)[1] for error in twice] == [
        f"PIE-S2317 Duplicate GROUP BY key: {key}"
    ]
    reader = reader.replace("select", f"where not all_{name}\n    select")
    text = f"{MEMBERS}{table}{flag}, revenue\n{reader}"
    assert found(tmp_path, text) == []


@pytest.mark.parametrize("value", ["1", "id + 1"])
@pytest.mark.parametrize(
    "form",
    [
        "rollup(one, two)",
        "grouping sets((one, two), (one), ())",
        "grouping sets((one, region), (two))",
        "one, rollup(region), cube(two)",
    ],
)
def test_a_second_name_of_a_computed_key_is_a_duplicate_in_each_form(
    tmp_path: Path, form: str, value: str
) -> None:
    lets = f"    let one = {value}\n    let two = {value}\n"
    # A file checks the refused query further: `two` is a key there.
    body = grouped("two", "n = count()", by=form).replace(
        "    group by", lets + "    group by"
    )
    assert refused(tmp_path, body) == ["5 PIE-S2317 Duplicate GROUP BY key: two"]
    # A plain GROUP BY takes both, also beside a flag.
    plain = grouped("two", "n = count()", "whole = grouping(two)", by="one, two")
    plain = plain.replace("    group by", lets + "    group by")
    assert refused(tmp_path, plain) == []


@pytest.mark.parametrize(
    "by",
    ["region, nation", "grouping sets((region, nation))", "region, rollup(nation)"],
)
def test_a_flag_that_no_row_totals_orders_and_divides_nothing(
    tmp_path: Path, by: str
) -> None:
    """The author who takes `rollup` away leaves the flag where it stands."""
    items = (
        "region",
        "nation",
        "whole = grouping(region)",
        "missing = grouping(nation)",
        "id = grouping_id(region)",
        "share = sum(sum(amount)) window(partition by grouping(region), missing)",
        "place = rank() window(partition by missing order by whole, count())",
        "peers = sum(count()) window(partition by missing order by grouping(region))",
        "near = sum(count()) window(partition by missing order by whole "
        "groups between 1 preceding and current row)",
    )
    # `id` is a field too, and the order of groups reads the output.
    order = "    order by id, whole, missing, region, nation\n    limit 3\n"
    assert refused(tmp_path, grouped(*items, by=by, more=order)) == []
    # A constant of the author keeps its refusal.
    own = ("region", TOTAL, "share = sum(sum(amount)) window(partition by 1)")
    [error] = refused(tmp_path, grouped(*own, by=by))
    assert error.endswith("window partition expression must be a direct field")


FIXED = """\
table t:
    from sales
    let picked = {value}
    where {field} == {value}
    group by {by}
    select picked, whole = grouping(picked), revenue = sum(amount){more}

query q:
    {reader}
"""


@pytest.mark.parametrize(
    ("by", "more", "reader", "code"),
    [
        ("rollup(picked)", "", "from t\n    select s = sum(revenue)", "PIE-S2381"),
        (
            "rollup(picked, nation)",
            ", part = grouping(nation)",
            "from t\n    where part\n    select s = sum(revenue)",
            "PIE-S2381",
        ),
        (
            "rollup(picked)",
            "",
            "from sales\n    cross join t\n    select s = sum(sales.amount)",
            "PIE-S2381",
        ),
        (
            "rollup(picked)",
            ", w = sum(sum(amount)) window()",
            "from t\n    select w",
            "PIE-S2381",
        ),
        ("rollup(picked)", "\n    limit 1", "from t\n    select picked", "PIE-S2389"),
        (
            "rollup(picked, nation)",
            ", nation, part = grouping(nation)\n    order by part desc, nation\n    limit 1",
            "from t\n    select picked",
            "PIE-S2389",
        ),
    ],
    ids=["sum", "one flag", "join", "window", "limit", "order"],
)
@pytest.mark.parametrize(("field", "value"), [("region", '"A"'), ("id", "2")])
def test_a_key_that_where_fixes_is_none_in_its_total(
    tmp_path: Path, field: str, value: str, by: str, more: str, reader: str, code: str
) -> None:
    """`picked` is the constant that WHERE gives a field, and None in the total: the two rows are two
    for each reader."""
    body = FIXED.format(field=field, value=value, by=by, more=more, reader=reader)
    assert [error.split()[1] for error in refused(tmp_path, body)] == [code]


def test_more_uses_of_flags(tmp_path: Path) -> None:
    form = "query q:\n    from sales\n    group by {}\n    select {}\n{}"
    [found] = refused(
        tmp_path, form.format("rollup(region)", "region, f = grouping(region)", "")
    )
    assert " PIE-S2320 " in found
    [found] = refused(
        tmp_path,
        form.format(
            "rollup(region)", f"region, {TOTAL}", "    order by grouping(region)\n"
        ),
    )
    assert " PIE-S2321 " in found and "select the flag under a name" in found
    keys = ", ".join(["region"] * 32)
    [found] = refused(
        tmp_path, form.format("rollup(region)", f"n = grouping_id({keys}), {TOTAL}", "")
    )
    assert found.endswith("function grouping_id: expected at most 31, got 32")
    accepted = "    having grouping(nation) or count() > 1\n    qualify place < 3\n"
    body = form.format(
        "rollup(region, nation)",
        f"region, {TOTAL}, place = rank() window(partition by grouping(nation) order by sum(amount))",
        accepted,
    )
    assert refused(tmp_path, body) == []


@pytest.mark.parametrize(
    ("reader", "errors"),
    [
        # The fact goes through a JOIN, a set operation and another table.
        (
            """query q:
    from sales
    let t = by_nation
    inner join t on t.region == sales.region
    select label = coalesce(t.nation, "All")
""",
            1,
        ),
        (
            """query q:
    from sales
    let t = by_nation
    inner join t on t.region == sales.region
    where not t.all_nations
    select label = coalesce(t.nation, "none")
""",
            0,
        ),
        (
            """table both:
    union all by_nation, by_nation

query q:
    from both
    select label = coalesce(nation, "All")
""",
            1,
        ),
        (
            """table both:
    union all by_nation, by_nation

query q:
    from both
    select label = "All" if all_nations else coalesce(nation, "none")
""",
            0,
        ),
        (
            """table few:
    from by_nation
    where revenue > 3
    select place = nation, total_row = all_nations

query q:
    from few
    where place is None
    select total_row
""",
            1,
        ),
        # The flag of another read of the table says nothing.
        (
            """query q:
    from by_nation
    let t = by_nation
    inner join t on t.level == by_nation.level
    select label = coalesce(by_nation.nation, "none") if not t.all_nations else "All"
""",
            1,
        ),
        # A comparison of a totalled key in `any` is silently false.
        (
            "query q:\n    from by_nation\n    where any(s.region == by_nation.region for s in sales)\n    select level\n",
            1,
        ),
        (
            "query q:\n    from by_nation\n    where not all_regions and any(s.region == by_nation.region for s in sales)\n    select level\n",
            0,
        ),
    ],
)
def test_the_fact_follows_the_column(tmp_path: Path, reader: str, errors: int) -> None:
    found = refused(tmp_path, TOTALS + reader)
    assert [line.split(" ")[1] for line in found] == ["PIE-S2390"] * errors


@pytest.mark.parametrize(
    ("first", "test", "errors"),
    [
        # A test of the other relation's own None.
        ("by_nation", "o.nation is None for o in sales", 0),
        ("by_nation", 'coalesce(o.nation, "x") == "x" for o in sales', 0),
        ("by_nation", "o.nation == by_nation.nation for o in sales", 1),
        # One of the rows that `any` looks through, where a total may lack a match.
        ("sales", "o.nation is None for o in by_nation", 1),
        ("sales", 'coalesce(upper(o.nation), "x") == "x" for o in by_nation', 1),
        ("sales", "o.nation is None and not o.all_nations for o in by_nation", 0),
        ("sales", "o.nation == sales.nation for o in by_nation", 0),
    ],
)
@pytest.mark.parametrize("place", ["where", "select", "beside a JOIN"])
def test_a_name_in_any_reads_the_relation_of_its_row(
    tmp_path: Path, first: str, test: str, errors: int, place: str
) -> None:
    join = f"    let p = sales\n    inner join p on p.region == {first}.region\n"
    query = {
        "where": f"    where any({test})\n    select {first}.region\n",
        "select": f"    select {first}.region, some = any({test})\n",
        "beside a JOIN": f"{join}    where any({test})\n    select {first}.region\n",
    }[place]
    found = refused(tmp_path, f"{TOTALS}query q:\n    from {first}\n{query}")
    assert [line.split(" ")[1] for line in found] == ["PIE-S2390"] * errors


def test_a_key_that_where_keeps_filled_is_never_none(tmp_path: Path) -> None:
    label = 'label = coalesce(nation, "All")'
    body = grouped("nation", label, TOTAL).replace(
        "    group by", "    where sales.nation is not None\n    group by"
    )
    assert found(tmp_path, body) == []


def test_what_is_computed_from_a_totalled_key_can_be_none(tmp_path: Path) -> None:
    """`region` declares no None, but a row that totals the regions has it."""
    body = """def sure(x: Bool) -> Bool: return x

table t:
    from sales
    group by amount, rollup(region)
    select:
        amount
        region
        total = grouping(region)
        european = region == "EU"
        large = amount > 5
        many = count() > 1

query q:
    from t
    select:
        a = sure(european)
        b = sure(large)
        c = sure(many)
"""
    assert refused(tmp_path, body) == [
        "17 PIE-S2395 Invalid argument for def sure at position 1 (x): "
        "expected Bool, got Bool | None"
    ]


def test_a_check_reads_the_groups_of_every_set(tmp_path: Path) -> None:
    rule = """check totals:
    from sales
    group by rollup(region, nation)
    ensure count() > 1 or not grouping(region) or nation is None and grouping(nation)
"""
    assert found(tmp_path, rule) == []


@pytest.mark.parametrize(
    "rule",
    [
        # The analysis adds tests of None of its own, for the condition and the outputs.
        "    from by_nation\n    ensure revenue > 0\n",
        "    from by_nation\n    select nation, revenue\n    ensure revenue > 0\n",
        "    from by_nation\n    where revenue > 1\n    select land = nation, r = revenue + 1\n"
        "    ensure r > 0\n",
        '    from sales\n    group by rollup(region, nation)\n    ensure nation > "A"\n',
        # Flags alone make no aggregate, which the query of the groups has all the same.
        "    from sales\n    group by rollup(region, nation)\n"
        '    ensure grouping(nation) or nation > "A"\n',
        "    from sales\n    group by rollup(region, nation)\n"
        "    ensure grouping_id(region, nation) < 3\n",
        "    from sales\n    group by rollup(region, nation)\n"
        "    select region, whole = grouping(region)\n    ensure not whole\n",
    ],
)
def test_a_check_over_totals_has_no_error_that_it_did_not_write(
    tmp_path: Path, rule: str
) -> None:
    assert found(tmp_path, f"{TOTALS}check c:\n{rule}") == []


def test_a_check_reports_the_test_of_a_total_that_it_wrote(tmp_path: Path) -> None:
    rule = "check c:\n    from by_nation\n    ensure nation is None or revenue > 0\n"
    [line] = refused(tmp_path, TOTALS + rule)
    assert line.startswith("14 PIE-S2390 `nation is None` cannot tell the total over")


def test_explain_says_no_keys_of_a_query_with_sets(tmp_path: Path) -> None:
    path = tmp_path / "main.pietto"
    path.write_text(SHAPE + TOTALS, encoding="utf-8")
    plain = cli.run("explain", str(path))
    assert plain.code == 1
    assert b"PIE-I1000" in plain.err and b"grouping set" in plain.err
    lineage = cli.run("explain", "--lineage", str(path))
    assert lineage.code == 0
    assert "revenue <- aggregate(sum): sales.amount" in lineage.text


@pytest.mark.parametrize("call", ["max({}, {})", "min({}, {})"])
@pytest.mark.parametrize(
    "other", ['"M"', "region", "first(region, order by id)", 'max(nation, "M")']
)
def test_the_larger_of_a_total_and_a_value_tests_none_of_them(
    tmp_path: Path, call: str, other: str
) -> None:
    """It is None with either, in each order of the two."""
    for value in (call.format("nation", other), call.format(other, "nation")):
        body = grouped("region", TOTAL, f"most = {value}")
        assert refused(tmp_path, body) == []
        [error] = refused(tmp_path, body.replace(value, f'coalesce({value}, "?")'))
        assert error.startswith(
            "7 PIE-S2390 `coalesce(..., ...)` cannot tell the total"
        )
        assert "as in `coalesce(..., ...) if not grouping(nation) else ...`" in error


@pytest.mark.parametrize(
    ("value", "tested"),
    [
        ("max(zone, country)", False),
        ("min(country, zone)", False),
        ('(max(zone, "M") if country is not None else "M")', True),
    ],
)
def test_the_larger_of_two_outputs_of_a_check_tests_no_total(
    tmp_path: Path, value: str, tested: bool
) -> None:
    """The condition has the value of each output, which stands in the `select`."""
    check = "check c:\n    from by_nation\n    select zone = region, country = nation\n"
    errors = refused(tmp_path, f'{TOTALS}{check}    ensure {value} > "A"\n')
    assert [error.split(" ")[1] for error in errors] == ["PIE-S2390"] * tested


def test_a_having_reads_the_larger_of_an_output_and_a_total(tmp_path: Path) -> None:
    label = 'label = concat(nation, "!")'
    having = '    having max(label, nation) > "A"\n'
    assert refused(tmp_path, grouped("region", TOTAL, label, more=having)) == []


def test_a_message_repeats_only_what_the_author_wrote(tmp_path: Path) -> None:
    body = grouped(TOTAL, 'name = coalesce("x" if amount > 1 else nation, "?")')
    body = body.replace("rollup(region, nation)", "amount, rollup(nation)")
    [error] = refused(tmp_path, body)
    assert error.startswith("6 PIE-S2390 `coalesce(..., ...)` cannot tell the total")
    assert "over nation from the group whose nation is None" in error


FIRST = '"All" if all_nations else coalesce(nation, "none")'
SECOND = '"All" if again else coalesce(nation, "none")'
COMPUTED = SHAPE.replace(
    "    amount: Int\n",
    "    amount: Int\n    qty: Int | None\n    active: Bool | None\n    day: Date | None\n",
)


def codes(directory: Path, body: str) -> list[str]:
    """What `check` says of totals: a division has a warning of its own."""
    found = cli.check(directory, COMPUTED + body).codes
    return [code for code in found if code != "PIE-S2106"]


@pytest.mark.parametrize(
    "test",
    [
        'coalesce(Text(qty), "All")',
        'coalesce(concat("Nation ", nation), "All")',
        'coalesce(upper(nation), "All")',
        "upper(nation) is None",
        "coalesce(abs(qty), 0)",
        "coalesce(Float(qty), 0.5)",
        "coalesce(qty > 1, False)",
        'coalesce(1 < qty and region == "E", False)',
        "coalesce(1 <= qty <= 3, False)",
        "coalesce(qty in (1, 2), False)",
        'coalesce(nullif(nation, "x"), "All")',
        'coalesce(nation if nation != "x" else None, "All")',
        'coalesce("x" if nation == "A" else nation, "All")',
        'coalesce(coalesce(region, nation), "All")',
        'date_trunc("month", day) is None',
        "same_value(abs(qty), 1)",
    ],
)
def test_a_none_that_a_value_takes_from_a_key_is_read_beside_its_flag(
    tmp_path: Path, test: str
) -> None:
    """In the query itself, over a `let` and over a column of a table between."""
    key = "nation" if "nation" in test else "day" if "day" in test else "qty"
    by = f"rollup(region, {key})"
    own = (
        f"query q:\n    from sales\n    group by {by}\n"
        f"    select region, off = grouping({key}), x = {test}, n = count()\n"
    )
    assert codes(tmp_path, own) == ["PIE-S2390"]
    told = own.replace(f"x = {test}", f"x = None if grouping({key}) else {test}")
    assert codes(tmp_path, told) == []
    value = {"nation": "upper(nation)", "day": "year(day)", "qty": "abs(qty)"}[key]
    table = (
        f"table t:\n    from sales\n    group by {by}\n"
        f"    select region, {key}, off = grouping({key}), n = count()\n\n"
    )
    between = f"table u:\n    from t\n    select v = {value}, off, n\n\n"
    last = '"All"' if key == "nation" else "0"
    for tables, reader in [
        (table, f"    from t\n    let v = {value}\n"),
        (table + between, "    from u\n"),
    ]:
        body = f"{tables}query q:\n{reader}    select x = coalesce(v, {last}){{}}, n\n"
        assert codes(tmp_path, body.format("")) == ["PIE-S2390"]
        assert codes(tmp_path, body.format(" if not off else None")) == []
        assert (
            codes(
                tmp_path,
                body.format("").replace(
                    "    select x", "    where not off\n    select x"
                ),
            )
            == []
        )


@pytest.mark.parametrize(
    ("by", "flags", "test", "errors"),
    [
        # The nation of the outer groups is totalled below, or in both.
        ("nation, rollup(region)", "", 'coalesce(nation, "All")', 1),
        ("nation, all_nations, rollup(region)", "all_nations", FIRST, 0),
        ("rollup(nation)", "again = grouping(nation)", SECOND, 1),
        (
            "all_nations, rollup(nation)",
            "all_nations, again = grouping(nation)",
            SECOND,
            1,
        ),
        (
            "all_nations, rollup(nation)",
            "all_nations, again = grouping(nation)",
            '"All" if all_nations or again else coalesce(nation, "none")',
            0,
        ),
    ],
)
def test_a_total_of_groups_over_totals_needs_both_flags(
    tmp_path: Path, by: str, flags: str, test: str, errors: int
) -> None:
    body = (
        f"{TOTALS}table again:\n    from by_nation\n    group by {by}\n"
        f"    select nation, {flags + ', ' if flags else ''}most = max(revenue)\n\n"
        f"query q:\n    from again\n    select l = {test}\n"
    )
    found = refused(tmp_path, body)
    assert [line.split(" ")[1] for line in found] == ["PIE-S2390"] * errors


@pytest.mark.parametrize(
    ("key", "zero"),
    [
        ("qty + 1", "0"),
        ("qty % 2", "0"),
        ("qty + amount", "0"),
        ("qty / 2", "0"),
        ('nation == "A"', "False"),
        ("1 < qty < 3", "False"),
        ("active and amount > 1", "False"),
        ("-abs(qty) + 1", "0"),
    ],
)
def test_a_computed_key_is_none_where_what_it_reads_is(
    tmp_path: Path, key: str, zero: str
) -> None:
    """Also where the type of such a value does not say whether it can be None."""
    query = "query q:\n    from {source}\n{let}    group by rollup(k)\n    select {select}, n = count()\n"
    let = f"    let k = {key}\n"
    table = f"table t:\n    from sales\n    select k = {key}, id\n\n"
    for tables, own in [
        ("", {"source": "sales", "let": let}),
        (table, {"source": "t", "let": ""}),
    ]:
        for select, code in [
            (f"x = coalesce(k, {zero})", "PIE-S2390"),
            ("k", "PIE-S2393"),
        ]:
            assert codes(tmp_path, tables + query.format(select=select, **own)) == [
                code
            ]
    # What reads fields that are never None there is never None.
    kept = (
        let
        + "    where qty is not None and nation is not None and active is not None\n"
    )
    never = query.format(source="sales", let=kept, select=f"x = coalesce(k, {zero})")
    assert codes(tmp_path, never) == []
    never = never.replace(key, "amount + 1" if zero == "0" else "amount > 1")
    assert codes(tmp_path, never.replace(kept, let.replace(key, "amount * 2"))) == []


@pytest.mark.parametrize(
    ("key", "zero", "filled"),
    [
        ('"none" if nation is None else nation', '"All"', True),
        ('nation if nation is not None else "none"', '"All"', True),
        ("qty + 1 if qty is not None and amount > 1 else 0", "0", True),
        ("0 if qty is None or amount > 1 else qty * 2", "0", True),
        ("qty if not (qty is None) else 0", "0", True),
        ("0 if empty else qty", "0", True),
        ("0 if qty is None else abs(qty) if amount > 1 else 1", "0", True),
        # The other branch, or a test that another column fails.
        ('nation if nation is None else "none"', '"All"', False),
        ('"none" if nation is not None else nation', '"All"', False),
        ("0 if qty is None and amount > 1 else qty", "0", False),
        ("qty if qty is not None or amount > 1 else 0", "0", False),
        ("qty if not (qty is not None) else 0", "0", False),
        ('"none" if qty is None else nation', '"All"', False),
        ('"x" if nation == "A" else nation', '"All"', False),
    ],
)
def test_a_key_that_a_conditional_fills_is_never_none(
    tmp_path: Path, key: str, zero: str, filled: bool
) -> None:
    head = f"    from sales\n    let empty = qty is None\n    let k = {key}\n"
    query = f"    group by rollup(k)\n    select x = coalesce(k, {zero}), n = count()\n"
    errors = [] if filled else ["PIE-S2390"]
    assert codes(tmp_path, f"query q:\n{head}{query}") == errors
    table = f"table t:\n{head}    select k\n\n"
    assert codes(tmp_path, f"{table}query q:\n    from t\n{query}") == errors


def test_a_where_below_keeps_a_computed_key_filled(tmp_path: Path) -> None:
    body = (
        "table t:\n    from sales\n{where}    select v = abs(qty)\n\n"
        "query q:\n    from t\n    group by rollup(v)\n    select x = coalesce(v, 0), n = count()\n"
    )
    assert codes(tmp_path, body.format(where="")) == ["PIE-S2390"]
    where = "    where qty is not None\n"
    assert codes(tmp_path, body.format(where=where)) == []


def test_a_column_that_a_left_join_may_not_find_can_be_none(tmp_path: Path) -> None:
    body = (
        "table few:\n    from sales\n    where amount > 5\n    select id, amount\n\n"
        "query q:\n    from sales\n    left join few on few.id == sales.id\n"
        "    group by rollup({})\n    select x = coalesce({}, 0), n = count()\n"
    )
    of_the_join = body.format("few.amount", "few.amount")
    assert codes(tmp_path, of_the_join) == ["PIE-S2390"]
    assert codes(tmp_path, body.format("sales.amount", "sales.amount")) == []


@pytest.mark.parametrize(
    ("other", "errors"), [("all_nations", []), ("revenue > 100", ["PIE-S2390"])]
)
def test_a_union_shows_a_flag_where_each_of_its_tables_does(
    tmp_path: Path, other: str, errors: list[str]
) -> None:
    """One of them has another value in the column of the flag."""
    body = (
        f"{TOTALS}table one:\n    from by_nation\n    select nation, off = all_nations\n\n"
        f"table two:\n    from by_nation\n    select nation, off = {other}\n\n"
        "table both:\n    union all {}\n\n"
        'query q:\n    from both\n    select l = "All" if off else coalesce(nation, "none")\n'
    )
    assert codes(tmp_path, body.format("one, two")) == errors
    assert codes(tmp_path, body.format("two, one")) == errors


def test_a_key_read_through_many_tables_is_followed_once(tmp_path: Path) -> None:
    """Each table reads the last one twice, so that a key has 2^40 ways to the groups."""
    tables = TOTALS.replace("by_nation", "u0") + "".join(
        f"table u{at + 1}:\n    union all u{at}, u{at}\n\n" for at in range(40)
    )
    for value, expected in [
        ('coalesce(nation, "All")', ["PIE-S2390"]),
        ('"All" if all_nations else coalesce(nation, "none")', []),
    ]:
        body = f"{tables}query q:\n    from u40\n    select label = {value}\n"
        assert [code for code, _ in found(tmp_path, body)] == expected


def way_of(directory: Path, body: str, code: str) -> str:
    """What the one error of `body` says."""
    [message] = refused(directory, body)
    assert f" {code} " in message
    return message


@pytest.mark.parametrize(
    ("body", "way"),
    [
        # A key under another name, in the query of the groups and in a `let`.
        (
            "table t:\n    from sales\n    group by rollup(region, nation)\n"
            "    select region, n = nation, s = sum(amount)\n\n"
            'query q:\n    from t\n    select l = coalesce(n, "All")\n',
            "select `all_nation = grouping(nation)` in t, and test it",
        ),
        (
            "query q:\n    from sales\n    let nat = nation\n    group by rollup(nat)\n"
            '    select l = coalesce(nat, "All"), s = sum(amount)\n',
            "test `grouping(nat)` in the same expression, as in `coalesce(nat, ...) if not grouping(nat) else ...`",
        ),
        # A table between that leaves the flag out.
        (
            TOTALS
            + "table u:\n    from by_nation\n    select place = nation, revenue\n\n"
            'query q:\n    from u\n    select l = coalesce(place, "All")\n',
            "select `all_nations` in u, and test it",
        ),
        (
            TOTALS.replace("all_nations", "subtotal")
            + "table u:\n    from by_nation\n    select place = nation, revenue\n\n"
            "query q:\n    from u\n    let subtotal = revenue + 1\n"
            '    select l = coalesce(place, "All"), subtotal\n',
            "select `subtotal` under an unused name in u, and test it",
        ),
        (
            TOTALS
            + "table u:\n    from by_nation\n    select place = nation, whole = all_nations\n\n"
            "query q:\n    from u\n    where place is not None\n    select whole\n",
            "test `whole` in the same expression, as in `whole or place is not None`",
        ),
        # The number of a level is no condition.
        (
            TOTALS.replace("        all_nations = grouping(nation)\n", "")
            + 'query q:\n    from by_nation\n    select l = coalesce(nation, "All")\n',
            "select `all_nation = grouping(nation)` in by_nation, and test it",
        ),
        # A check has no select.
        (
            "check c:\n    from sales\n    group by rollup(region, nation)\n"
            "    ensure nation is not None\n",
            "test `grouping(nation)` in the same expression, as in `grouping(nation) or nation is not None`",
        ),
        # Both inputs of a JOIN have a nation.
        (
            "query q:\n    from sales\n    let p = sales\n    inner join p on p.id == sales.id\n"
            "    group by rollup(p.nation)\n"
            '    select l = coalesce(p.nation, "All"), n = count()\n',
            "as in `coalesce(p.nation, ...) if not grouping(p.nation) else ...`",
        ),
    ],
)
def test_a_test_of_none_names_a_flag_that_can_be_written(
    tmp_path: Path, body: str, way: str
) -> None:
    assert way in way_of(tmp_path, body, "PIE-S2390")


WINDOW = "query q:\n    from sales\n    group by {by}\n    select {keys}, s = sum(amount), t = sum(sum(amount)) window(){more}\n"


@pytest.mark.parametrize(
    ("by", "keys", "test", "level"),
    [
        (
            "rollup(region, nation)",
            "region, nation, all_n = grouping(nation)",
            "not grouping(nation)",
            "grouping_id(region, nation)",
        ),
        (
            "cube(region, nation)",
            "region",
            "grouping_id(region, nation) == 0",
            "grouping_id(region, nation)",
        ),
        (
            "grouping sets((region), (nation), (id))",
            "id",
            "not grouping(region)",
            "grouping_id(region, nation, id)",
        ),
    ],
)
def test_a_window_over_several_sets_names_what_its_query_can_write(
    tmp_path: Path, by: str, keys: str, test: str, level: str
) -> None:
    body = WINDOW.format(by=by, keys=keys, more="")
    message = way_of(tmp_path, body, "PIE-S2381")
    assert (
        f"keep one set with `having {test}`, or put `{level}` in the `partition by`"
        in message
    )
    for followed in (
        WINDOW.format(by=by, keys=keys, more=f"\n    having {test}"),
        body.replace("window()", f"window(partition by {level})"),
    ):
        assert refused(tmp_path, followed) == []


MANY = [f"k{at}" for at in range(33)]


@pytest.mark.parametrize(
    ("keys", "by", "flags", "select", "test"),
    [
        # No set has every key, so that no level is 0.
        (
            ["region", "nation"],
            "grouping sets((region), (nation))",
            [],
            "grouping_id(region, nation)",
            "level == 1",
        ),
        (
            ["region", "nation"],
            "rollup(region, nation)",
            [],
            "grouping_id(region, nation)",
            "level == 0",
        ),
        # The number of one key is an Int.
        (["region"], "rollup(region)", ["lv = grouping_id(region)"], None, "lv == 0"),
        (
            ["region", "nation"],
            "rollup(region, nation)",
            ["lv = grouping_id(nation)"],
            None,
            "lv == 0",
        ),
        (["region"], "rollup(region)", ["off = grouping(region)"], None, "not off"),
        # One `grouping_id` takes 31 keys.
        (MANY, f"rollup({', '.join(MANY)})", [], "grouping_id(k32)", "level == 0"),
    ],
)
def test_a_total_over_several_sets_names_a_where_that_keeps_one(
    tmp_path: Path,
    keys: list[str],
    by: str,
    flags: list[str],
    select: str | None,
    test: str,
) -> None:
    fields = "".join(f"    {key}: Int\n" for key in MANY)
    text = SHAPE.replace("    amount: Int\n", "    amount: Int\n" + fields)
    table = "table t:\n    from sales\n    group by {by}\n    select {select}\n\n"
    items = [*keys, *flags, "s = sum(amount)"]
    query = "query q:\n    from t\n{where}    select total = sum(s)\n"
    plain = table.format(by=by, select=", ".join(items))
    result = cli.check(tmp_path, text + plain + query.format(where=""))
    [message] = [
        item["message"]
        for item in result.json["diagnostics"]
        if item["code"] == "PIE-S2381"
    ]
    if select is None:
        assert f"keep one set with `where {test}`" in message
        followed = plain
    else:
        assert (
            f"select `level = {select}` in t, and keep one set with `where {test}`"
            in message
        )
        followed = table.format(by=by, select=", ".join([*items, f"level = {select}"]))
    followed += query.format(where=f"    where {test}\n")
    assert cli.check(tmp_path, text + followed).code == 0


ORDERED = """\
query q:
    from sales
    group by rollup(region, nation)
    select region, nation, s = sum(amount){flag}{window}
{order}"""


@pytest.mark.parametrize(
    ("flag", "order", "missing"),
    [
        # The number of the level has the flag of each key.
        (", level = grouping_id(region, nation)", "level, region, nation", None),
        (", off = grouping(nation)", "off, region, nation", None),
        (", level = grouping_id(region, nation)", "region, nation", "`level`"),
        (
            "",
            "region, nation",
            "the flag `grouping(nation)`, which the query must select",
        ),
    ],
)
def test_a_flag_or_a_level_completes_an_order_over_several_sets(
    tmp_path: Path, flag: str, order: str, missing: str | None
) -> None:
    """In the query itself, in one of its windows and in a later query."""
    clause = f"    order by {order}\n    limit 3\n"
    own = ORDERED.format(flag=flag, window="", order=clause)
    table = ORDERED.format(flag=flag, window="", order="").replace("query q", "table t")
    shown = "".join(f", {name}" for name in ("off", "level") if name in flag)
    later = (
        f"{table}\nquery q:\n    from t\n    select region, nation, s{shown}\n{clause}"
    )
    window = ", r = row_number() window(order by {})"
    named = order.replace("off", "grouping(nation)")
    named = named.replace("level", "grouping_id(region, nation)")
    of_window = ORDERED.format(flag=flag, window=window.format(named), order="")
    if missing is None:
        for body in (own, later, of_window):
            assert refused(tmp_path, body) == []
        return
    assert f"end it with {missing}" in way_of(tmp_path, own, "PIE-S2389")
    message = way_of(tmp_path, of_window, "PIE-S2389")
    flag = "grouping_id(region, nation)" if "level" in flag else "grouping(nation)"
    assert f"end it with `{flag}`" in message
    followed = of_window.replace(f"order by {named}", f"order by {named}, {flag}")
    assert refused(tmp_path, followed) == []


@pytest.mark.parametrize(
    ("key", "field"),
    [
        ("qty is None", "qty"),
        ("qty is not None", "qty"),
        ("not (qty is None)", "qty"),
        ("1 if qty is None else 0", "qty"),
        ("same_value(qty, 1)", "qty"),
        ("coalesce(qty, 0)", "qty"),
        ("qty > 1", "qty"),
        ("qty + 1", "qty"),
        ("qty in (1, 2)", "qty"),
        ('coalesce(nation, "-")', "nation"),
        ('region == "E"', "region"),
        ("upper(region)", "region"),
        ("id % 2", "id"),
        ("Text(id)", "id"),
    ],
)
def test_a_key_does_not_follow_from_what_another_set_totals(
    tmp_path: Path, key: str, field: str
) -> None:
    """`field` is None in each total over it, whatever `k` was computed from: those totals tie. In the
    query itself, in one of its windows and in a later query."""
    head = f"    from sales\n    let k = {key}\n    group by k, rollup({field})\n"
    select = f"    select k, {field}, off = grouping({field}), s = sum(amount)"
    end = f"    order by {{}}{field}, off\n    limit 4\n"
    window = f", r = row_number() window(order by {{}}{field}, grouping({field}))\n"
    later = f"query q:\n    from t\n    select k, {field}, off, s\n"
    for body in [
        f"query q:\n{head}{select}\n{end}",
        f"query q:\n{head}{select}{window}",
        f"table t:\n{head}{select}\n\n{later}{end}",
    ]:
        assert codes(tmp_path, body.format("")) == ["PIE-S2389"]
        assert codes(tmp_path, body.format("k, ")) == []


@pytest.mark.parametrize(
    ("by", "order", "accepted"),
    [
        # The subtotals of the months have one level, and no day.
        ("rollup(month, day)", "level, day", False),
        ("rollup(month, day)", "level, day, month", True),
        # Each set with the month has the day, or the flag tells which one has.
        ("month, day, rollup(region)", "day, region", True),
        ("rollup(day, month)", "day, off_day, off_month", True),
        ("rollup(day, month)", "day, off_day", False),
        # `one` is None in the total over it alone.
        ("one, rollup(region)", "region", True),
        ("rollup(one, region)", "region", False),
    ],
)
def test_a_computed_key_follows_where_each_of_its_sets_has_what_it_reads(
    tmp_path: Path, by: str, order: str, accepted: bool
) -> None:
    keys = [name for name in ("one", "month", "day", "region") if name in by]
    flags = {
        "level": "level = grouping_id(month, day)",
        "off_day": "off_day = grouping(day)",
        "off_month": "off_month = grouping(month)",
    }
    shown = keys + [flag for name, flag in flags.items() if name in order]
    body = (
        'query q:\n    from sales\n    let month = date_trunc("month", day)\n    let one = 1\n'
        f"    group by {by}\n    select {', '.join(shown)}, s = sum(amount)\n"
        f"    order by {order}\n    limit 4\n"
    )
    found = codes(tmp_path, body)
    assert [code for code in found if code != "PIE-S2393"] == (
        [] if accepted else ["PIE-S2389"]
    )


def test_a_total_over_a_computed_key_has_another_value_of_it(tmp_path: Path) -> None:
    """Each `qty` has two rows, the group with its `k` and the total over `k`: they tie."""
    body = (
        "table t:\n    from sales\n    let k = qty is None\n    group by qty, rollup(k)\n"
        "    select qty, k, off = grouping(k), s = sum(amount)\n\n"
        "query q:\n    from t\n    select qty, x = first_value(k) window(order by qty{})\n"
    )
    assert codes(tmp_path, body.format("")) == ["PIE-S2389"]
    assert codes(tmp_path, body.format(", off")) == []


def test_a_window_names_the_group_key_that_its_order_lacks(tmp_path: Path) -> None:
    """It can read a key that the query does not select, under a plain `group by` too."""
    body = (
        "query q:\n    from sales\n    group by region, nation\n    select nation, s = sum(amount), "
        "r = row_number() window(order by nation{})\n    having sum(amount) > 1\n"
    )
    message = way_of(tmp_path, body.format(""), "PIE-S2389")
    assert "end it with `region`" in message
    assert refused(tmp_path, body.format(", region")) == []


def test_an_order_names_a_key_that_a_where_fixes(tmp_path: Path) -> None:
    """It has one value in the input, and None in each total over it."""
    body = (
        'query q:\n    from sales\n    where region == "E"\n    group by rollup(region, nation)\n'
        "    select {}nation, off = grouping(nation), s = sum(amount){}\n"
    )
    end = "    order by {}nation, off\n    limit 2\n"
    window = ", r = row_number() window(order by {}nation, grouping(nation))"
    own = way_of(tmp_path, body.format("", "") + end.format(""), "PIE-S2389")
    assert "end it with the group key `region`, which the query must select" in own
    shown = body.format("region, ", "") + end
    assert "end it with `region`" in way_of(tmp_path, shown.format(""), "PIE-S2389")
    assert refused(tmp_path, shown.format("region, ")) == []
    of_window = way_of(tmp_path, body.format("", window.format("")), "PIE-S2389")
    assert "end it with `region`" in of_window
    assert refused(tmp_path, body.format("", window.format("region, "))) == []


@pytest.mark.parametrize(
    ("body", "accepted"),
    [
        # What a WHERE fixes is None in the total, and one row has two groups.
        (
            'query q:\n    from sales\n    where region == "E"\n    group by rollup(region)\n'
            "    select region, n = count()\n    limit 1\n",
            False,
        ),
        (
            "table one:\n    from sales\n    select region, id\n    order by id\n    limit 1\n\n"
            "query q:\n    from one\n    group by rollup(region)\n"
            "    select region, n = count()\n    limit 1\n",
            False,
        ),
        (
            "table one:\n    from sales\n    select region, id\n    order by id\n    limit 1\n\n"
            "query q:\n    from one\n    group by rollup(region)\n"
            "    select region, n = count()\n    limit 2\n",
            True,
        ),
    ],
)
def test_the_rows_of_several_sets_are_counted_for_each(
    tmp_path: Path, body: str, accepted: bool
) -> None:
    assert [code for code, _ in found(tmp_path, body)] == (
        [] if accepted else ["PIE-S2389"]
    )


def test_a_where_of_a_table_between_tells_the_none_apart(tmp_path: Path) -> None:
    body = (
        TOTALS
        + "table few:\n    from by_nation\n    where {}\n    select nation, revenue\n\n"
        'query q:\n    from few\n    select label = coalesce(nation, "none"), revenue\n'
    )
    for test, expected in [
        ("not all_nations", []),
        ("all_nations == False", []),
        ("level == 0", []),
        ("revenue > 0", ["PIE-S2390"]),
    ]:
        assert [code for code, _ in found(tmp_path, body.format(test))] == expected


@pytest.mark.parametrize(
    ("form", "warned"),
    [("region", []), ("region, rollup(nation)", []), ("rollup(region)", ["PIE-S2384"])],
)
def test_an_ordered_value_of_the_total_of_no_row_can_be_none(
    tmp_path: Path, form: str, warned: list[str]
) -> None:
    """The set `()` has its row without input, where a plain group always has a row."""
    body = (
        f"table t:\n    from sales\n    group by {form}\n"
        "    select region, least = first(amount, order by id), n = count()\n\n"
        "query q:\n    from t\n    where least not in (1, 2)\n    select n\n"
    )
    assert [code for code, _ in found(tmp_path, body)] == warned


@pytest.mark.parametrize("shown", ["nation", "sales.nation", "land"])
@pytest.mark.parametrize("key", ["nation", "sales.nation", "land"])
def test_a_key_is_known_by_each_name_of_its_field(
    tmp_path: Path, key: str, shown: str
) -> None:
    def query(*more: str) -> str:
        lines = [f"group by rollup(region, {key})", "select:"]
        lines += [f"    {item}" for item in ("region", f"n = {shown}", *more, TOTAL)]
        return (
            "table t:\n    from sales\n    let land = sales.nation\n"
            + "".join(f"    {line}\n" for line in lines)
            + '\nquery u:\n    from t\n    select label = coalesce(n, "All"), revenue\n'
        )

    assert found(tmp_path, query()) == [("PIE-S2393", 7), ("PIE-S2390", 12)]
    # Its flag, by any of the names, tells the two kinds of None apart in the query itself.
    flagged = query(f"f = grouping({shown})")
    assert [code for code, _ in found(tmp_path, flagged)] == ["PIE-S2390"]


def test_a_total_flag_needs_an_unused_name_in_both_messages(tmp_path: Path) -> None:
    body = """table totals:
    from sales
    group by rollup(nation)
    select nation, all_nation = count()

query display:
    from totals
    select label = coalesce(nation, "All")
"""
    result = cli.check(tmp_path, SHAPE + body)
    assert result.codes == ["PIE-S2393", "PIE-S2390"]
    for diagnostic in result.json["diagnostics"]:
        assert "all_nation = grouping" not in diagnostic["message"]
        assert "`grouping(nation)` under a short unused name" in diagnostic["message"]
    free = body.replace(
        "all_nation = count()", "all_nation = count(), subtotal = grouping(nation)"
    )
    free = free.replace(
        'coalesce(nation, "All")', '"All" if subtotal else coalesce(nation, "-")'
    )
    assert found(tmp_path, free) == []


@pytest.mark.parametrize(
    ("value", "spec", "parameter", "actual"),
    [
        ("grouping_id(region)", "order by {}, fit(num)", "Bool", "Int"),
        ("grouping_id(region)", "order by fit({})", "Bool", "Int"),
        ("grouping(region)", "order by {}, fit(num)", "Int", "Bool"),
        ("count()", "partition by {}, fit(num) order by region", "Bool", "Int"),
        ("count()", "order by {} + 1, fit(num) + 1", "Text", "Int"),
    ],
)
@pytest.mark.parametrize("named", [False, True])
def test_each_window_key_checks_its_own_def_argument(
    tmp_path: Path, value: str, spec: str, parameter: str, actual: str, named: bool
) -> None:
    spec = spec.format(value)
    declaration = f"    let w = window({spec})\n" if named else ""
    window = "window w" if named else f"window({spec})"
    body = f"""def fit(a: {parameter}) -> {parameter}: return a

query q:
    from sales
{declaration}    group by region
    select region, num = {value}, n = count(), place = rank() {window}
"""
    assert refused(tmp_path, body) == [
        f"{5 if named else 6} PIE-S2395 Invalid argument for def fit at position 1 (a): "
        f"expected {parameter}, got {actual}"
    ]
    assert refused(tmp_path, body.replace(parameter, actual)) == []


def test_a_window_checks_a_def_argument_shared_with_a_subtotal_flag(
    tmp_path: Path,
) -> None:
    body = """def fit(a: Text) -> Text: return a

query q:
    from sales
    group by rollup(region)
    select region, num = grouping_id(region), n = count(), place = rank() window(order by fit(num))
"""
    assert refused(tmp_path, body) == [
        "6 PIE-S2395 Invalid argument for def fit at position 1 (a): expected Text, got Int"
    ]
    assert refused(tmp_path, body.replace("Text", "Int")) == []


@pytest.mark.parametrize("key", ["sales.region", "fixed"])
def test_a_flag_cannot_discard_an_inlined_call_around_a_key(
    tmp_path: Path, key: str
) -> None:
    body = f"""def fit(a: Bool) -> Bool: return a

query q:
    from sales
    let fixed = 7
    group by region, rollup(fixed)
    select region, n = count(), w = rank() window(order by grouping_id(region), grouping_id(fit({key})))
"""
    assert found(tmp_path, body) == [("PIE-S2117", 7)]
    assert refused(tmp_path, body.replace(f"fit({key})", key)) == []


@pytest.mark.parametrize(
    ("first", "second"),
    [
        ("fit(count())", "fit(count())"),
        ("fit(num) + 1", "fit(num) + 1"),
        ("count(fit(id))", "count(fit(id))"),
        ("fit(grouping_id(region))", "fit(grouping_id(region))"),
        ("fit(count()) + 1", "fit(count() + 1)"),
        ("count(fit(id))", "fit(count(id))"),
        ("fit(count(id))", "count(fit(id))"),
        ("fit(grouping_id(region))", "fit(num)"),
    ],
)
def test_shared_window_columns_check_every_call(
    tmp_path: Path, first: str, second: str
) -> None:
    body = f"""def fit(a: Bool) -> Bool: return a

query q:
    from sales
    group by rollup(region)
    select region, num = count(), pos = rank() window(
        order by {first},
                 {second})
"""
    assert found(tmp_path, body) == [("PIE-S2395", 7), ("PIE-S2395", 8)]
    assert found(tmp_path, body.replace("Bool", "Int")) == []


@pytest.mark.parametrize("key", ["{}(max(price))", "count({}(price))"])
def test_window_decimal_arguments_report_each_narrowing(
    tmp_path: Path, key: str
) -> None:
    names = ["smaller", "narrower", "smaller"]
    first, second, third = (key.format(name) for name in names)
    body = f"""def smaller(a: Decimal(6, 1) | None) -> Decimal | None: return a
def narrower(a: Decimal(6, 1) | None) -> Decimal | None: return a

query q:
    from sales
    group by rollup(region)
    select region, n = {first}, pos = rank() window(
        order by {second},
                 {third})
"""
    source = SHAPE.replace("amount: Int", "price: Decimal(6, 2) | None") + body
    result = cli.check(tmp_path, source)
    errors = result.json["diagnostics"]
    codes = ["PIE-S2315", "PIE-S2395"] if key.startswith("count") else ["PIE-S2395"]
    assert [item["code"] for item in errors] == codes * 3
    calls = [item for item in errors if item["code"] == "PIE-S2395"]
    for line, (item, name) in enumerate(zip(calls, names, strict=True), 7):
        assert item["location"]["line"] == SHAPE.count("\n") + line
        assert item["message"].startswith(f"Invalid argument for def {name} ")


@pytest.mark.parametrize(
    ("field", "parameter", "aggregate"),
    [
        ("id", "Bool", "count"),
        ("id", "Bool", "sum"),
        ("nation", "Text", "count"),
        ("id", "Bool", "max"),
    ],
)
@pytest.mark.parametrize("place", ["selected", "window", "both"])
def test_shared_aggregate_checks_each_let_argument(
    tmp_path: Path, field: str, parameter: str, aggregate: str, place: str
) -> None:
    direct = f"{aggregate}({field})"
    call = f"{aggregate}(fit(a))"
    selected = f"v = {call if place == 'selected' else direct}, "
    keys = direct if place == "selected" else call
    if place == "both":
        selected = ""
        keys = f"{call}, {direct}"
    body = f"""def fit(z: {parameter}) -> {parameter}: return z
query q:
    from sales
    let a = {field}
    group by rollup(region)
    select {selected}pos = rank() window(order by {keys})
"""
    actual = "Text | None" if field == "nation" else "Int"
    assert refused(tmp_path, body) == [
        f"6 PIE-S2395 Invalid argument for def fit at position 1 (z): expected {parameter}, got {actual}"
    ]
    assert found(tmp_path, body.replace(parameter, actual)) == []


@pytest.mark.parametrize("aggregate", ["median({})", "quantile({}, 0.5)"])
@pytest.mark.parametrize("first", [True, False])
def test_shared_percentile_keeps_the_field_rename(
    tmp_path: Path, aggregate: str, first: bool
) -> None:
    alias, call = aggregate.format("a"), aggregate.format("take(id)")
    selected, key = (alias, call) if first else (call, alias)
    body = f"""def take(z: Int) -> Int: return z
query q:
    from sales
    let a = id
    group by rollup(region)
    select v = {selected}, pos = rank() window(order by {key})
"""
    assert found(tmp_path, body) == []
    assert found(tmp_path, body.replace("take(id)", "take(a)")) == [("PIE-S2315", 6)]


@pytest.mark.parametrize("inside", ["id", "a"])
@pytest.mark.parametrize(
    "form", ["outerbad({})", "outerbad({} + 1)", "outerbad({}) + 1"]
)
def test_shared_aggregate_keeps_a_failed_inner_call_unknown(
    tmp_path: Path, inside: str, form: str
) -> None:
    body = f"""def bad(z: Bool) -> Bool: return z
def outerbad(z: Text) -> Text: return z
query q:
    from sales
    let a = id
    group by rollup(region)
    select v = count(id), pos = rank() window(
        order by {form.format(f"count(bad({inside}))")},
                 {form.format("count(id)")})
"""
    assert refused(tmp_path, body) == [
        "8 PIE-S2395 Invalid argument for def bad at position 1 (z): expected Bool, got Int",
        "9 PIE-S2395 Invalid argument for def outerbad at position 1 (z): expected Text, got Int",
    ]


@pytest.mark.parametrize("scale", [1, 2])
@pytest.mark.parametrize("clause", ["order", "partition"])
def test_compound_window_keys_report_each_aggregate_cast(
    tmp_path: Path, scale: int, clause: str
) -> None:
    body = f"""def fit(z: Decimal(7, {scale}) | None) -> Decimal | None: return z
query q:
    from sales
    group by rollup(region)
    select region, pos = rank() window(
        {clause} by count(fit(m)) + 1,
                 count(fit(m)) + 1{" order by region" if clause == "partition" else ""})
"""
    source = SHAPE.replace("amount: Int", "m: Decimal(6, 2) | None") + body
    errors = cli.check(tmp_path, source).json["diagnostics"]
    codes = ["PIE-S2315", "PIE-S2395"] if scale == 1 else ["PIE-S2315"]
    assert [
        (item["code"], item["location"]["line"] - SHAPE.count("\n")) for item in errors
    ] == [(code, line) for line in (6, 7) for code in codes]


def test_shared_aggregate_keeps_an_independent_parameter_error(tmp_path: Path) -> None:
    body = """def bad(z: Bool) -> Bool: return z
def both(a: Text, b: Text) -> Bool: return a == b
query q:
    from sales
    group by rollup(region)
    select v = both(count(bad(id)), count(id)), pos = rank() window(order by count(id))
"""
    assert refused(tmp_path, body) == [
        "6 PIE-S2395 Invalid argument for def both at position 2 (b): expected Text, got Int",
        "6 PIE-S2395 Invalid argument for def bad at position 1 (z): expected Bool, got Int",
    ]


@pytest.mark.parametrize("aggregate", ["stddev", "variance", "pstdev", "pvariance"])
def test_shared_statistic_cannot_hide_an_unsupported_let(
    tmp_path: Path, aggregate: str
) -> None:
    body = f"""def take(z: Int) -> Int: return z
query q:
    from sales
    let a = id
    group by rollup(region)
    select v = {aggregate}(take(id)), pos = rank() window(order by {aggregate}(a))
"""
    assert found(tmp_path, body) == [("PIE-S2315", 6)]
    assert found(tmp_path, body.replace(f"{aggregate}(a)", f"{aggregate}(id)")) == []


@pytest.mark.parametrize(
    "first", ["required(m)", "rank() window(order by required(m))"]
)
def test_shared_group_key_checks_independent_calls(tmp_path: Path, first: str) -> None:
    body = f"""def required(a: Decimal(6, 2)) -> Decimal: return a
def wrong(a: Int | None) -> Int | None: return a
query q:
    from sales
    group by rollup(m)
    select n = count(), v = {first}, pos = rank() window(order by wrong(m))
"""
    source = SHAPE.replace("amount: Int", "m: Decimal(6, 2) | None") + body
    errors = cli.check(tmp_path, source).json["diagnostics"]
    assert [(item["code"], item["message"]) for item in errors] == [
        (
            "PIE-S2395",
            "Invalid argument for def required at position 1 (a): expected Decimal, got Decimal | None",
        ),
        (
            "PIE-S2395",
            "Invalid argument for def wrong at position 1 (a): expected Int | None, got Decimal | None",
        ),
    ]


@pytest.mark.parametrize(
    "aggregate", ["count(take(id) > 0)", "count_distinct(take(id) + 1)"]
)
def test_shared_keys_report_each_unsupported_argument(
    tmp_path: Path, aggregate: str
) -> None:
    body = f"""def take(t: Int) -> Int: return t
query q:
    from sales
    group by rollup(region)
    select v = {aggregate}, pos = rank() window(
        order by {aggregate},
                 {aggregate})
"""
    assert found(tmp_path, body) == [("PIE-S2315", line) for line in (5, 6, 7)]
