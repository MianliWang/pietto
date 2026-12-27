"""`model NAME:` blocks (Q15) as `pietto check` checks them in a single file: what a model
declares, and each declaration that it refuses, where the fault stands."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_semantic_models import (
    ADDS_TWICE,
    MODELS,
    NONE,
    REFUSED,
    SCHEMA,
    STORED_JOIN,
    SUMS,
    places,
)
from pietto.cli import main

BEFORE = SCHEMA.count("\n")
QUERY = "\nquery q:\n    from orders\n    select:\n        o_orderkey\n"


def _check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str, *options: str
) -> list[tuple[str, int, int, str]]:
    path = tmp_path / "models.pietto"
    path.write_text(source, encoding="utf-8")
    code = main(["check", str(path), "--format", "json", *options])
    found = json.loads(capsys.readouterr().out)["diagnostics"]
    assert code == (1 if any(d["severity"] == "error" for d in found) else 0)
    return [
        (d["code"], d["location"]["line"], d["location"]["column"], d["message"])
        for d in found
    ]


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_the_tpch_models_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    assert _check(tmp_path, capsys, SCHEMA + MODELS + QUERY, "--check-mode", mode) == []


@pytest.mark.parametrize("name", REFUSED)
def test_a_declaration_is_refused_where_its_fault_stands(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    marked, code, accepted = REFUSED[name]
    models, expected = places(marked, BEFORE)
    found = _check(tmp_path, capsys, SCHEMA + models)
    assert [(c, line, column) for c, line, column, _ in found] == [
        (code, *place) for place in expected
    ]
    assert _check(tmp_path, capsys, SCHEMA + accepted) == []


def test_a_cycle_names_its_members(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    models, _ = places(REFUSED["a cycle through two models"][0], BEFORE)
    [(_, _, _, message)] = _check(tmp_path, capsys, SCHEMA + models)
    assert message == (
        "Member x of model orders depends on itself: orders.x -> lineitem.y -> orders.x"
    )


def test_an_unknown_field_of_a_member_is_the_field_diagnostic(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = SCHEMA + "model orders:\n    x = sum(o_totalpric)\n"
    [(code, line, column, message)] = _check(tmp_path, capsys, source)
    assert (code, line, column) == ("PIE-S2102", BEFORE + 2, 13)
    assert "o_totalprice" in message


def test_an_unknown_row_hides_no_other_error_of_its_member(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = SCHEMA + (
        "model orders:\n    d = o_custkey\n    x = max(coalesce(d, 1)) + sum(zz.q)\n"
    )
    found = _check(tmp_path, capsys, source)
    line = BEFORE + 3
    assert [item[:3] for item in found] == [
        ("PIE-S2315", line, 9),
        ("PIE-S2102", line, 35),
    ]


def test_a_sum_of_none_alone_has_no_type(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = SCHEMA + (
        "model customer:\n    nothing = None\n    none = sum(nothing)\n    more = none + 1\n\n"
        "model orders:\n    customer = customer on OrderCustomer(orders, customer)\n"
        "    far = customer.none\n    both = far + sum(o_custkey)\n"
    )
    assert _check(tmp_path, capsys, source) == []


def test_members_are_read_through_paths_and_in_groups(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    models = """model customer:
    nation = nation on CustomerNation(customer, nation)
    big = c_custkey > FLOOR
    customers = count()

model orders:
    customer = customer on OrderCustomer(orders, customer)
    lines = lineitem on LineOrder(lines, orders)
    nation_name = customer.nation.n_name
    big_customer = orders.customer.big
    year = date_trunc("year", o_orderdate)
    urgent = o_orderpriority == "1-URGENT"
    first_year = min(year)
    nations = count_distinct(customer.nation.n_nationkey)
    big_total = sum(o_totalprice if customer.big else 0)
    urgent_orders = sum(1 for o in group if o.urgent)
    weighted = sum(orders.o_totalprice * customer.c_nationkey)
    qualified = sum(orders.o_custkey if orders.urgent else 0)
    any_big = any(o.customer.big for o in group)
    all_big = all(o.customer.big for o in group)
    last_priority = last(o_orderpriority, order by o_orderkey)
    segments = string_agg(customer.c_mktsegment, ",", order by o_orderkey)
    urgent_share = Float(urgent_orders) / order_count if order_count > 0 else None
    order_count = count()
    lines_per_order = Float(lines.line_count) / order_count
    both = lines.line_count + customer.customers + order_count
    share = Float(order_count) / total(order_count)

model lineitem:
    order = orders on LineOrder(lineitem, order)
    line_count = count()
    nation_name = order.customer.nation.n_name
