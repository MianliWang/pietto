"""Complete original named families are the source-side differential reference."""

import json
from decimal import Decimal
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_paired as paired_forms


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


_S17_ITEMS = ("        plus = cash + k\n", "        minus = cash - k\n")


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


@pytest.mark.parametrize("form", range(len(paired_forms.FORMS)))
def test_mysql_expressions_ignore_unrelated_source_text(tmp_path, form):
    """Changing comments and unrelated definitions leaves the selected SQL intact."""
    directory = paired_forms.project(tmp_path / "p", form)
    policy = "bind-safe" if form in paired_forms.BIND_SAFE else "preserve"
    base = _paired_compile(directory, kind=_kind(form), policy=policy)
    assert base.status == "VERIFIED", base.document
    main = directory / "main.pietto"
    source = main.read_text(encoding="utf-8")
    main.write_text(
        "# review\n" + source + "\nshape Unused:\n    value: Int\n", encoding="utf-8"
    )
    (directory / "extra.pietto").write_text(
        "shape More:\n    ok: Bool\n", encoding="utf-8"
    )
    changed = _paired_compile(directory, kind=_kind(form), policy=policy)
    assert changed.status == "VERIFIED", changed.document
    assert json.loads(changed.document)["sql"] == json.loads(base.document)["sql"]
    _assert_replays(directory, _kind(form), "q16", policy)


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
def test_mysql_round_replays_signed_literal_operands(tmp_path, policy):
    import _pietto_sql_emission as probe

    source, contract = probe.mysql_rounding(
        "bind_safe_literals" if policy == "bind-safe" else "preserve_literals"
    )
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_bytes(probe.encoded(contract))
    _assert_replays(tmp_path, "query", "result", policy)


@pytest.mark.parametrize(
    "variant",
    ["full_bound", "frame_bound", "computed_bound", "wide_limits", "spread_grouped"],
)
@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
def test_mysql_join_frame_and_statistics_replay(tmp_path, variant, policy):
    import _pietto_sql_emission as probe

    source, contract = probe.mysql_analytics(variant)
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_bytes(probe.encoded(contract))
    _assert_replays(tmp_path, "query", "result", policy)