"""
    source = "FLOOR: Int = 7\n\n" + SCHEMA + models
    assert _check(tmp_path, capsys, source, "--check-mode", "strict") == []


@pytest.mark.parametrize(
    ("member", "hint"),
    [
        ("order_totl", "did you mean `order_total`?"),
        ("total(order_totl)", "did you mean `order_total`?"),
        ("customer.custmers", "did you mean `customer.customers`?"),
    ],
)
def test_a_misspelled_member_is_told_its_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], member: str, hint: str
) -> None:
    source = SCHEMA + (
        "model customer:\n    customers = count()\n\n"
        "model orders:\n    customer = customer on OrderCustomer(orders, customer)\n"
        f"    order_total = sum(o_totalprice)\n    x = {member}\n"
    )
    [(code, _, _, message)] = _check(tmp_path, capsys, source)
    assert code == "PIE-S2102" and message.endswith(hint), message


def test_an_advice_in_a_model_is_one_that_it_can_follow(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A query would compute the value in a query of its own, which a model has not."""

    head = (
        "model orders:\n    customer = customer on OrderCustomer(orders, customer)\n"
        "    lines = lineitem on LineOrder(lines, orders)\n"
    )
    for member, text, followed in [
        (
            "sum(coalesce(customer.c_custkey, 0))",
            "define the expression under a name as a dimension of the model and `sum` that name",
            "    v = coalesce(customer.c_custkey, 0)\n    x = sum(v)\n",
        ),
        (
            "any(l.l_quantity > 1 for l in lines)",
            "define the aggregate in model lineitem, over `for x in group`, and read it as "
            "lines.NAME",
            "    x = lines.big\n\nmodel lineitem:\n"
            "    big = any(x.l_quantity > 1 for x in group)\n",
        ),
        # What reads the row of the member too cannot stand in the model of the other relation.
        (
            "o_custkey in customer",
            "declare one to customer whose `on` has this equality, and read a key of it, as "
            "`PATH.KEY is not None`",
            "    p = customer on p.c_custkey == o_custkey\n    x = p.c_custkey is not None\n",
        ),
        (
            "o_custkey not in customer",
            "`PATH.KEY is None`",
            "    p = customer on p.c_custkey == o_custkey\n    x = p.c_custkey is None\n",
        ),
        (
            "any(n.n_nationkey == o_custkey for n in nation)",
            "declare one to nation whose `on` has this test, and read a key of it, as "
            "`PATH.KEY is not None`",
            "    p = nation on p.n_nationkey == o_custkey\n    x = p.n_nationkey is not None\n",
        ),
        (
            "any(l.l_linenumber == orders.o_custkey for l in lines)",
            "declare one to lineitem whose `on` has the condition of path lines and this test",
            "    p = lineitem on LineOrder(p, orders) and p.l_linenumber == o_custkey\n"
            "    x = p.l_orderkey is not None\n",
        ),
        # Nor does it read a member of its model or another path, and `group` is no relation.
        (
            "o_custkey in group",
            "reads the rows of its relation and of its paths, no other relation; declare a path",
            "    x = max(o_custkey)\n",
        ),
        (
            "customer.c_nationkey in nation",
            "reads the rows of its relation and of its paths, no other relation; declare a path",
            "    x = customer.lies\n\nmodel customer:\n"
            "    n = nation on n.n_nationkey == c_nationkey\n"
            "    lies = n.n_nationkey is not None\n",
        ),
        (
            "sum(l.l_quantity * o_custkey for l in lines)",
            "define the aggregate in model lineitem, over `for x in group`, where a path to orders "
            "gives its fields, and read it as lines.NAME",
            "    x = lines.big\n\nmodel lineitem:\n"
            "    order = orders on LineOrder(lineitem, order)\n"
            "    big = sum(l_quantity * order.o_custkey)\n",
        ),
        (
            "sum(c.c_nationkey + o_custkey for c in customer)",
            "Path customer reaches one row at most: read its fields as customer.NAME, outside `for`",
            "    x = customer.c_nationkey + o_custkey\n",
        ),
    ]:
        source = SCHEMA + head + f"    x = {member}\n"
        [(_, _, _, message)] = _check(tmp_path, capsys, source)
        assert text in message, message
        assert _check(tmp_path, capsys, SCHEMA + head + followed) == []


def test_a_count_through_a_path_is_never_none(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = SCHEMA + (
        "def same(x: Int) -> Int: return x\n\n"
        "model lineitem:\n    n = count()\n    first_line = min(l_linenumber)\n\n"
        "model orders:\n    lines = lineitem on LineOrder(lines, orders)\n"
        "    x = same(lines.n)\n    y = same(lines.first_line)\n"
    )
    [(code, line, *_)] = _check(tmp_path, capsys, source)
    assert (code, line) == ("PIE-S2395", source.count("\n"))


def test_what_is_read_through_a_path_may_be_none(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    model = (
        "def shout(t: Text) -> Text: return upper(t)\n\n"
        "model customer:\n    segment = c_mktsegment\n\n"
        "model orders:\n    p = customer on p.c_custkey == o_custkey\n    x = shout({})\n"
    )
    for read, codes in [
        ("p.c_mktsegment", ["PIE-S2395"]),
        ("p.segment", ["PIE-S2395"]),
        ('coalesce(p.segment, "none")', []),
        ("o_orderpriority", []),
    ]:
        found = _check(tmp_path, capsys, SCHEMA + model.format(read))
        assert [code for code, *_ in found] == codes, read


def test_a_sum_of_a_measure_is_never_none(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert _check(tmp_path, capsys, SUMS.format("whole(sum(id))")) == []
    for member in NONE:
        [found] = _check(tmp_path, capsys, SUMS.format(member))
        assert (found[0], "$" in found[3]) == ("PIE-S2395", False), member
    # A query's own sum is the same.
    query = "\nquery q:\n    from work\n    select:\n        x = whole({}(id))\n"
    assert _check(tmp_path, capsys, SUMS.format("count()") + query.format("sum")) == []
    text = SUMS.format("count()") + query.format("max")
    [found] = _check(tmp_path, capsys, text)
    assert found[0] == "PIE-S2395"


def test_a_message_holds_the_text_of_the_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    head = (
        "model orders:\n    customer = customer on OrderCustomer(orders, customer)\n"
        "    big = customer.c_custkey > 3\n"
    )
    for member, text in [
        ("Float(sum(o_custkey)) + sum(o_totalprice)", "Float(sum(o_totalprice))"),
        ("sum(o_custkey if customer.c_custkey else 0)", ""),
        ("sum(big)", "o.big"),
        ("Float(o_custkey) + customer.c_custkey * o_totalprice", "customer.c_custkey"),
    ]:
        [(_, _, _, message)] = _check(
            tmp_path, capsys, SCHEMA + head + f"    x = {member}\n"
        )
        assert text in message and "$" not in message, message


def test_the_size_of_a_member_is_that_of_what_is_written_out(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Each member doubles the one before: refused where 1000 nodes are passed, once."""

    members = "    d0 = o_custkey\n"
    members += "".join(f"    d{n} = d{n - 1} + d{n - 1}\n" for n in range(1, 30))
    [(code, line, column, message)] = _check(
        tmp_path, capsys, SCHEMA + "model orders:\n" + members
    )
    assert (code, line, column) == ("PIE-S2399", BEFORE + 11, 5)
    assert (
        "member d9 of model orders has 1023 expression nodes nested 10 deep" in message
    )


@pytest.mark.parametrize(
    ("start", "step", "refused", "size"),
    [
        # Each read is a step of its path and the member.
        ("o_custkey", "a.d{0} + b.d{0}", 8, "1021 expression nodes nested 17 deep"),
        ("count()", "a.d{0} + b.d{0}", 8, "1021 expression nodes nested 17 deep"),
        # A dimension counts in an aggregate too, whose rows have it by its name.
        ("o_custkey", "d{0} + d{0}", 9, "1023 expression nodes nested 10 deep"),
        # A call counts as what the analysis writes for it, as often as that reads its argument.
        ("o_custkey", "max(a.d{0}, 1)", 8, "1786 expression nodes nested 25 deep"),
        ("o_custkey", "max(1, a.d{0})", 4, "1106 expression nodes nested 17 deep"),
        ("o_custkey", "max(a.d{0}, CUT)", 8, "1786 expression nodes nested 25 deep"),
        ("o_custkey", "max(a.d{0}, one)", 8, "1786 expression nodes nested 25 deep"),
        ("o_custkey", "max(d{0}, UNDER)", 7, "1652 expression nodes nested 23 deep"),
        ("o_custkey", "twice(a.d{0})", 8, "1021 expression nodes nested 17 deep"),
        ("o_custkey", "twice(d{0})", 9, "1023 expression nodes nested 10 deep"),
        ("o_custkey", "four(a.d{0})", 5, "3411 expression nodes nested 16 deep"),
        ("count()", "four(a.d{0})", 5, "3411 expression nodes nested 16 deep"),
        ("o_custkey", "clamp(a.d{0})", 5, "1453 expression nodes nested 21 deep"),
    ],
)
def test_what_is_read_through_a_path_or_an_aggregate_counts_as_written_out(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    start: str,
    step: str,
    refused: int,
    size: str,
) -> None:
    members = f"    d0 = {start}\n"
    members += "".join(f"    d{n} = {step.format(n - 1)}\n" for n in range(1, 30))
    paths = "".join(
        f"    {path} = orders on {path}.o_orderkey == orders.o_custkey\n"
        for path in "ab"
    )
    before = (
        "CUT: Int = 100\nUNDER: Int = -100\n\n"
        "def four(x: Int | None) -> Int | None: return twice(twice(x))\n\n"
        "def twice(x: Int | None) -> Int | None: return x + x\n\n"
        "def clamp(x: Int | None) -> Int | None: return 0 if x is None else max(x, CUT)\n\n"
        "model orders:\n    one = 1\n"
    )
    source = SCHEMA + before + paths + members
    [(code, line, _, message)] = _check(tmp_path, capsys, source)
    lines = (SCHEMA + before + paths).count("\n")
    assert (code, line) == ("PIE-S2399", lines + 1 + refused)
    assert f"member d{refused} of model orders has {size}" in message


def test_a_def_that_is_too_large_is_told_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = SCHEMA + (
        f"def large(x: Int | None) -> Int | None: return {' + '.join(['x'] * 600)}\n\n"
        "model orders:\n    a = orders on a.o_orderkey == orders.o_custkey\n"
        "    d = o_custkey\n    x = large(a.d)\n"
    )
    [(code, line, _, message)] = _check(tmp_path, capsys, source)
    assert (code, line) == ("PIE-S2399", BEFORE + 1)
    assert "def large has 1199 expression nodes" in message


def test_an_aggregate_counts_the_dimensions_that_it_reads(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    members = "    d0 = o_custkey\n"
    members += "".join(f"    d{n} = d{n - 1} + d{n - 1}\n" for n in range(1, 9))
    members += "    key_sum = sum(d8)\n    m = key_sum / key_sum\n"
    source = SCHEMA + "model orders:\n" + members
    [(code, line, _, message)] = _check(tmp_path, capsys, source)
    assert (code, line) == ("PIE-S2399", BEFORE + 12)
    assert "member m of model orders has 1025 expression nodes" in message


def test_a_measure_that_adds_a_row_twice_is_refused(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert _check(tmp_path, capsys, SCHEMA + STORED_JOIN) == []
    line = BEFORE + STORED_JOIN.count("\n") + 1
    for measure in ADDS_TWICE:
        source = SCHEMA + STORED_JOIN + f"    x = {measure}\n"
        [found] = _check(tmp_path, capsys, source)
        assert found[:3] == ("PIE-S2381", line, 9)
        assert (
            "JOIN lineitem of table order_lines: `" in found[3] and "$" not in found[3]
        )
        assert found[3].endswith(
            "define the measure in a model of the relation whose rows it adds, "
            "and read it through a path"
        )


def test_a_constant_has_no_name_of_a_member(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = SCHEMA + "n: Int = 3\n\nmodel orders:\n    n = count()\n"
    [(code, line, column, _)] = _check(tmp_path, capsys, source)
    assert (code, line, column) == ("PIE-S2391", BEFORE + 1, 1)


def test_a_constant_beside_a_field_of_its_name_in_a_source_without_a_shape(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = (
        'source loose = postgres.table("loose")\n\nCUT: Int = 100\n\n'
        "model loose:\n    d = k + 1\n    y = sum(loose.CUT + d)\n    z = sum(d) + CUT\n"
    )
    assert [found[:2] for found in _check(tmp_path, capsys, source)] == [
        ("PIE-S2303", 1)
    ]


def test_a_callable_named_total_keeps_its_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = SCHEMA + (
        "def total(x: Int) -> Int: return x * 2\n\n"
        "model orders:\n    twice = total(o_custkey)\n    y = sum(twice)\n"
    )
    assert _check(tmp_path, capsys, source) == []


def test_the_errors_of_a_check_and_a_model_stand_each_at_their_own_place(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = SCHEMA + (
        'model orders:\n    a = upper(o_custkey)\n    b = a like "x%"\n\n'
        "check priced:\n    from orders\n    ensure o_totalprice\n"
    )
    found = _check(tmp_path, capsys, source)
    assert [(code, line) for code, line, *_ in found] == [
        ("PIE-S2104", BEFORE + 2),
        ("PIE-S2808", BEFORE + 7),
    ]


def test_a_model_changes_no_sql(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "models.pietto"
    sql = []
    for models in ("", MODELS):
        path.write_text(SCHEMA + models + QUERY, encoding="utf-8")
        assert main(["emit-sql", str(path), "--dialect", "postgres"]) == 0
        sql.append(capsys.readouterr().out)
    assert sql[0] == sql[1]