# How a relation comes by the Int `v` that a later window reads.
_COMPUTED = {
    "expression": "table read:\n    from rows\n    select id, v = id % 7\n",
    "scalar read": "table top:\n    from rows\n    select h = max(id)\n"
    "table read:\n    from rows\n    select id, v = scalar top.h\n",
    "text length": "table read:\n    from rows\n    select id, v = len(text)\n",
    "union": "table left:\n    from rows\n    select id, v = id\n"
    "table right:\n    from rows\n    select id, v = id % 7\n"
    "table read:\n    union all left, right\n",
    "values": "table read:\n    values(id: Int, v: Int | None):\n"
    "        1, 2\n        2, None\n",
    "window sum": "table read:\n    from rows\n    select:\n        id\n"
    "        v = sum(id) window(partition by flag)\n",
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("read", _COMPUTED)
def test_a_window_over_a_computed_int_replays(tmp_path, target, read):
    import _pietto_sql_emission as probe

    body = (
        _COMPUTED[read]
        + """table once:
    from read
    select:
        id
        w = lag(v) window(order by id, v)
query result:
    from once
    select:
        id
        x = last_value(w) window(order by id, w)
"""
    )
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", "preserve", target)


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("optional", ("", " | None"))
def test_a_window_over_a_parameter_that_a_let_holds_replays(
    tmp_path, target, optional, policy
):
    import _pietto_sql_emission as probe

    body = f"""query result(step: Int{optional}):
    let read:
        from rows
        select:
            id
            v = step
    let once:
        from read
        select:
            id
            v
            w = lag(v) window(order by id)
    from once
    select:
        id
        first = first_value(v) window(order by id)
        last = last_value(w) window(order by id)
        after = lead(v, 1, 7) window(order by id)
        second = nth_value(v, 2) window(order by id)
    qualify lag(v) window(order by id) is not None
"""
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", policy, target)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_text_and_bool_windows_and_group_frames_replay(tmp_path, target):
    import _pietto_sql_emission as probe

    body = """table read:
    from rows
    select:
        id
        flag
        text
        tested = id > 0
        before = lag(flag) window(order by id)
query result:
    from read
    select:
        id
        texts = count(text) window(order by flag groups current row)
        flags = count(before) window(partition by text)
        first = first_value(tested) window(order by id)
        again = lead(before) window(order by id)
"""
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", "preserve", target)


# The lets of a query, and the windows of its calls.
WINDOWS_READ_AGAIN: dict[str, tuple[list[str], list[str]]] = {
    "short": (["w = window(order by id rows 3 preceding)"], [" w", " w"]),
    "local partition": (
        ["w = window(order by id rows 3 preceding)"],
        [" w(partition by flag)", " w"],
    ),
    "derived": (
        ["v = window(order by id)", "w = window v(rows 3 preceding)"],
        [" w", " w"],
    ),
    "chained": (
        [
            "w = window(order by id rows between 3 preceding and 2 following)",
            "v = window w",
            "u = window v(partition by flag)",
        ],
        [" u", " w", " v"],
    ),
    # More calls than the 127 windows that MySQL takes in one SELECT.
    "128 calls": ([], ["(order by id)"] * 128),
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize("form", WINDOWS_READ_AGAIN)
def test_a_window_that_calls_read_again_replays(tmp_path, target, policy, form):
    """Calls take the bounds of one written frame through any chain of names."""
    import _pietto_sql_emission as probe

    lets, reads = WINDOWS_READ_AGAIN[form]
    body = "query result:\n    from rows\n" + "".join(f"    let {x}\n" for x in lets)
    body += "    select:\n        id\n" + "".join(
        f"        c{n} = {('max', 'min')[n % 2]}(id) window{read}\n"
        for n, read in enumerate(reads)
    )
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", policy, target)


def test_mysql_average_of_an_integer_replays(tmp_path):
    import _pietto_sql_emission as probe

    source = (
        probe.AGGREGATE_HEADER.format(target="mysql")
        + """query result:
    from agg
    group by key
    select key, d = avg(value)
"""
    )
    contract = probe.aggregate_fixture("mysql", "X_aggregate_grouped", "hidden")
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_text(contract["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", "preserve")


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "projection,key,binds",
    [
        ("id", "-id", ()),
        ("id", "id + 1", ()),
        ("id", "coalesce(id, 0) * 2", ()),
        ("fee = id", "fee", ()),
        ("fee = id + 1", "fee", ("Int",)),
        ("fee = id + 1", "id + 1", ("Int",)),
        ("distinct fee = id + 1", "fee", ("Int",)),
        ("distinct id, fee = id", "fee", ()),
    ],
)
def test_computed_order_survives_bundle_replay(
    tmp_path, target, policy, projection, key, binds
):
    """A key that no output shows keeps its literals in the text, and R2 has no
    coordinate for it; a key that an output shows reads that column."""
    import _pietto_sql_emission as probe

    body = (
        f"query result:\n    from rows\n    select {projection}\n    order by {key}\n"
    )
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", policy, target)
    slots = binds if policy == "bind-safe" else ()
    assert query.slots == slots
    assert query.emission is not None
    assert len(json.loads(query.emission)["fixed_values"]) == len(slots)
    if target == "mysql" or projection == "id":
        source = json.loads(item["contract"])["sources"][0]
        # An alias of a selected value is a column; MySQL refuses the form itself.
        word = "order_key" if projection == "id" else "form"
        _assert_order_unqualified(
            tmp_path, query, bundle, source, word=f"recovery_{word}_not_admitted"
        )


# A header parameter in a place that holds a literal: its declaration, the query's clauses,
# values that bind, values that do not, and the targets.
_TARGETS = ("postgres", "mysql")
_PLACES = {
    "limit": (
        "n: Int",
        "    select id\n    order by id\n    limit n\n",
        (0, 2**63 - 1),
        (-1, 2**63),
        _TARGETS,
    ),
    "frame": (
        "n: Int",
        "    select:\n        m = max(id) window(order by id rows n preceding)\n",
        (0, 2**63 - 1),
        (-1,),
        _TARGETS,
    ),
    "index": (
        "n: Int",
        "    select t = substr(text, n, 2)\n",
        (1, 2**31 - 1),
        (0,),
        _TARGETS,
    ),
    "length": (
        "w: Text",
        "    where len(w) > id\n    select id\n",
        ("", "\u00e9x"),
        (1,),
        _TARGETS,
    ),
    "default": (
        "w: Text",
        "    select:\n        t = lag(text, 1, w) window(order by id)\n",
        ("", "\u00e9x"),
        (None,),
        _TARGETS,
    ),
    "argument": (
        "n: Int",
        "    select c = count(id + n)\n",
        (0, -5),
        (None,),
        _TARGETS,
    ),
    "decimal": (
        "m: Decimal(9, 2) | None",
        "    where same_value(money, m)\n    select id\n",
        (Decimal("1.50"), None),
        (Decimal("1.505"),),
        _TARGETS,
    ),
    "fraction": (
        "q: Float",
        "    select c = quantile(id, q)\n",
        (0.0, 1.0),
        (1.5, -0.1),
        _TARGETS[:1],
    ),
    "quantile argument": (
        "n: Int",
        "    select c = median(Float(id + n))\n",
        (0, -5),
        (None,),
        _TARGETS[:1],
    ),
    "delimiter": (
        "w: Text",
        "    select c = string_agg(text, w, order by id)\n",
        ("", ","),
        (None,),
        _TARGETS[:1],
    ),
    "string value": (
        "w: Text",
        '    select c = string_agg(replace(text, w, w), ",", order by id)\n',
        ("", ","),
        (None,),
        _TARGETS[:1],
    ),
    "generator test": (
        "w: Text",
        "    group by id\n    select:\n        id\n"
        "        c = sum(1 for o in group if starts_with(o.text, w))\n",
        ("", "\u00e9x"),
        (None,),
        _TARGETS,
    ),
    "conditional sum": (
        "n: Int",
        "    group by id\n    select:\n        id\n"
        "        c = sum(o.id for o in group if o.id > n)\n",
        (0, 2**63 - 1),
        (2**63,),
        _TARGETS,
    ),
    "sum argument": ("n: Int", "    select c = sum(id + n)\n", (0,), (None,), _TARGETS),
    "having": (
        "n: Int | None",
        "    group by id\n    select:\n        id\n        c = sum(id)\n    having c > n\n",
        (0, None),
        ("1",),
        _TARGETS,
    ),
    "grouped item": (
        "n: Int | None",
        "    group by text\n    select:\n        text\n        k = n\n        c = count() + n\n",
        (0, None),
        ("1",),
        _TARGETS[:1],
    ),
    # MySQL guards a pad past 256 characters, and no binding may change the statement.
    "pad width": (
        "n: Int",
        '    where len(lpad(text, n, "0")) > len(lpad(text, n + 1, "0"))\n    select id\n',
        (-1, 3, 257),
        (None, 2**63),
        _TARGETS,
    ),
    # The SQL writes the argument twice, and the let that it reads with it.
    "repeated let": (
        "w: Text",
        "    let other:\n        from rows\n        select:\n            id\n            text\n"
        "    let near:\n        capture rows\n        from other\n"
        "        where other.id == rows.id and other.id > 0 and other.text != w\n"
        "        select text\n"
        "    from rows\n    where starts_with(text, scalar near.text)\n    select id\n",
        ("", "\u00e9x"),
        (None,),
        _TARGETS,
    ),
    "repeated top": (
        "n: Int",
        "    let other:\n        from rows\n        select:\n            id\n            text\n"
        "    let near:\n        capture rows\n        from other\n"
        "        where other.id == rows.id and other.id > 0\n"
        "        select text\n        order by other.id\n        limit n\n"
        "    from rows\n    where starts_with(text, scalar near.text)\n    select id\n",
        (0, 2**63 - 1),
        (-1, 2**63),
        _TARGETS[:1],
    ),
}


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "target,place",
    [(target, place) for place, row in _PLACES.items() for target in row[4]],
)
def test_a_parameter_replays_and_binds_where_a_literal_stands(
    tmp_path, target, policy, place
):
    import _pietto_sql_emission as probe

    from pietto import execution

    header, clauses, admitted, refused, _ = _PLACES[place]
    origin = "" if "    from rows\n" in clauses else "    from rows\n"
    body = f"query result({header}):\n{origin}{clauses}"
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", policy, target)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    source = json.loads(item["contract"])["sources"][0]
    access, premise = _unopened(target, source["relation"]["namespace"])
    route = target + "_rows"

    def bind(found, value):
        # No connection opens before a row is read.
        execution.execute(
            found,
            route=route,
            access=access,
            premise=premise,
            parameters={header.split(":")[0]: value},
        ).close()

    for found in (query, loaded):
        for value in admitted:
            bind(found, value)
        for value in refused:
            with pytest.raises(execution.RequestRejected):
                bind(found, value)
    # R2 on MySQL recovers no place that 0.1.11 refused.
    word = {
        "frame": "refinement_sql_not_admitted",
        "repeated let": "refinement_relation_read_not_admitted",
        "repeated top": "refinement_relation_read_not_admitted",
    }.get(place, "recovery_form_not_admitted" if target == "mysql" else None)
    if word:
        _assert_order_unqualified(
            tmp_path,
            query,
            bundle,
            source,
            word=word,
            parameters={header.split(":")[0]: admitted[0]},
        )


@pytest.mark.parametrize("target", _TARGETS)
def test_a_bound_text_default_gives_the_width_of_the_result(tmp_path, target):
    """A result column needs its width, which MySQL gives up to 16383 characters. A later
    expression reads the result before a binding gives the width."""
    import _pietto_sql_emission as probe

    from pietto import execution

    body = """query result(w: Text):
    let shifted:
        from rows
        select:
            id
            t = lag(text, 1, w) window(order by id)
    from shifted
    select t = t if id > 1 else "first"
"""
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, _ = _assert_replays(tmp_path, "query", "result", "preserve", target)
    source = json.loads(item["contract"])["sources"][0]
    access, premise = _unopened(target, source["relation"]["namespace"])

    def bind(value):
        execution.execute(
            query,
            route=target + "_rows",
            access=access,
            premise=premise,
            parameters={"w": value},
        ).close()

    bind("x" * 16383)
    if target == "postgres":
        bind("x" * 16384)
    else:
        with pytest.raises(execution.RequestRejected, match="slot_value_out_of_range"):
            bind("x" * 16384)


def test_integer_order_replays_over_an_upstream_distinct(tmp_path):
    import _pietto_sql_emission as probe

    body = """table deduped:
    from rows
    select distinct id
query result:
    from deduped
    select id
    order by id
"""
    item = probe.parameterized_fixture("postgres", body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", "preserve", "postgres")


def test_postgres_excluded_frame_replays(tmp_path):
    import _pietto_sql_emission as probe

    body = """query result:
    from rows
    select:
        id
        w = first_value(id) window(order by id rows between 1 following and 2 following exclude group)
"""
    item = probe.parameterized_fixture("postgres", body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", "preserve", "postgres")


_COPIES = """query result(low: Int):
    from rows
    where id >= low and id != 7
    select distinct first = id, copy = id
    order by id
"""
_ORDERED = "query result:\n    from rows\n    select text\n    order by id\n"
_LIMITED = _ORDERED + "    limit 5\n"
_CONSTANT = (
    "query result:\n    from rows\n    select distinct id, one = 1\n    order by id\n"
)
_KEPT = (
    "query result:\n    let kept:\n        from rows\n        where id > 1\n"
    "        select id\n    from kept\n    select id\n"
)
_VALUES = "query result:\n    values(a: Int):\n        1\n        2\n"
_SERIES = "query result:\n    from generate_series(1, 3, 1) as step\n    select step\n"
_NAMED_SERIES = _SERIES.replace("step", "result")
# `id` is a key of each input, so the second group key depends on the first.
_GROUPED_JOIN = """query result:
    let counted:
        from rows
        group by id
        select:
            id
            n = count()
    let other = counted
    from counted
    inner join other on other.id == counted.id
    group by counted.n, counted.id
    select:
        n = counted.n
        id = counted.id
        m = count()
"""
# The SQL calls the rows of `latest` and its ordered page alike, `t2`.
_LATEST = """query result:
    let page:
        from rows
        select id
        order by id
        limit 9
    let latest:
        capture page
        from rows
        where rows.id == page.id
        select id
        order by id desc
        limit 1
    from page
    select:
        id
        x = scalar latest.id
"""
_LATEST_JOINED = _LATEST.replace(
    "    select:\n        id\n        x = scalar latest.id\n",
    "    left join latest on latest.id == page.id\n    select page.id, x = latest.id\n",
)


# Only the let reads `rhs.id`, a field of the JOIN's second input.
def _captured_input(target):
    import _pietto_sql_emission as probe

    body = """query result:
    let near:
        capture rhs
        from lhs
        where lhs.id == rhs.id
        select lhs.id
    from lhs
    inner join rhs on rhs.key == lhs.id
    where exists near
    select lhs.id
"""
    return probe.join_witness(target, body)


def _proved_capture(joined, where, value):
    """A let that captures a computed column of a JOIN whose `on` proves it not None.
    The JOIN's column is non-null, and the let reads it as `moved` gives it."""

    def proved_capture(target):
        import _pietto_sql_emission as probe

        body = f"""table moved:
    from rhs
    select id, next = key + 1

query result:
    let near:
        capture moved
        from lhs
        where {where}
        select v = {value}
    from {joined}
    where lhs.id in near
    select lhs.id
"""
        return probe.join_witness(target, body, policy="bind_safe_literals")

    return proved_capture


_MOVED_LATER = "lhs\n    inner join moved on moved.next == lhs.id"
_MOVED_FIRST = "moved\n    inner join lhs on lhs.id == moved.next"
_PROVED_CAPTURES = tuple(
    _proved_capture(*case)
    for case in (
        (_MOVED_LATER, "lhs.key == moved.next", "lhs.id"),
        (_MOVED_FIRST, "lhs.key == moved.next", "lhs.id"),
        (_MOVED_LATER, "lhs.id == moved.id", "moved.next"),
        (_MOVED_FIRST, "lhs.id == moved.id", "(moved.next if lhs.id > 1 else lhs.id)"),
    )
)


# Check types a captured column before it knows the rows of a JOIN. The JOIN's `on` then proves
# that `joined.v` is not None: a source field, a call, a value whose nullability is unknown
# until then, an aggregate, each also as a group key and behind a further relation.
def _captured_join_key(value, clauses="", reader="where exists near\n    select v"):
    def captured_join_key(target):
        import _pietto_sql_emission as probe

        group = "    group by id, key\n" if "count(" in value else ""
        body = f"""table given:
    from rhs
{group}    select id, v = {value}

table joined:
    from given
    let one = lhs
    inner join one on one.id == given.v
{clauses}    select v = given.v{", n = count()" if clauses else ""}

table renamed:
    from joined
    select v

query result:
    let near:
        capture renamed
        from rhs
        where rhs.key == renamed.v
        select id
    from renamed
    {reader}
"""
        return probe.join_witness(target, body, policy="bind_safe_literals")

    return captured_join_key


_CAPTURED_JOIN_KEYS = (
    *(
        _captured_join_key(value)
        for value in ("key", "id", "coalesce(key, 1)", "key * 2", "id + 1")
        + ("count()", "count() * 2")
    ),
    _captured_join_key("key", "    group by given.v\n"),
    _captured_join_key("key * 2", "    group by given.v\n"),
    _captured_join_key("key * 2", reader="where v in near\n    select v"),
)


_STAMPED = (
    "query result:\n    from rows\n    group by text\n"
    "    select distinct text, n = count(), at = now()\n    order by text\n"
)
_RESTATED = (
    "query result:\n    from rows\n    group by text\n"
    "    select text, n = count(), m = count() + 4\n    having m > 4\n"
)


def _correlated(target):
    import _pietto_sql_emission as probe

    return probe.exists_fixture(target, "correlated")


# The clauses of `other` are counted before those of `last`, whose last SELECT so has the
# alias of the one inside it.
_LAST = (
    "table other:\n    from rows\n    select oid = id\n    order by id\n    limit 9\n"
    "query result:\n    let last:\n        capture rows\n        from other\n"
    "        where other.oid >= rows.id\n        select oid\n        order by oid desc\n"
    "        limit 1\n    from rows\n"
)
_NEWEST = _LAST + "    select id, x = scalar last.oid\n"
_JOINED = _LAST + "    cross join last\n    select id = rows.id, x = last.oid\n"
# The last SELECT of `last` and the JOIN that `result` reads are both number 2.
_CAPTURED = (
    "query result:\n    let last:\n        capture rows\n        from other\n"
    "        where other.oid >= rows.id\n        select v = other.oid + rows.id\n"
    "        order by oid desc\n        limit 1\n    from rows\n    let s = second\n"
    "    left join s on s.id == rows.id\n    select id = rows.id, x = scalar last.v\n"
    "table other:\n    from rows\n    select oid = id\n"
    "table first:\n    from rows\n    let o = other\n    left join o on o.oid == 1\n"
    "    select id = rows.id\n"
    "table second:\n    from first\n    let o = other\n    left join o on o.oid == 2\n"
    "    select id = first.id\n"
)
_SELECTED = (
    "query result(low: Int):\n    from rows\n    select:\n        id\n"
    "        x = id + 1\n        p = low\n    order by x\n"
)

# The default None takes the type of the value.
_DEFAULTED = """query result(step: Int):
    from rows
    select:
        id
        before = lag(id, step, None) window(order by id)
        first = lead(id, 0, None) window(partition by id order by id)
    qualify lead(id, 1, None) window(order by id) is not None
"""
_DIVIDED = """query result:
    from rows
    select:
        id
        a = id / None
        b = None / id
        c = id % None
        d = None % id
"""


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "target,body",
    [
        (target, body)
        for target in ("postgres", "mysql")
        for body in (_COPIES, _ORDERED, _LIMITED, _CONSTANT, _KEPT, _VALUES)
        + (_correlated, _captured_input, _SELECTED, _GROUPED_JOIN, _LATEST_JOINED)
        + (_DEFAULTED, _DIVIDED, *_PROVED_CAPTURES, *_CAPTURED_JOIN_KEYS)
        + (_NEWEST, _JOINED, _CAPTURED)
    ]
    # PostgreSQL alone has table functions, a captured scalar read, a grouped
    # DISTINCT with now() and a HAVING over a SELECT calculation.
    + [
        ("postgres", body)
        for body in (_SERIES, _NAMED_SERIES, _STAMPED, _RESTATED, _LATEST)
    ],
)
def test_a_genuine_shape_replays(tmp_path, target, body, policy):
    _replayed(tmp_path, target, body, policy)


@pytest.mark.parametrize("function", ("lag", "lead"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_none_default_replays_for_each_type(tmp_path, target, function):
    import _pietto_sql_check_project as projects

    kinds = [kind for kind in projects.STORAGES if kind != "Decimal"]
    if target == "mysql":  # which writes no window of a Bool value
        kinds.remove("Bool")
    fields = {"id": "Int"} | {f"f_{kind.lower()}": kind + "?" for kind in kinds}
    rows = "".join(f"    {n}: {k.replace('?', ' | None')}\n" for n, k in fields.items())
    items = "".join(
        f"        o_{name} = {function}({name}, 1, None) window(order by id)\n"
        for name in fields
    )
    source = (
        f"shape Row:\n{rows}    row_key = unique(id)\n\n"
        f"source rows: Row = {projects.CONNECTORS[target].format('rows')}\n\n"
        f"query result:\n    from rows\n    select:\n{items}"
    )
    projects.write(
        tmp_path,
        {"main.pietto": source},
        projects.contract(
            target, projects.source(target, "main.pietto", "rows", fields)
        ),
    )
    query, _ = _assert_replays(tmp_path, "query", "result", "preserve", target)
    sql = json.loads(query.emission or b"")["sql"]
    assert sql.count(", 1, NULL) OVER") == len(fields)


# The SQL counts the names of a JOIN's rows apart, so `near` had the name of the
# rows that read it, and its SELECT read `rhs.id` for `lhs.id`.
_HIDING = """query result:
    let near:
        capture lhs
        from rhs
        where rhs.id == lhs.id
        select v = rhs.id + lhs.id
    let pairs:
        from lhs
        inner join rhs on rhs.id == lhs.id
        select id = lhs.id
    from lhs
    inner join pairs on pairs.id == lhs.id
    where lhs.id in near
    select id = lhs.id
"""


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_let_does_not_hide_the_row_that_it_captures(tmp_path, target, policy):
    import _pietto_sql_emission as probe

    def body(target):
        return probe.join_witness(target, _HIDING)

    query, _ = _replayed(tmp_path, target, body, policy)
    sql = json.loads(query.emission or b"")["sql"].replace("`", '"')
    assert '("b1"."c0" + "t1"."c0")' in sql


def _replayed(directory, target, body, policy):
    import _pietto_sql_emission as probe

    item = body(target) if callable(body) else probe.parameterized_fixture(target, body)
    probe.write_case(directory, item["source"])  # pyright: ignore[reportIndexIssue]
    (directory / "contract.json").write_text(item["contract"], encoding="utf-8")  # pyright: ignore[reportIndexIssue]
    return _assert_replays(directory, "query", "result", policy, target)


def _source(old, new):
    """The module's text with ``new`` in the place of ``old``."""

    def change(document):
        module = document["modules"][0]
        module["source"] = _swap(module["source"], old, new)

    return change


def _lets_in_the_other_order(document):
    """The definitions of two lets that do not read each other, swapped."""
    module = document["modules"][0]
    head, lets = module["source"].split("    let same:\n")
    same, rest = lets.split("    let smaller:\n")
    smaller, tail = rest.split("    from second\n    where exists")
    module["source"] = (
        f"{head}    let smaller:\n{smaller}    let same:\n{same}"
        f"    from second\n    where exists{tail}"
    )


def _relation(document):
    document["contract"]["sources"][0]["relation"]["name"] = "other"


def _bound(document):
    domain = document["contract"]["sources"][0]["fields"][0]["representation"]["domain"]
    domain["max"] = "7"


def _policy(document):
    document["literal_policy"] = "bind-safe"


def _path(document):
    document["modules"][0]["path"] = "other.pietto"
    document["query"]["module"] = "other.pietto"


def _another_module(document):
    document["modules"].append({"path": "other.pietto", "source": ""})


def _named(name):
    return lambda document: document["query"].__setitem__("name", name)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "body,change",
    (
        (_COPIES, _source("id != 7", "id != 70")),
        (_COPIES, _source("order by id", "order by copy")),
        (_COPIES, _source("copy = id", "first = id")),
        (_COPIES, _source("(low: Int)", "(low: Text)")),
        (_COPIES, _source("select distinct", "select distinct distinct")),
        (_LIMITED, _source("    order by id\n", "")),
        (_KEPT, _source("kept", "rows")),
        (_SELECTED, _source("order by x", "order by p")),
        (_correlated, _lets_in_the_other_order),
        (_correlated, _named("first")),
        (_COPIES, _named("absent")),
        (_COPIES, _relation),
        (_COPIES, _bound),
        (_COPIES, _policy),
        (_COPIES, _path),
        (_COPIES, _another_module),
    ),
)
def test_a_changed_bundle_has_another_producer(tmp_path, target, body, change):
    """A bundle holds what the compiler read, so bytes that no compilation of the
    accepted inputs gives name another producer, under their own pin too, whether
    their source compiles or not."""
    _, bundle = _replayed(tmp_path, target, body, "preserve")
    document = json.loads(bundle.payload)
    assert _encoded(document) == bundle.payload
    change(document)
    assert _refusal(bundle, _encoded(document)) == (
        "PIE-R1008",
        "bundle_producer_mismatch",
    )


def _encoded(document):
    return json.dumps(
        document, ensure_ascii=False, separators=(",", ":"), sort_keys=True
    ).encode()


_PROVED = (
    "    where value is not None and rid > 0\n",
    "    let held = value is not None and rid > 0\n    where rid < 9 and held\n",
    "    let copy = value\n    where copy is not None and rid > 0\n",
)
_UNPROVED = (
    "",
    "    where value is not None or rid > 0\n",
    "    let held = value is not None\n    where rid > 0 or held\n",
    "    where key is not None and rid > 0\n",
)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "clauses",
    (
        "    select rid\n    order by {key}, rid\n    limit 3\n",
        "    select distinct value, rid\n    order by {key}, rid\n",
        "    select:\n        rid\n        r = rank() window(order by {key})\n",
        "    let w = window(order by {key})\n    select:\n        rid\n"
        "        r = rank() window w\n        s = dense_rank() window w\n",
        "    group by value\n    select value, n = count()\n    order by {key}\n",
        "    group by key\n    select key, r = first(rid, order by {key}, rid)\n",
    ),
)
def test_a_key_that_the_where_tests_keeps_the_plain_order(tmp_path, target, clauses):
    """No row that is sorted has None there, so the target's own order serves, which reads
    an index; the WHERE of a relation that the query reads proves nothing."""
    import _pietto_sql_emission as probe

    if target == "mysql" and "first(" in clauses:
        pytest.skip("MySQL ranks `first` only in its qualified forms")
    placed = {"postgres": " DESC NULLS LAST", "mysql": " IS NULL, "}[target]
    direction = " desc" if target == "postgres" else ""
    body = clauses.format(key="value" + direction)
    header = probe.AGGREGATE_HEADER.format(target=target)
    contract = probe.aggregate_fixture(target, "X_aggregate_grouped", "hidden")

    def sql(name, text):
        probe.write_case(tmp_path / name, f"{header}{text}")
        (tmp_path / name / "contract.json").write_text(
            contract["contract"], encoding="utf-8"
        )
        query, _ = _assert_replays(
            tmp_path / name, "query", "result", "preserve", target
        )
        return json.loads(query.emission or b"")["sql"]

    proved = [(where, body) for where in _PROVED]
    if not any(word in clauses for word in ("distinct", "group by", "let w")):
        named = "    let copy = value\n    where value is not None\n"
        proved.append((named, clauses.format(key="copy" + direction)))
    for at, (where, ordered) in enumerate(proved):
        lets = where + ordered
        if "    let w" in body:
            lets = _with_lets(where, ordered)
        assert placed not in sql(f"proved{at}", "query result:\n    from agg\n" + lets)
    for at, where in enumerate(_UNPROVED):
        lets = where + body if "    let w" not in body else _with_lets(where, body)
        assert placed in sql(f"open{at}", "query result:\n    from agg\n" + lets)
    held = f"table held:\n    from agg\n{_PROVED[0]}    select key, value, rid\n"
    if "first(" not in clauses:
        assert placed in sql("read", f"{held}query result:\n    from held\n{body}")


def _with_lets(where, body):
    """`body`, which starts with a `let`, with that `let` before the WHERE."""
    let, rest = body.split("\n", 1)
    return f"{let}\n{where}{rest}"


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("order", ("id * 2", "-id, id"))
def test_an_order_written_like_a_selected_column_loads(tmp_path, target, order):
    """Such a key reads the selected column."""
    import _pietto_sql_emission as probe

    body = (
        "query result:\n    from rows\n    select id, s = id * 2, k = -id\n"
        f"    order by {order}\n"
    )
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, _ = _assert_replays(tmp_path, "query", "result", "preserve", target)
    key = json.loads(query.emission)["sql"].split(" ORDER BY ")[1]  # pyright: ignore[reportArgumentType]
    assert key.replace("`", '"').startswith(
        '"t0"."c1"' if "2" in order else '"t0"."c2"'
    )


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "mode,walk,columns",
    (
        (
            "all limit 2",
            "anchor rows.id\n            step rows.id, rows.id",
            "vertex, depth",
        ),
        ("all limit 2", "anchor\n            step", "vertex, depth"),
        ("distinct", "anchor rows.id\n            step rows.id, rows.id", "vertex"),
        (
            "distinct as distances",
            "anchor rows.id\n            step rows.id, rows.id",
            "vertex, distance",
        ),
    ),
)
def test_a_walk_bundle_loads(tmp_path, target, policy, mode, walk, columns):
    """The relations that a table walk and an empty walk expand to load."""
    import _pietto_sql_emission as probe

    body = (
        f"query result:\n    let walk:\n        recursive union {mode}:\n"
        f"            {walk}\n    from walk\n    select {columns}\n"
    )
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, _ = _assert_replays(tmp_path, "query", "result", policy, target)
    assert query.slots == ()


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("kind", ("inner", "left"))
@pytest.mark.parametrize("groups", ("", "    group by lhs.key\n"))
def test_a_count_of_pairs_beside_a_values_table_loads(tmp_path, target, kind, groups):
    """No key orders the rows of such a JOIN, and a repeated row changes no count of distinct pairs."""
    import _pietto_sql_emission as probe

    body = (
        "table codes:\n    values(code: Int, label: Int | None):\n        1, 5\n        2, None\n"
        f"query result:\n    from lhs\n    {kind} join codes on codes.code == lhs.id\n{groups}"
        "    select n = count_distinct(codes.code, codes.label)\n"
    )
    item = probe.join_witness(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", "preserve", target)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "test", ('min(day) in ("2024-02-29", None)', '"2024-02-29" <= min(day) <= None')
)
def test_a_having_over_an_output_that_tests_none_loads(tmp_path, target, policy, test):
    """The SQL writes the test twice, each beside a read of its own, and both hold the one None."""
    import _pietto_sql_emission as probe

    probe.temporal_project(
        tmp_path,
        target,
        f"    from rows\n    group by id\n    select id, due = {test}\n    having due\n",
        entry="query result:",
        fields=(("id", "Int", False), ("day", "Date", True)),
    )
    query, _ = _assert_replays(tmp_path, "query", "result", policy, target)
    assert json.loads(query.emission or b"")["sql"].count("NULL)") == 2


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "mode,rest",
    (
        ("limit 0", "select depth"),
        ("limit 1", "select n = count()"),
        ("limit 1", "where depth == 1\n    select vertex"),
        ("limit 1 as paths", "select path_0"),
    ),
)
def test_a_walk_of_one_step_that_nothing_reads_the_end_of_loads(
    tmp_path, target, mode, rest
):
    """What the destination holds decides no row, so the statement relies on no value of it."""
    import _pietto_sql_emission as probe

    body = (
        f"query result:\n    let walk:\n        recursive union all {mode}:\n"
        "            anchor lhs.id\n            step rhs.key, rhs.id\n"
        f"    from walk\n    {rest}\n"
    )
    item = probe.join_witness(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", "preserve", target)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "select,order,column",
    (
        ("select distinct first = id, copy = id", "id", 0),
        ("select distinct id, fee = id * 2", "id * 2", 1),
        ("select distinct id, fee = id + low", "id + low", 1),
        ("let one = 1\n    select distinct id, fee = one", "one", 1),
        (
            "let other = rows\n    left join other on other.id == rows.id\n"
            "    select distinct rows.id, fee = True",
            "True",
            1,
        ),
        (
            "group by text\n    select distinct a = text, b = text, n = count()",
            "b",
            1,
        ),
    ),
)
def test_a_distinct_bundle_orders_by_the_column_that_its_source_names(
    tmp_path, target, select, order, column
):
    import _pietto_sql_emission as probe

    body = (
        f"query result(low: Int):\n    from rows\n    {select}\n    order by {order}\n"
    )
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, _ = _assert_replays(tmp_path, "query", "result", "preserve", target)
    key = json.loads(query.emission)["sql"].split(" ORDER BY ")[1]  # pyright: ignore[reportArgumentType]
    # MySQL tests a key that may be None before it sorts by it, and sorts rows without a key
    # once more outside a derived table.
    inner = key.split(")")[0].replace("`", '"')
    assert inner.split(" IS NULL, ")[-1] == f'"t0"."c{column}" ASC'


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_repeated_order_expression_shares_the_selected_slot(tmp_path, target):
    """A replacement such as -3 must affect both the output and its order."""
    import _pietto_sql_emission as probe

    body = """query result:
    from rows
    select id, fee = id * 0
    order by id * 0, id desc
"""
    item = probe.parameterized_fixture(target, body, "bind_safe_literals")
    _, emitted = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    query, _ = _assert_replays(tmp_path, "query", "result", "bind-safe", target)
    assert query.emission == emitted and query.slots == ("Int",)
    sql = json.loads(emitted)["sql"]
    projection, order = sql.split(" ORDER BY ")
    key = order.split(" ASC, ")[0].split(" IS NULL, ")[-1]
    label = '"fee"' if target == "postgres" else "`fee`"
    assert f"{key} AS {label}" in projection
    assert sql.count(" * ") == 1
    assert sql.count("$1" if target == "postgres" else "?") == 1


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "clauses, slots",
    (
        ("where not (id > 1)\n    select id", ("Int",)),
        ("where not (not (id == 1 or id + 2 == 3))\n    select id", ("Int",) * 3),
        (
            "let low = not (1 <= id <= 3)\n    where not (id in (4, 5)) or low\n"
            "    select id, low, mark = 7 if not (-id > -2) else 8",
            ("Int",) * 7,
        ),
        (
            "where not any(r.id == rows.id and not (r.id > 5) for r in rows)\n"
            "    select id",
            ("Int",),
        ),
    ),
)
def test_a_slot_below_not_replays(tmp_path, target, clauses, slots):
    """A slot's site records `not` as the unary expression of the source,
    while the compiled operation has a kind of its own."""
    import _pietto_sql_emission as probe

    item = probe.parameterized_fixture(
        target, f"query result:\n    from rows\n    {clauses}\n"
    )
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, _ = _assert_replays(tmp_path, "query", "result", "bind-safe", target)
    assert query.slots == slots


def _unopened(target, namespace):
    """The access and premise of a request that opens no connection."""
    from pietto import execution

    if target == "mysql":
        return (
            execution.MySQLAccess(
                "mysql.example.test",
                3306,
                namespace,
                "reader",
                "pw",
                "/ca.pem",
                "reader",
            ),
            execution.MySQLDeploymentPremise((namespace,)),
        )
    return (
        execution.PostgresAccess("postgres.example.test", 5432, "db", "reader", "pw"),
        execution.PostgresDeploymentPremise((namespace, "pg_catalog")),
    )


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "columns",
    (
        "group by id\n    select k = id, n = count()",
        "select distinct:\n        k = id",
        "select:\n        k = id\n        n = rank() window(order by id)",
    ),
    ids=("grouped", "distinct", "rank"),
)
def test_a_mysql_recovery_takes_a_second_read_that_picks_no_tied_rows(
    tmp_path, columns, policy
):
    """The SQL reads such a relation by its name too, and any computation of it gives the
    same rows."""
    import _pietto_sql_emission as probe

    item = probe.parameterized_fixture(
        "mysql",
        f"table top:\n    from rows\n    {columns}\n"
        "query result:\n    union all top, top\n",
    )
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", policy)
    assert query.emission is not None
    assert "(SELECT * FROM " in json.loads(query.emission)["sql"]
    source = json.loads(item["contract"])["sources"][0]
    # Both calls go on to the workspace, which the request does not have.
    with pytest.raises(AssertionError, match="PIE-R1009"):
        _assert_order_unqualified(tmp_path, query, bundle, source, word="")


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "body,detail",
    (
        (
            "    group by ratio, label\n    select ratio, label, n = count()\n"
            "    having ratio > 0.5\n    order by ratio\n",
            "refinement_comparison_not_admitted",
        ),
        (
            "    select distinct ratio, label\n    order by ratio desc, label\n",
            "refinement_comparison_not_admitted",
        ),
        (
            "    select:\n        rid\n"
            "        n = count() window(partition by ratio, key)\n",
            "refinement_sql_not_admitted",
        ),
        (
            "    select:\n        rid\n        n = rank() window(order by ratio desc)\n",
            "recovery_form_not_admitted",
        ),
    ),
)
def test_a_mysql_float_key_loads_and_is_not_recovered(tmp_path, policy, body, detail):
    import _pietto_sql_emission as probe

    item = probe.aggregate_fixture("mysql", "X_aggregate_grouped", "hidden")
    probe.write_case(
        tmp_path,
        probe.AGGREGATE_HEADER.format(target="mysql")
        + f"query result:\n    from agg\n{body}",
    )
    contract = json.loads(item["contract"])
    if policy == "bind-safe":
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "mysql_prepared",
            }
        )
    (tmp_path / "contract.json").write_bytes(probe.encoded(contract))
    query, bundle = _assert_replays(tmp_path, "query", "result", policy)
    _assert_order_unqualified(
        tmp_path, query, bundle, contract["sources"][0], word=detail
    )


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "form", ("intersect all a, b", "except all a, b, a", "union all top, top")
)
def test_a_mysql_form_that_r2_never_ran_loads_and_is_not_recovered(
    tmp_path, form, policy
):
    """No native qualification has run R2's own statement of a set of Float rows, or of a
    second read of a stored relation that picks among tied rows."""
    import _pietto_sql_emission as probe

    body = (
        "table a:\n    from rows\n    select r = ratio, k = id\n"
        "table b:\n    from rows\n    where id > 1\n    select r = ratio, k = id\n"
        "table top:\n    from rows\n    select k = id\n    order by k\n    limit 2\n"
        f"query result:\n    {form}\n"
    )
    item = probe.parameterized_fixture("mysql", body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", policy)
    source = json.loads(item["contract"])["sources"][0]
    _assert_order_unqualified(tmp_path, query, bundle, source)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_an_ordered_correlated_read_is_not_recovered(tmp_path, target):
    """R2 has no key for the rows that such a read keeps."""
    query, bundle = _replayed(tmp_path, target, _NEWEST, "preserve")
    contract = json.loads((tmp_path / "contract.json").read_text(encoding="utf-8"))
    _assert_order_unqualified(
        tmp_path,
        query,
        bundle,
        *contract["sources"],
        word="refinement_relation_read_not_admitted",
    )


VALUES = ("id / 2", "id % 2", "id / id", "id % id", "id + 1", "id - 1", "id * 2", "-id")


@pytest.mark.parametrize("read", ("", "table low", "table low, group"))
@pytest.mark.parametrize("value", VALUES)
def test_r2_refuses_a_mysql_int_that_can_fail(tmp_path, value, read):
    """A bundle holds the guarded value; no native run has qualified R2's
    refined statement of it, which has no guard of a value behind a `where`."""
    import _pietto_sql_emission as probe

    body = f"query result:\n    from rows\n    select id, q = {value}\n"
    if read:
        body = f"table low:\n    from rows\n    where id != 0\n    select id, q = {value}\n"
        keys = (
            "group by q\n    select q, n = count()" if "group" in read else "select id"
        )
        body += f"query result:\n    from low\n    where q > 5\n    {keys}\n"
    item = probe.parameterized_fixture("mysql", body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", "preserve")
    source = json.loads(item["contract"])["sources"][0]
    _assert_order_unqualified(
        tmp_path, query, bundle, source, word="recovery_form_not_admitted"
    )


def _grouped_query(tmp_path, target, body):
    """The replayed query ``result`` of ``body`` over the published source, its
    bundle and its source, with the literals as slots."""
    import _pietto_sql_emission as probe

    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", "bind-safe", target)
    return query, bundle, json.loads(item["contract"])["sources"][0]


@pytest.mark.parametrize(
    "clauses,bindings",
    (
        ("group by text\n    select v = max(id) % 7, n = count()\n", ((7,), (0,))),
        ("group by text\n    select v = max(id) * 3\n", ((3,), (2,), (-4,))),
        ("group by text\n    select v = max(id) + -(-3)\n", ((3,), (-3,))),
        (
            "let part = id * 7\n    group by text\n    select v = max(part) + 1\n",
            ((7, 1), (8, 1)),
        ),
    ),
)
def test_a_mysql_value_over_aggregates_takes_every_bound_value(
    tmp_path, clauses, bindings
):
    """D77.29 R09, V5-4: a composition has no rule of its own, so no binding
    of its slots is refused. Each reaches the connection, which no server
    answers here."""
    from pietto import execution

    query, bundle, source = _grouped_query(
        tmp_path, "mysql", f"query result:\n    from rows\n    {clauses}"
    )
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    for held in (query, loaded):
        for values in bindings:
            handle = execution.execute(
                held,
                route="mysql_rows",
                access=execution.MySQLAccess(
                    "mysql.example.test",
                    3306,
                    "app",
                    "reader",
                    "pw",
                    "/ca.pem",
                    "reader",
                ),
                premise=execution.MySQLDeploymentPremise(
                    (source["relation"]["namespace"],)
                ),
                values=values,
            )
            assert handle.outcome.end == "NOT_STARTED"
            handle.close()


@pytest.mark.parametrize("value", ("1", "len(text)", "count() + 1"))
def test_recovery_keeps_mysql_values_over_aggregates_refused(tmp_path, value):
    query, bundle, source = _grouped_query(
        tmp_path,
        "mysql",
        "query result:\n    from rows\n    group by text\n"
        f"    select text, n = count(), v = {value}\n",
    )
    _assert_order_unqualified(
        tmp_path, query, bundle, source, word="recovery_form_not_admitted"
    )


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "body",
    (
        "query result:\n    from rows\n    group by money\n"
        "    select twice = money + money, n = count()\n",
        "table parts:\n    from rows\n    group by money\n"
        "    select money, n = count()\n\n"
        "query result:\n    from parts\n    select twice = money + money, n\n",
    ),
    ids=("one_query", "two_queries"),
)
def test_decimal_arithmetic_on_a_group_key_compiles_and_replays(tmp_path, target, body):
    query, _, _ = _grouped_query(tmp_path, target, body)
    assert query.slots == ()


@pytest.mark.parametrize(
    "target,parts", (("postgres", "ARRAY[SUM("), ("mysql", "JSON_ARRAY(SUM("))
)
def test_an_average_inside_an_expression_compiles_and_replays(tmp_path, target, parts):
    """A later block rounds it, so its block gives the sum and the count, also
    through the block of a window."""
    query, _, _ = _grouped_query(
        tmp_path,
        target,
        "query result:\n    from rows\n    group by text\n    select:\n        text\n"
        "        rounded = round(avg(money), 1)\n"
        "        twice = avg(money) + avg(money)\n"
        "        place = rank() window(order by text)\n",
    )
    assert parts.encode() in query.emission
    assert query.slots == ()


# One program for each rule that keeps rows right on a server: what the emitted SQL holds
# of it, and what recovery does. The crate's recovery_rules.rs reads the pages of the same
# table.
_RULES = json.loads(
    (
        Path(__file__).parents[1]
        / "rust/crates/pietto-execution/tests/fixtures/recovery_rules.json"
    ).read_text("utf-8")
)


@pytest.mark.parametrize(
    ("rule", "target"),
    [
        pytest.param(rule, target, id=f"{rule['rule']}: {target}")
        for rule in _RULES["rules"]
        for target in ("mysql", "postgres")
        if target in rule
    ],
)
def test_recovery_takes_or_refuses_each_rule_that_keeps_rows_right(
    tmp_path, rule, target
):
    contract = _RULES["contracts"][target]
    # The crate's test keeps the release that its contracts name.
    contract["target"]["release"] = {"postgres": "18.7", "mysql": "8.4.13"}[target]
    module = _RULES["module"].replace("{target}", target) + rule["program"]
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(module, encoding="utf-8")
    (tmp_path / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "q", "preserve", target)
    assert query.emission is not None
    emitted = json.loads(query.emission)
    assert rule[target]["emitted"] in emitted["sql"]
    # The sources that the query reads.
    sources = emitted["request"]["contract"]["sources"]
    refused = (tmp_path, query, bundle, *sources)
    word = rule[target].get("refused")
    if word:
        _assert_order_unqualified(*refused, word=word)
    else:
        with pytest.raises(AssertionError, match="PIE-R1009"):
            _assert_order_unqualified(*refused, word="")


def _live_request(tmp_path, query, sources, parameters=None) -> dict[str, Any]:
    """The arguments that both R2 entry points take, over a workspace that does not exist."""
    from pietto import execution

    namespace = sources[0]["relation"]["namespace"]
    access, premise = _unopened(query.dialect, namespace)
    requirements = tuple(
        execution.R2SourceInput(
            namespace,
            each["relation"]["name"],
            "provider",
            "v1",
            "r1",
            namespace,
            "registry",
            "SELECT 1",
            (each["fields"][0]["column"],),
            "reader",
            "retained",
        )
        for each in sources
    )
    return {
        "workspace": execution.WorkspaceRef(str(tmp_path / "absent"), "ws-" + "0" * 32),
        "query": query,
        "source_requirements": requirements,
        "operation": execution.new_operation(),
        "route": query.dialect + "_rows",
        "access": access,
        "premise": premise,
        "limits": execution.ExecutionLimits(),
        "parameters": parameters,
    }


def _recovery(bundle) -> dict[str, Any]:
    """What recover takes beside the live request, with the records of ``bundle``."""
    return {
        "job": "job-" + "1" * 32,
        "generation": "gen-" + "2" * 32,
        "checkpoint": None,
        "expected_pin": bundle.pin,
        "accepted_producer": bundle.producer,
        "accepted_compatibility": bundle.compatibility,
        "purpose": "replay",
        "seconds": 60,
    }


def _assert_order_unqualified(
    tmp_path,
    query,
    bundle,
    *sources,
    word="recovery_form_not_admitted",
    parameters=None,
):
    """Both R2 entry points must reject the form before opening the workspace."""
    from pietto import execution

    request = _live_request(tmp_path, query, sources, parameters)
    with pytest.raises(execution.RequestRejected) as save:
        execution.save_recoverable(**request)
    with pytest.raises(execution.RequestRejected) as restore:
        execution.recover(**request, **_recovery(bundle))
    for refusal in (save, restore):
        assert (refusal.value.code, refusal.value.detail) == (
            "PIE-R1004",
            word,
        )


@pytest.mark.parametrize("operand", ("v = Decimal(id, 21, 2)", "v = None"))
@pytest.mark.parametrize(
    ("target", "word"),
    (
        ("postgres", "refinement_sql_not_admitted"),
        ("mysql", "recovery_form_not_admitted"),
    ),
)
def test_a_set_that_converts_an_operand_loads_and_is_not_recovered(
    tmp_path, target, word, operand
):
    """The pages of R2 write each operand's column as it is."""
    import _pietto_sql_emission as probe

    item = probe.parameterized_fixture(
        target,
        "table a:\n    from rows\n    select k = id, v = id\n"
        f"table b:\n    from rows\n    select k = id, {operand}\n"
        "query result:\n    union all a, b\n",
    )
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", "bind-safe", target)
    source = json.loads(item["contract"])["sources"][0]
    _assert_order_unqualified(tmp_path, query, bundle, source, word=word)


@pytest.mark.parametrize("instant", (0, 1), ids=["DATETIME", "TIMESTAMP"])
def test_a_mysql_recovery_refuses_a_set_that_passes_an_instant_on(tmp_path, instant):
    """No expression of the query names the fields of a source that a set reads."""
    import _pietto_sql_instants as instants

    zone = (instants.ZONE,) if instant else ()
    document = instants.project(
        tmp_path,
        "mysql",
        "    union all rows, rows\n",
        instant=instant,
        environment=zone,
    )
    query, bundle = _assert_replays(tmp_path, "query", "result", "preserve")
    source = document["request"]["contract"]["sources"][0]
    _assert_order_unqualified(tmp_path, query, bundle, source)


@pytest.mark.parametrize(
    ("target", "operation", "value", "word"),
    (
        ("mysql", "union all", "day", "recovery_form_not_admitted"),
        ("mysql", "intersect all", "uid", "recovery_form_not_admitted"),
        ("mysql", "except all", "at", "recovery_form_not_admitted"),
        ("postgres", "union distinct", "day", "refinement_comparison_not_admitted"),
        ("postgres", "except distinct", "uid", "refinement_comparison_not_admitted"),
    ),
)
def test_a_set_that_0_1_11_refused_loads_and_is_not_recovered(
    tmp_path, target, operation, value, word
):
    import _pietto_sql_emission as probe

    source, contract = probe.temporal_project(
        tmp_path,
        target,
        f"    {operation} a, b\n\n"
        f"table a:\n    from rows\n    select v = {value}\n\n"
        f"table b:\n    from rows\n    where id > 3\n    select v = {value}\n",
        entry="query result:",
        fields=(
            ("id", "Int", False),
            ("day", "Date", True),
            ("at", "Timestamp", True),
            ("uid", "UUID", True),
        ),
    )
    query, bundle = _assert_replays(tmp_path, "query", "result", "preserve", target)
    binding = json.loads(contract)["sources"][0]
    _assert_order_unqualified(tmp_path, query, bundle, binding, word=word)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_an_enum_loads_and_is_not_recovered(tmp_path, target):
    """The pages of R2 have no order of a declaration."""
    import _pietto_sql_enums as enums

    project = enums.write(
        tmp_path,
        target,
        'query result:\n    from people\n    where mood > "sad"\n'
        "    select id, was\n    order by id\n",
    )
    query, bundle = _assert_replays(project, "query", "result", "bind-safe", target)
    source = enums.contract(target)["sources"][0]
    _assert_order_unqualified(tmp_path, query, bundle, source)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
def test_an_enum_label_between_none_and_a_field_replays(tmp_path, target, policy):
    import _pietto_sql_enums as enums

    project = enums.write(
        tmp_path,
        target,
        "query result:\n    from people\n"
        '    select lo = None <= "ok" <= was, hi = mood <= "ok" <= None\n',
    )
    query, _ = _assert_replays(project, "query", "result", policy, target)
    assert query.emission is not None
    artifact = json.loads(query.emission)
    assert [column["nullable"] for column in artifact["columns"]] == [True, True]
    assert query.slots == (("Text", "Text") if policy == "bind-safe" else ())
    sql = artifact["sql"]
    assert " BETWEEN NULL AND " in sql and " AND NULL)" in sql
    if policy == "preserve":
        label = """CAST('ok' AS "app"."mood")""" if target == "postgres" else "2"
        assert sql.count(f"{label} BETWEEN ") == 2


def _windows(count):
    """Calls that share one window in the query's own SQL, and not in a page of recovery."""
    calls = "".join(
        f"        c{n} = rank() window(order by id)\n" for n in range(count)
    )
    # Each is read, or the SQL would leave it out. A result has fewer columns than that.
    ranks = ", ".join(
        f"r{n} = c{n} == c{n + 1} and c{n + 2} == c{n + 3}" for n in range(0, count, 4)
    )
    return (
        f"query below:\n    from rows\n    select:\n        id\n{calls}"
        f"query result:\n    from below\n    select id, {ranks}\n    order by id\n"
    )


def _chain(count, clause=""):
    """Queries that each read the one before."""
    body = "query s0:\n    from rows\n    select id\n"
    for n in range(1, count):
        body += f"query s{n}:\n    from s{n - 1}\n{clause}    select id\n"
    return (
        body + f"query result:\n    from s{count - 1}\n    select id\n    order by id\n"
    )


@pytest.mark.parametrize(
    ("target", "body", "taken"),
    (
        ("mysql", _windows(128), False),
        # The SELECT of the source, a view, is one of the 64 that MySQL takes.
        ("mysql", _chain(59), True),
        ("mysql", _chain(60), False),
        ("mysql", _chain(30, "    where id > 1\n"), True),
        ("mysql", _chain(31, "    where id > 1\n"), False),
        ("postgres", _chain(60), True),
    ),
    ids=(
        "windows",
        "chain",
        "longer chain",
        "filters",
        "more filters",
        "postgres",
    ),
)
def test_a_recovery_page_past_the_limits_of_its_server_is_refused(
    tmp_path, target, body, taken
):
    """The server takes the query, and would refuse the page after a workspace and a connection."""
    import _pietto_sql_emission as probe
    from pietto import execution

    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query = execution.compile_query(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )
    source = json.loads(item["contract"])["sources"][0]
    with pytest.raises(execution.RequestRejected) as refusal:
        execution.save_recoverable(**_live_request(tmp_path, query, (source,)))
    assert (refusal.value.code, refusal.value.detail) == (
        # The workspace does not exist, so it is what refuses a page that the server takes.
        ("PIE-R1009", "internal_workspace_object")
        if taken
        else ("PIE-R1004", "refinement_resource_limit_exceeded")
    )


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_recover_names_the_records_that_are_not_the_querys(tmp_path, target):
    """No bundle bytes are read here, so load_bundle's reasons alone would all be false."""
    import _pietto_sql_emission as probe
    from pietto import execution

    item = probe.parameterized_fixture(
        target, "query result:\n    from rows\n    select id\n    order by id\n"
    )
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", "bind-safe", target)
    request = _live_request(tmp_path, query, json.loads(item["contract"])["sources"])
    for record in ("expected_pin", "accepted_producer", "accepted_compatibility"):
        recovery = _recovery(bundle)
        recovery[record] = "0" * 64
        with pytest.raises(execution.RequestRejected) as refusal:
            execution.recover(**request, **recovery)
        error = refusal.value
        assert (error.code, error.detail) == ("PIE-R1008", "recovery_trust_mismatch")
        assert "compatibility given to recover() is not the one of the query" in str(
            error
        )


@pytest.mark.parametrize(
    "clauses",
    (
        "left join r on lhs.id == r.id and abs(r.key) == 1\n    select a = lhs.id",
        "left join r on lhs.id == r.id\n    where r.key in (1, 2)\n    select a = lhs.id",
        "left join r on lhs.id == r.id\n    let k = coalesce(r.key, 0)\n"
        "    where k == 0\n    select a = lhs.id",
        "left join r on lhs.id == r.id\n"
        "    select:\n        a = lhs.id\n"
        "        n = row_number() window(order by lhs.id)\n    qualify n < 3 and 1 <= r.key <= 2",
        "left join r on same_value(lhs.key, r.key)\n    select a = lhs.id",
        "full join r on lhs.id == r.id and same_value(lhs.key, r.key)\n    select a = lhs.id",
    ),
    ids=["on", "where", "let", "qualify", "same_value on", "same_value full on"],
)
def test_a_mysql_recovery_refuses_a_scalar_form_that_a_join_query_opened(
    tmp_path, clauses
):
    """Pietto 0.1.11 refused each of them, and emitted the `==` neighbour."""
    head = "query result:\n    from lhs\n    let r = rhs\n    "
    neighbour = "left join r on lhs.id == r.id and r.key == 1\n    select a = lhs.id"
    _assert_mysql_recovery_opens(tmp_path, head + neighbour, form=head + clauses)


_BOTH = """table lefts:
    from lhs
    select id, k = key

table rights:
    from rhs
    select id, k = key

table both:
    {} lefts, rights

"""
_GROUPS = "    group by k\n    select k, c = count(), m = max(id)"
_BY_KEY = _BOTH + "query result:\n    from both\n" + _GROUPS


@pytest.mark.parametrize(
    ("form", "neighbour"),
    (
        # Read through one more table, or in a JOIN, a set is grouped as before.
        (
            _BY_KEY.format("union all"),
            (_BOTH + "table rows:\n    from both\n    select id, k\n\n").format(
                "union all"
            )
            + "query result:\n    from rows\n"
            + _GROUPS,
        ),
        (
            _BY_KEY.format("union distinct"),
            _BOTH.format("union distinct")
            + "query result:\n    from lhs\n    left join both on both.id == lhs.id\n"
            "    group by lhs.key\n    select k = lhs.key, c = count()",
        ),
        (
            _BOTH.format("intersect distinct")
            + "query result:\n    from both\n    select c = count()",
            _BOTH.format("intersect distinct")
            + "query result:\n    from both\n    select id, k",
        ),
        (
            _BY_KEY.format("union all").replace("query result", "table counted")
            + "\n\nquery result:\n    from lhs\n    let r = rhs\n"
            "    left join r on lhs.id == r.id\n"
            "    left join counted on counted.k == lhs.id\n"
            "    select a = lhs.id, b = r.id, c = counted.c",
            None,
        ),
        (
            "query result:\n    let walk:\n        recursive union all limit 4:\n"
            "            anchor lhs.id\n            step rhs.id, rhs.key\n"
            "    from walk\n    group by vertex\n    select vertex, c = count()",
            None,
        ),
    ),
    ids=["union all", "union distinct", "intersect, no key", "read again", "walk"],
)
def test_a_mysql_recovery_refuses_a_group_over_a_set_or_a_walk(
    tmp_path, form, neighbour
):
    """Pietto 0.1.11 grouped the rows of a source, table, query or JOIN alone."""
    _assert_mysql_recovery_opens(tmp_path, neighbour, form=form)


def _assert_mysql_recovery_opens(tmp_path, neighbour, *, form):
    """R2 refuses ``form`` for its shape, and takes ``neighbour`` as far as the workspace."""
    import _pietto_sql_emission as probe

    word = "recovery_form_not_admitted"
    for name, body in (("form", form), ("neighbour", neighbour)):
        if body is None:
            continue
        root = tmp_path / name
        item = probe.join_witness("mysql", body + "\n")
        probe.write_case(root, item["source"])
        (root / "contract.json").write_text(item["contract"], encoding="utf-8")
        query, bundle = _assert_replays(root, "query", "result", "preserve")
        sources = json.loads(item["contract"])["sources"]
        if name == "form":
            _assert_order_unqualified(root, query, bundle, *sources, word=word)
        else:
            with pytest.raises(AssertionError, match="PIE-R1009"):
                _assert_order_unqualified(root, query, bundle, *sources, word=word)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "query",
    (
        "query result:\n{}    let v = any(c.id == r.key for c in rhs)\n"
        "    group by v\n    select v, c = count()\n",
        "query result:\n{}    let v = any(c.key == 1 for c in rhs)\n"
        "    group by v\n    select v, c = count()\n",
        "query result:\n{}    let v = (1 if any(c.id == lhs.key and any(d.id == c.key"
        " for d in lhs) for c in rhs) else 0)\n"
        "    group by lhs.key\n    select k = lhs.key, m = max(v)\n",
        "query result(add: Int):\n{}    let v = r.key + add\n"
        "    group by lhs.key\n    select k = lhs.key, c = count(v)\n",
    ),
    ids=["any", "any without a capture", "any in any", "parameter"],
)
def test_a_group_over_a_join_compiles_a_let_that_reads_more_than_its_rows(
    tmp_path, target, query
):
    """The rows of an `any(...)` and a header parameter are no field of a JOIN input."""
    import _pietto_sql_emission as probe

    rows = "    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n"
    for policy in ("preserve", "bind-safe"):
        root = tmp_path / policy
        # Both policies declare the parameter protocol, which a header parameter needs.
        item = probe.join_witness(
            target, query.format(rows), policy="bind_safe_literals"
        )
        # The key keeps an aggregate from reading a row twice.
        source = item["source"].replace("| None\n", "| None\n    row = unique(id)\n", 1)
        probe.write_case(root, source)
        (root / "contract.json").write_text(item["contract"], encoding="utf-8")
        _assert_replays(root, "query", "result", policy, target)


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize("order,stored", (("key, id", False), ("key", True)))
@pytest.mark.parametrize("pick", ("limit", "window"))
def test_a_repeated_read_that_may_pick_among_tied_rows_replays(
    tmp_path, pick, order, stored, policy
):
    """The record of a source holds its `unique` keys: a loaded bundle finds as the
    compiler did whether rows can tie at a let's `limit` or in a window. Pietto takes only
    ties of rows that show the same values."""
    import _pietto_sql_emission as probe

    shown = "key" if stored else "id, key"
    # Rows of a source without a key can tie on all its columns.
    placed = "lhs.id, lhs.key" if stored else "lhs.id"
    relation = (
        "    let recent:\n        capture lhs\n        from rhs\n"
        f"        where rhs.id >= lhs.id\n        select {shown}\n"
        f"        order by {order}\n        limit 1\n"
        "    from lhs\n    let r = recent\n    cross join r\n"
        "    select id = lhs.id, row = r.key\n"
        if pick == "limit"
        else "    from lhs\n    select:\n        id = lhs.id\n"
        f"        row = row_number() window(order by {placed})\n"
        "        total = sum(lhs.id) window(partition by lhs.key)\n"
    )
    item = probe.join_witness(
        "mysql",
        f"table latest:\n{relation}query result:\n    union all latest, latest\n",
        policy="bind_safe_literals",
    )
    source = (
        item["source"].replace("    id_key = unique(id)\n", "")
        if pick == "window" and stored
        else item["source"].replace("| None\n", "| None\n    row = unique(id)\n", 1)
    )
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, _ = _assert_replays(tmp_path, "query", "result", policy)
    assert query.emission is not None
    sql = json.loads(query.emission)["sql"]
    assert (" LIMIT 18446744073709551615" in sql) == stored


@pytest.mark.parametrize("test", ('d >= "2024-01-31"', "d == ts", "d in (d2, d)"))
def test_mysql_recovery_refuses_the_newer_date_tests(tmp_path, test):
    """No native qualification has run R2's refined statement of them."""
    import _pietto_sql_emission as probe

    _, contract = probe.temporal_project(
        tmp_path,
        "mysql",
        f"    from rows\n    where {test}\n    select:\n        id\n",
        entry="query result:",
    )
    query, bundle = _assert_replays(tmp_path, "query", "result", "preserve")
    source = json.loads(contract)["sources"][0]
    _assert_order_unqualified(
        tmp_path, query, bundle, source, word="recovery_form_not_admitted"
    )


def _refusal(bundle, payload):
    """The code and detail of load_bundle for ``payload`` under its own pin."""
    import hashlib

    from pietto import execution

    pin = hashlib.sha256(
        b"pietto.compiled-execution.content.v1\0"
        + len(payload).to_bytes(8, "big")
        + payload
    ).hexdigest()
    with pytest.raises(execution.RequestRejected) as error:
        execution.load_bundle(
            payload,
            expected_pin=pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
        )
    return error.value.code, error.value.detail


def _assert_replays(directory, kind, name, policy, target="mysql"):
    from pietto import execution

    query = execution.compile_query(
        str(directory),
        module="main.pietto",
        kind=kind,
        name=name,
        dialect=target,
        emission_contract="contract.json",
        literal_policy=policy,
    )
    bundle = execution.export_bundle(query)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert loaded.slots == query.slots
    assert execution.export_bundle(loaded).payload == bundle.payload
    return query, bundle


_LATER_FIELDS = {
    "id": "Int",
    "k": "Int",
    "a": "Decimal(12, 2)",
    "b": "Decimal(12, 2)",
    "c": "Decimal(14, 3)",
    "e": "Decimal(14, 2)",
    "f": "Float",
    "d": "Date",
    "ts": "Timestamp",
}
# The form, or None for one that 0.1.11 took, which goes on as far as the workspace.
_LATER_FORMS = {
    "sum": ("select k, v = sum(a)", True),
    "avg": ("select k, v = avg(a)", True),
    "median": ("select k, v = median(a)", True),
    "median of an Int": ("select k, v = median(k)", True),
    "quantile": ("select k, v = quantile(a, 0.9)", True),
    "maximum of a sum": ("select k, v = max(a + b)", True),
    "maximum": ("select k, v = max(a)", False),
    "quotient": ("select id, v = a / b", True),
    "remainder": ("select id, v = a % b", True),
    "sum of two": ("select id, v = a + b", False),
    "Float of a Decimal": ("select id, v = Float(a)", True),
    "coalesce of two types": ("select id, v = coalesce(a, c)", True),
    "coalesce with an Int": ("select id, v = coalesce(a, 0)", True),
    "conditional": ("select id, v = (a if k > 1 else c)", True),
    "list": ("where a in (1.5, 2)\n    select id", True),
    "list of fields": ("where a in (b, c)\n    select id", True),
    "Float beside a Decimal": ("where f > a\n    select id", True),
    "Float beside an Int": ("where f == k\n    select id", True),
    "weekday": ("where weekday(d) == 1\n    select id", True),
    "months between": ("select id, v = months_between(d, d)", True),
    "second": ("select id, v = second(ts)", True),
    # 0.1.11 took numbers of one type, comparisons in `having` and a Decimal field beside
    # DISTINCT. R2 takes some later forms alone: a comparison, a sum and a product.
    "Int beside a literal with a point": (
        "where k == 2.5 or id > 1\n    select id",
        False,
    ),
    "Int below a literal with a point": ("where k < 12.5\n    select id", False),
    "list of two number types": ("where k in (1.5, 2, 3)\n    select id", True),
    "list as a value": ("select id, v = k in (1.5, 2)", True),
    "Decimal range": ("where 1.50 <= a <= 30.50\n    select id", True),
    "Float list with an Int": ("where f in (0.5, 0, 2)\n    select id", True),
    "Float or an Int": ("select id, v = coalesce(f, 0)", True),
    "conditional Float or Int": ("select id, v = (f if k > 2 else 0)", True),
    "conditional in a where": (
        "where (f if k > 2 else 0) > 0.5\n    select id",
        True,
    ),
    "not beside a literal": ("where not f > 1\n    select id", True),
    "having not": ("select k, n = count()\n    having not k == 1", True),
    "having a list": ("select k, n = count()\n    having k in (1, 2)", True),
    "having a range": ("select k, n = count()\n    having 1 <= k <= 2", True),
    "distinct sum": ("select distinct v = a + b", False),
    "distinct abs": ("select distinct v = abs(a)", True),
    "union of products": ("union all one, one", False),
    "Float beside an Int literal": ("where f > 1\n    select id", False),
    "having a count": ("select k, n = count()\n    having count() > 1", False),
    "having a maximum": ("select k, v = max(a)\n    having max(a) > 1.50", False),
    "distinct Decimal": ("select distinct v = a", False),
    # Values over groups that no arithmetic or call gives.
    "conditional over groups": ("select k, v = max(k) if count() > 1 else None", True),
    "test over groups": ("select k, v = count() > 1", True),
    "constant beside a count": ("select v = 2, n = count()", True),
    # Beside a list or a call, a computed Decimal counts where DISTINCT or a set compares it.
    "distinct sum beside a list": (
        "where id in (1, 2)\n    select distinct v = a + b",
        True,
    ),
    "distinct product below a list": (
        "from one\n    where id in (1, 2)\n    select distinct v",
        True,
    ),
    "union of products beside a list": ("union all listed, listed", True),
    "distinct field beside a computed Decimal in a where": (
        "where abs(a) == a\n    select distinct k",
        False,
    ),
    "distinct below, a list and a sum above": (
        "from kept\n    where id in (1, 2)\n    select id, v = a + a",
        False,
    ),
    "union of fields beside a computed Decimal in a where": (
        "union all tested, tested",
        False,
    ),
    # A number with a point was a Float in 0.1.11, whatever its size as a Decimal.
    "union of Decimals of two sizes": ("union all plain, summed", True),
    "union of numbers with a point": ("union all half, two", False),
    "list beside a maximum of numbers with a point": (
        "from highest\n    where v in (0.5, 1.5)\n    select id",
        False,
    ),
    # So 0.1.11 took none as a key or in an equality of two columns.
    "distinct union of numbers with a point": ("union distinct half, half", True),
    "distinct number with a point": ("from halves\n    select distinct v", True),
    "group of a number with a point": (
        "from halves\n    group by v\n    select v, n = count()",
        True,
    ),
    "distinct count of a number with a point": (
        "from halves\n    group by id\n    select id, n = count_distinct(v)",
        True,
    ),
    "rank by a number with a point": (
        "from halves\n    select:\n        id\n        n = rank() window(order by v)",
        True,
    ),
    "partition by a number with a point": (
        "from halves\n    select:\n        id\n"
        "        n = row_number() window(partition by v order by id)",
        True,
    ),
    "equality of numbers with a point": (
        "from halves\n    where v == w\n    select id",
        True,
    ),
    "list of a number with a point": (
        "from halves\n    where v in (w, 1.5)\n    select id",
        True,
    ),
    "same_value of numbers with a point": (
        "from halves\n    where same_value(v, w)\n    select id",
        True,
    ),
    "order of a number with a point": (
        "from halves\n    select id, v\n    order by v, id",
        False,
    ),
    # A condition only picks such a number, whatever Decimal it reads.
    "range of a number that a Decimal picks": (
        "from rated\n    where v > 0.07\n    select id, v",
        False,
    ),
    "coalesce of a number that a Decimal picks": (
        "from rated\n    select id, w = coalesce(v, 0.07)",
        False,
    ),
    "union of numbers that a Decimal picks": ("union all rated, rated", False),
    "group of a number that a Decimal picks": (
        "from rated\n    group by v\n    select v, n = count()",
        True,
    ),
    "distinct count of a number that a Decimal picks": (
        "from rated\n    group by id\n    select id, n = count_distinct(v)",
        True,
    ),
    # A set passes a Decimal on.
    "union of sets of Decimals of two sizes": ("union all plains, wides", True),
    "distinct abs over a set": ("from plains\n    select distinct v = abs(v)", True),
    "list and two types over a set": (
        "from plains\n    where id in (1, 2) and v > 1.5\n    select id",
        True,
    ),
    "distinct Decimal of a set beside a list": (
        "from plains\n    where id in (1, 2)\n    select distinct v",
        False,
    ),
}
_LATER_TABLES = """table one:
    from rows
    select id, v = a * b
table listed:
    from rows
    where id in (1, 2)
    select id, v = a * b
table kept:
    from rows
    select distinct id, a
table tested:
    from rows
    where abs(a) == a
    select id, v = a
table plain:
    from rows
    select id, v = a
table summed:
    from rows
    select id, v = a + b
table half:
    from rows
    select id, v = 0.5
table two:
    from rows
    select id, v = abs(2.0)
table halves:
    from rows
    select id, v = 0.5, w = 1.5
table rated:
    from rows
    select id, v = (0.10 if a is None else 0.05)
table highest:
    from half
    group by id
    select id, v = max(v)
table plains:
    union all plain, plain
table wide:
    from rows
    select id, v = e
table wides:
    union all wide, wide
"""


@pytest.mark.parametrize("form", _LATER_FORMS)
def test_mysql_recovery_refuses_the_later_number_and_calendar_forms(tmp_path, form):
    """`compile_query` derives a MySQL query again as 0.1.11 did, and recovery takes none that this
    refuses: a refusal comes before a job and a connection."""
    import _pietto_harness_generated_forms as forms
    import _pietto_sql_emission as probe

    body, later = _LATER_FORMS[form]
    fields = "".join(f"    {name}: {kind}\n" for name, kind in _LATER_FIELDS.items())
    grouped = "    group by k\n" if body.startswith("select k,") else ""
    read = "" if body.startswith(("union", "from")) else "    from rows\n"
    probe.write_case(
        tmp_path,
        f"shape Row:\n{fields}    row = unique(id)\n"
        'source rows: Row = mysql.table("app.rows")\n'
        f"{_LATER_TABLES}query result:\n{read}{grouped}    {body}\n",
    )
    contract = json.loads(probe.join_witness("mysql", "")["contract"])
    (source, _) = contract["sources"]
    source["selector"]["name"] = "rows"
    source["fields"] = []
    for ordinal, (name, kind) in enumerate(_LATER_FIELDS.items()):
        storage, domain = forms.representation(kind, "mysql")
        held = {"storage": storage, "nullable": False, "domain": domain}
        source["fields"].append(
            {"ordinal": ordinal, "name": name, "column": name, "representation": held}
        )
    contract["sources"] = [source]
    (tmp_path / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", "preserve", "mysql")
    word = "recovery_form_not_admitted"
    if later:
        _assert_order_unqualified(tmp_path, query, bundle, source, word=word)
    else:
        with pytest.raises(AssertionError, match="PIE-R1009"):
            _assert_order_unqualified(tmp_path, query, bundle, source, word=word)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "value",
    (
        "coalesce(sum(value), None)",
        "sum(value) if count(value) > 1 else None",
        "sum(value) if any(o.value > 1 for o in group) else None",
    ),
)
def test_a_having_over_an_output_with_a_none_replays(tmp_path, target, value):
    """The HAVING has its own site for the None, which no value there reads."""
    import _pietto_sql_emission as probe

    item = probe.aggregate_fixture(target, "X_aggregate_grouped", "hidden")
    body = "query result:\n    from agg\n    group by key\n"
    body += f"    select key, v = {value}, n = count()\n    having v > 1\n"
    probe.write_case(tmp_path, probe.AGGREGATE_HEADER.format(target=target) + body)
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _assert_replays(tmp_path, "query", "result", "preserve", target)
