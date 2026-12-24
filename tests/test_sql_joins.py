"""JOIN and EXISTS emission, its outer nulling and its public consumer.

Every artifact below is produced by the installed emission path from an ordinary
authored project, and every verdict is taken from the independent public consumer
reading the published bytes. No production builder, realization function or
renderer is called to decide whether a public document is acceptable.
"""

import json
import re

import pytest

import _pietto_project_package_compilation as packages
import _pietto_sql_emission as probe
import _pietto_sql_emission_parameters as emission_parameters
import _pietto_sql_emission_public as emission_public
import pietto.cli as cli

TARGETS = ("postgres", "mysql")
KINDS = ("cross", "inner", "left", "right", "full", "semi", "anti")
NATIVE = {
    "cross": " CROSS JOIN ",
    "inner": " INNER JOIN ",
    "left": " LEFT JOIN ",
    "right": " RIGHT JOIN ",
    "full": " FULL JOIN ",
}
MEMBERSHIP = {"semi": " WHERE EXISTS (", "anti": " WHERE NOT EXISTS ("}
# A SEMI/ANTI JOIN is written as a JOIN-prefix `[not] any(...)`: before a later
# JOIN it is the hidden SEMI/ANTI JOIN whose membership is under test here.
LATER_JOIN = "    let later = rhs\n    cross join later\n"


def emit(tmp_path, target, body, *, link=False, policy="preserve_literals"):
    """One authored project through parse, completion, plan and emission."""
    item = probe.join_witness(target, body, link=link, policy=policy)
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    return outcome


def public(outcome):
    """The independent consumer's verdict over the published bytes alone."""
    return emission_public.decode_public(outcome)


def document(outcome):
    return json.loads(outcome.decode())


def join_line(kind, predicate="lhs.id == r.id", name="r"):
    """The JOIN of ``name`` of ``kind``; SEMI/ANTI as the JOIN-prefix `[not] any`."""
    if kind in MEMBERSHIP:
        negation = "not " if kind == "anti" else ""
        return (
            f"    where {negation}any({predicate} for {name} in {name})\n" + LATER_JOIN
        )
    condition = "" if kind == "cross" else f" on {predicate}"
    return f"    {kind} join {name}{condition}\n"


def kinds_body(kind, *, predicate="lhs.id == r.id", select="        a = lhs.id\n"):
    return f"""query result:
    from lhs
    let r = rhs
{join_line(kind, predicate)}    select:
{select}"""


# --------------------------------------------------------------------------
# The seven kinds, per target, inside their own approved domains
# --------------------------------------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("kind", KINDS)
def test_each_join_kind_emits_inside_its_own_approved_domain(tmp_path, target, kind):
    """All seven kinds preserve the authored join's bag and nullability."""
    select = (
        "        a = lhs.id\n"
        if kind in MEMBERSHIP
        else "        a = lhs.id\n        b = r.id\n"
    )
    outcome = emit(tmp_path, target, kinds_body(kind, select=select))
    doc = public(outcome)
    assert doc["status"] == "VERIFIED"
    if kind == "full" and target == "mysql":
        assert NATIVE["full"] not in doc["sql"]
        assert doc["sql"].count(" UNION ALL ") == 1
        assert doc["sql"].count(NATIVE["left"]) == 1
        assert doc["sql"].count(NATIVE["right"]) == 1
        assert all(c["nullable"] is True for c in doc["columns"])
    elif kind in MEMBERSHIP:
        # The existence test is a membership filter, never a JOIN of its own:
        # the one JOIN in the SQL is the later CROSS JOIN.
        assert MEMBERSHIP[kind] in doc["sql"]
        assert doc["sql"].count(" JOIN ") == doc["sql"].count(NATIVE["cross"]) == 1
    else:
        assert NATIVE[kind] in doc["sql"]


_HELD = "any(e.id == r.id and e.key > 1 for e in rhs)"
_PAIR = "lhs.id == r.id"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("kind", "on", "compared"),
    [
        ("left", f"{_PAIR} and {_HELD}", 1),
        ("right", _HELD, 1),
        ("left", f"{_PAIR} and not (not {_HELD} or r.key > 1)", 1),
        ("right", f"{_HELD} and {_HELD.replace('rhs', 'lhs')}", 2),
        (
            "left",
            "any(e.id == r.id and any(f.id == e.id for f in lhs) for e in rhs)",
            1,
        ),
        ("left", f"{_PAIR} and not {_HELD}", 1),
        # MySQL took `lhs.id = r.id` from the antijoin and applied it to the JOIN.
        (
            "left",
            f"{_PAIR} and not any(e.id == r.id and e.id == lhs.id for e in rhs)",
            1,
        ),
        ("right", f"not {_HELD}", 1),
        ("left", f"{_PAIR} and ({_HELD} or r.key > 1)", 0),
        ("inner", f"{_PAIR} and {_HELD}", 0),
    ],
)
def test_mysql_compares_an_outer_join_existence_test(
    tmp_path, target, kind, on, compared
):
    """MySQL makes a semijoin of an existence test that holds whenever the ON does, and
    inside an outer JOIN drops its other conditions or repeats rows."""
    doc = public(emit(tmp_path, target, kinds_body(kind, predicate=on)))
    assert doc["status"] == "VERIFIED"
    assert doc["sql"].count(") <> 0)") == (compared if target == "mysql" else 0)


_EXTENDED = {
    # A filter before a RIGHT JOIN, an INNER JOIN's ON and a WHERE below it.
    "pending": f"    from lhs\n    let r = rhs\n    where {_HELD.replace('r.id', 'lhs.id')}\n    right join r on {_PAIR}\n",
    "anti": f"    from lhs\n    let r = rhs\n    where not {_HELD.replace('r.id', 'lhs.id')}\n    right join r on {_PAIR}\n",
    "unheld": f"    from lhs\n    let r = unheld\n    left join r on {_PAIR}\n",
    "inner": f"    from lhs\n    let s = rhs\n    inner join s on s.id == lhs.id and {_HELD.replace('r.id', 's.id')}\n    let r = rhs\n    right join r on {_PAIR}\n",
    "left": f"    from lhs\n    let r = held\n    left join r on {_PAIR}\n",
    "member": f"    from lhs\n    let r = member\n    left join r on {_PAIR}\n",
    "nested": f"    from lhs\n    let r = pair\n    left join r on {_PAIR}\n",
    "lateral": "    from lhs\n    let r = last\n    left join r on True\n",
    "plain": f"    from lhs\n    let r = held\n    inner join r on {_PAIR}\n",
    "limit": f"    from lhs\n    let r = few\n    left join r on {_PAIR}\n",
}
_EXTENDED_READS = """table keys:
    from lhs
    where id > 1
    select id
table held:
    from rhs
    where any(e.id == rhs.id and e.key > 1 for e in lhs)
    select id, key
table unheld:
    from rhs
    where not any(e.id == rhs.id and e.key > 1 for e in lhs)
    select id, key
table member:
    from rhs
    where id in keys and key > 1
    select id, key
table pair:
    from rhs
    let h = held
    inner join h on h.id == rhs.id
    select id = rhs.id, key = h.key
table few:
    from rhs
    where any(e.id == rhs.id and e.key > 1 for e in lhs)
    select id, key
    order by id
    limit 3
"""
_LAST = """    let last:
        capture lhs
        from rhs
        where rhs.key == lhs.id and exists keys
        select id, key
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", _EXTENDED)
def test_mysql_compares_each_test_that_an_outer_join_reaches(tmp_path, target, shape):
    """MySQL merges a CTE and a LATERAL body into their reader, where an outer JOIN
    holds their WHERE and their ON."""
    body = (
        f"{_EXTENDED_READS}query result:\n{_LAST if shape == 'lateral' else ''}"
        f"{_EXTENDED[shape]}    select:\n        a = lhs.id\n        b = r.id\n"
    )
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED"
    compared = target == "mysql" and shape not in {"plain", "limit"}
    assert doc["sql"].count(") <> 0)") == compared


_ROWLESS = "any(e.key > 1 for e in rhs)"
_ROWLESS_BODY = (
    "table keys:\n    from lhs\n    where id > 1\n    select id\n"
    "query result:\n    from lhs\n    where {}\n    select:\n        a = lhs.id\n"
)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("where", "compared"),
    [
        (f"{_ROWLESS} and lhs.id in keys", 1),
        ("exists keys and lhs.id in keys", 1),
        ("2 in keys and any(e.id == lhs.id for e in rhs)", 1),
        (f"lhs.id in keys and not (not {_ROWLESS} or lhs.key > 1)", 1),
        (f"not {_ROWLESS} and lhs.id in keys", 0),
        (f"({_ROWLESS} or lhs.key > 1) and lhs.id in keys", 0),
        ("any(e.id == lhs.id for e in rhs) and lhs.id in keys", 0),
        (f"{_ROWLESS}\n{LATER_JOIN}    where lhs.id in keys", 1),
        (f"any(e.id == lhs.id for e in rhs)\n{LATER_JOIN}    where lhs.id in keys", 0),
        (f"not {_ROWLESS}\n{LATER_JOIN}    where lhs.id in keys", 0),
    ],
)
def test_mysql_compares_a_test_that_reads_no_outer_row(
    tmp_path, target, where, compared
):
    """Beside the semijoin of a test that reads no field of the row it tests, MySQL
    drops the conditions of the other semijoins of the same WHERE."""
    doc = public(emit(tmp_path, target, _ROWLESS_BODY.format(where)))
    assert doc["status"] == "VERIFIED"
    assert doc["sql"].count(") <> 0)") == (compared if target == "mysql" else 0)


_CAPTURE_BODY = (
    "table keys:\n    from lhs\n    where id > 1\n    select id\n"
    "query result:\n    let u:\n        capture lhs\n        from keys\n{}"
    "        select id\n    from lhs\n    where {} and lhs.id in keys\n"
    "    select:\n        a = lhs.id\n"
)
_CAPTURED = "        where keys.id == lhs.key\n"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("body", "compared"),
    [
        (_CAPTURE_BODY.format("", "exists u"), 1),
        (_CAPTURE_BODY.format(_CAPTURED, "exists u"), 0),
        (_CAPTURE_BODY.format("", "2 in u and exists keys"), 2),
        (_CAPTURE_BODY.format(_CAPTURED, "2 in u and exists keys"), 1),
    ],
)
def test_mysql_compares_a_capturing_let_that_reads_no_captured_field(
    tmp_path, target, body, compared
):
    """A capturing let whose body reads none of its captured fields reads no outer row."""
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED"
    assert doc["sql"].count(") <> 0)") == (compared if target == "mysql" else 0)


_STORED_BODY = (
    "table keys:\n    from lhs\n    where id > 1\n    select id\n"
    "query result:\n    let u:\n        capture lhs\n        from keys\n"
    "        where keys.id == lhs.key\n        select {}\n    from lhs\n    where {}\n"
    "    select:\n        a = lhs.id\n"
)
_NEWEST_ID = "id\n        order by id desc\n        limit 1"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("select", "where", "compared"),
    [
        (_NEWEST_ID, "lhs.id in u and exists keys", 2),
        (_NEWEST_ID, "lhs.id not in u", 1),
        (_NEWEST_ID, "not (lhs.id in u or lhs.key > 1)", 1),
        (_NEWEST_ID, "lhs.id in u or lhs.key > 1", 0),
        (_NEWEST_ID, "lhs.id == scalar u.id", 0),
        ("id\n        order by id desc", "lhs.id in u", 0),
        ("v = 2 in keys", "exists u", 1),
        ("v = 2 in keys", "not exists u", 1),
        ("v = id > 2", "exists u", 0),
    ],
)
def test_mysql_compares_a_let_that_it_stores_for_each_row(
    tmp_path, target, select, where, compared
):
    """In a semijoin over a hash join that has left memory, MySQL tests a row by the
    stored rows of another."""
    doc = public(emit(tmp_path, target, _STORED_BODY.format(select, where)))
    assert doc["status"] == "VERIFIED"
    assert doc["sql"].count(") <> 0)") == (compared if target == "mysql" else 0)


_HIDDEN_BODY = (
    "query result:\n    let u:\n        capture lhs\n        from rhs\n"
    "        where rhs.id == lhs.key\n        select w = rhs.key + lhs.id\n{}"
    "    from lhs\n    let s = seen\n    left join s on s.id == lhs.id\n{}"
    "    select:\n        a = lhs.id\n{}"
    "table seen:\n    from lhs\n{}    select id = lhs.id\n"
)
_FIRST_ROW = "        order by id\n        limit 1\n"
_SCALAR_READ, _IN_READ = (
    ("", "        w = scalar u.w\n"),
    ("    where lhs.id in u\n", ""),
)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("tail", ("", _FIRST_ROW))
@pytest.mark.parametrize("read", (_SCALAR_READ, _IN_READ))
@pytest.mark.parametrize(
    ("joined", "names"),
    [
        ("    let r = rhs\n    left join r on r.id == lhs.id\n", ("b1", "t1")),
        ("", ("t2", "t0")),
    ],
)
def test_no_select_of_a_let_hides_the_row_that_its_captured_fields_read(
    tmp_path, target, tail, read, joined, names
):
    """With a JOIN in `seen` too, the last SELECT of `u` and the JOIN that `result` reads
    have the same number, and that SELECT reads a row of each."""
    body = _HIDDEN_BODY.format(tail, *read, joined)
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED"
    added = re.findall(
        r'\(SELECT \("(\w+)"\."c1" \+ "(\w+)"\."c0"\)', doc["sql"].replace("`", '"')
    )
    assert added == [names]
    if joined:
        quote = "`" if target == "mysql" else '"'
        own, row = (f"{quote}{name}{quote}" for name in names)
        hidden = {**doc, "sql": doc["sql"].replace(own, row)}
        with pytest.raises(ValueError, match="stage scope spelling"):
            public(probe.encoded(hidden))


def reformed(doc, forms):
    """The document with another text for each token of the roles in `forms`, without
    the token for an empty text, and every later range moved."""
    sql = doc["sql"].encode()
    ranges = doc["ranges"]
    for token in [item for item in ranges if item["role"] in forms]:
        text = forms[token["role"]].encode()
        end, cut = token["end"], token["end"] - token["start"] - len(text)
        sql = sql[: token["start"]] + text + sql[end:]
        if not text:
            ranges = [item for item in ranges if item is not token]
        for item in ranges:
            item.update({k: item[k] - cut for k in ("start", "end") if item[k] >= end})
    return probe.encoded({**doc, "sql": sql.decode(), "ranges": ranges})


_EXISTS = ("exists_open", b"EXISTS ("), ("exists_close", b")")
_STAGE = ("membership_open", b" WHERE EXISTS ("), ("membership_close", b")")


@pytest.mark.parametrize(
    ("body", "opening", "closing"),
    [
        (kinds_body("left", predicate=f"{_PAIR} and {_HELD}"), *_EXISTS),
        (
            kinds_body("inner", predicate=f"{_PAIR} and {_HELD}"),
            ("exists_open", b"(EXISTS ("),
            ("exists_close", b") <> 0)"),
        ),
        (_ROWLESS_BODY.format(f"{_ROWLESS} and lhs.id in keys"), *_EXISTS),
        # An `=`, as the hint of a statement with a bound tells the forms apart too.
        (
            _CAPTURE_BODY.format("", "exists u").replace("id > 1", "id == 2"),
            *_EXISTS,
        ),
        (
            _ROWLESS_BODY.format(f"{_ROWLESS}\n{LATER_JOIN}    where lhs.id > 1"),
            *_STAGE,
        ),
    ],
)
def test_the_replay_refuses_the_other_form_of_an_existence_test(
    tmp_path, body, opening, closing
):
    doc = public(emit(tmp_path, "mysql", body))
    forms = {role: text.decode() for role, text in (opening, closing)}
    assert [item["role"] for item in doc["ranges"] if item["role"] in forms] == [*forms]
    with pytest.raises(ValueError, match="compare with 0"):
        public(reformed(doc, forms))


_VALUES = """table known:
    from rhs
    select id, key, found = 1, flag = key is None
table marks:
    from rhs
    select key, mark = coalesce(key, 0)
table totals:
    from known
    group by key
    select key, n = count(), top = max(found)
table once:
    from known
    select distinct id, found
table seen:
    from lhs
    let k = known
    left join k on k.id == lhs.key
    select id = lhs.id, found = k.found, flag = k.found is None
table halves:
    from rhs
    select half = nullif(rhs.key, 2)
table counted:
    from halves
    group by half
    select half, n = count()
table proved:
    from counted
    let k = known
    inner join k on k.id == counted.half
    select half = counted.half, found = k.found
table paired:
    from lhs
    let m = marks
    inner join m on True
    select id = lhs.id, mark = m.mark
table marked:
    from lhs
    let m = marks
    left join m on True
    select id = lhs.id, mark = m.mark
table sums:
    from rhs
    select id, plus = key + 1, found = 1, twice = key * 2 > 3
table sums_on:
    from sums
    select plus, next = plus + 1, both = found + 1
table alone:
    from rhs
    select plus = key + 1, small = not (key > 3)
"""
_READS = {
    # A query of `_VALUES`, then each filled value of its MySQL SQL: the JOIN input, its
    # column that tells a missing row, the value and the port.
    "left": (
        "from lhs\n    let k = known\n    left join k on k.key == lhs.id\n"
        "    where k.found is None\n    select a = lhs.id, b = k.flag",
        ["m1 c1 c2 c4", "m1 c1 c3 c5"],
    ),
    "right": (
        "from known\n    let l = lhs\n    right join l on l.key == known.id\n"
        "    select a = l.id, b = known.found",
        ["m0 c0 c2 c2", "m0 c0 c3 c3"],
    ),
    "full": (
        "from known\n    let l = lhs\n    full join l on l.id == known.found\n"
        "    select a = l.id, b = known.flag",
        ["m0 c0 c2 c2", "m0 c0 c3 c3"] * 2,
    ),
    "key": (
        "from lhs\n    let m = marks\n    left join m on m.key == lhs.id\n"
        "    select a = lhs.id, b = m.mark",
        ["m1 c0 c1 c3"],
    ),
    # `seen` fills `found` with NULL itself; only the value above its JOIN is left.
    "below": (
        "from lhs\n    let s = seen\n    left join s on s.id == lhs.key\n"
        "    select a = lhs.id, b = s.flag",
        ["m1 c0 c2 c4", "m1 c0 c3 c5", "m3 c0 c2 c4"],
    ),
    "lateral": (
        "let last:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.id\n"
        "        select key, id, mine = lhs.id\n    from lhs\n    left join last on True\n"
        "    select a = lhs.id, b = last.mine",
        ["m1 c1 c2 c4"],
    ),
    # No column of `marks` tells a missing row here, so a LIMIT keeps it from a merge.
    "no key": (
        "from lhs\n    let m = marks\n    left join m on True\n"
        "    select a = lhs.id, b = m.mark",
        [],
    ),
    # The INNER JOIN's ON proves `half`, which a group computes, never None.
    "proved": (
        "from lhs\n    let p = proved\n    left join p on True\n"
        "    where p.found is None\n    select a = lhs.id, b = p.found",
        ["m3 c0 c1 c3"],
    ),
    # That LIMIT stores `marks`, so MySQL computes its value no more behind `marked`.
    "stored": (
        "from lhs\n    let w = marked\n    left join w on w.id == lhs.key\n"
        "    select a = lhs.id, b = w.mark",
        [],
    ),
    # A value that is NULL wherever `key` is needs neither: MySQL finds it NULL there.
    "strict": (
        "from lhs\n    let s = sums\n    left join s on s.id == lhs.key\n"
        "    select a = lhs.id, b = s.plus, c = s.found, d = s.twice",
        ["m1 c0 c2 c4"],
    ),
    # `both` reads the constant of `sums`, and `next` a value that is NULL by itself.
    "strict through another": (
        "from lhs\n    let c = sums_on\n    left join c on c.plus == lhs.key\n"
        "    select a = lhs.id, b = c.plus, c = c.next",
        [],
    ),
    "strict alone": (
        "from lhs\n    let o = alone\n    left join o on True\n"
        "    where o.plus is None\n    select a = lhs.id, b = o.small",
        [],
    ),
    # MySQL can compute `plus is None` of a FULL JOIN before it has read a row.
    "strict full": (
        "from sums\n    let l = lhs\n    full join l on l.id == sums.plus\n"
        "    select a = l.id, b = sums.twice",
        ["m0 c0 c1 c1", "m0 c0 c2 c2", "m0 c0 c3 c3"] * 2,
    ),
    "strict full alone": (
        "from alone\n    let l = lhs\n    full join l on l.id == alone.plus\n"
        "    select a = l.id, b = alone.small",
        [],
    ),
    "strict lateral": (
        "let last:\n        capture lhs\n        from rhs\n        where rhs.key == lhs.id\n"
        "        select plus = rhs.key + lhs.id\n    from lhs\n    left join last on True\n"
        "    where last.plus > 3\n    select a = lhs.id, b = last.plus",
        [],
    ),
    "inner": (
        "from lhs\n    let k = known\n    inner join k on k.id == lhs.key\n"
        "    select a = lhs.id, b = k.found",
        [],
    ),
    "kept": (
        "from known\n    let l = lhs\n    left join l on l.key == known.id\n"
        "    select a = l.id, b = known.found",
        [],
    ),
    "grouped": (
        "from lhs\n    let t = totals\n    left join t on t.key == lhs.id\n"
        "    select a = lhs.id, b = t.n, c = t.top",
        [],
    ),
    "distinct": (
        "from lhs\n    let o = once\n    left join o on o.id == lhs.key\n"
        "    select a = lhs.id, b = o.found",
        [],
    ),
}


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", _READS)
def test_mysql_fills_the_values_of_an_outer_join_with_null(
    tmp_path, target, shape, policy
):
    """MySQL merges a relation into its reader and then computes a value such as
    `found = 1` or `coalesce(key, 0)` for a row that the JOIN did not find too."""
    query, filled = _READS[shape]
    body = f"{_VALUES}query result:\n    {query}\n"
    doc = public(emit(tmp_path, target, body, policy=policy))
    assert doc["status"] == "VERIFIED"
    mysql = target == "mysql"
    form = r"IF\(`(m\d)`\.`(c\d)` IS NULL, NULL, `\1`\.`(c\d)`\) AS `(c\d)`"
    found = [" ".join(item) for item in re.findall(form, doc["sql"])]
    assert found == (filled if mysql else [])
    assert len(re.findall(r"\bIF\(", doc["sql"])) == len(found)
    limits = doc["sql"].count(" LIMIT 18446744073709551615)")
    stored = {"no key": 1, "stored": 1, "strict through another": 1}
    # Each arm of the FULL JOIN reads the stored relation as a whole too.
    stored["strict full alone"] = 3
    assert limits == mysql * stored.get(shape, 0)
    # The second arm tells its rows by that column too, as its key is a value.
    orphans = mysql and shape in ("full", "strict full", "strict full alone")
    assert ("WHERE `m0`.`c0` IS NULL)" in doc["sql"]) == orphans


@pytest.mark.parametrize("shape", ["left", "no key", "proved"])
def test_the_replay_refuses_a_bare_value_behind_an_outer_join(tmp_path, shape):
    body = f"{_VALUES}query result:\n    {_READS[shape][0]}\n"
    doc = public(emit(tmp_path, "mysql", body))
    added = {
        item["role"]: ""
        for item in doc["ranges"]
        if item["role"].startswith(("null_extension_", "every_row"))
    }
    assert added
    with pytest.raises(ValueError, match="NULL-extended|values alone"):
        public(reformed(doc, added))


# Each value of a relation `r`, and whether the JOIN has to write it: what MySQL computes for a
# row without a partner is NULL, or a value or an error.
_FILLED = {
    "key + 1": False,
    "-key": False,
    "key * (2 if key is None else 3)": False,
    "key - coalesce(id, 0)": False,
    "key / 2": False,
    "key % id": False,
    "Float(key) * 1.5": False,
    "abs(key)": False,
    "nullif(key, 2)": False,
    "key == id": False,
    "key != 2": False,
    "not (key < 3)": False,
    "key > 1 and id < 9": False,
    "key > 1 or id < 9": False,
    "key in (1, 2)": False,
    "1 <= key <= 3": False,
    "key + 1 if id > 2 else key * 2": False,
    "Float(key) if id > 2 else Float(id)": False,
    'label if id > 2 else concat(label, "z")': False,
    "key > 1 if id > 2 else key < 9": False,
    'label like "a%"': False,
    'concat(label, coalesce(label, "x"))': False,
    "lower(label)": False,
    "len(label)": False,
    'starts_with(label, "a")': False,
    "Text(key)": False,
    "1": True,
    "coalesce(key, 0)": True,
    "key is None": True,
    "same_value(key, 2)": True,
    "1 if key > 2 else 0": True,
    "key if key > 2 else 0": True,
    "key > 1 and id is not None": True,
    "key > 1 or key is None": True,
    "coalesce(key, 0) in (1, 2)": True,
    # The bounds and the options do not count.
    "coalesce(key, 0) in (key, 3)": True,
    "1 <= coalesce(key, 0) <= key": True,
    "key in ()": True,
    "now()": True,
    "nullif(coalesce(key, 1), key)": True,
    # The sum in it can fail for the row that is not there.
    "key + (coalesce(key, 9223372036854775807) + 1)": True,
}


@pytest.mark.parametrize("value", _FILLED)
def test_mysql_writes_a_value_that_is_not_null_without_a_row(tmp_path, value):
    body = (
        f"table r:\n    from rhs\n    select id, v = {value}\nquery result:\n    from lhs\n"
        "    let k = r\n    left join k on k.id == lhs.key\n    select a = lhs.id, b = k.v\n"
    )
    item = probe.labelled_join_witness("mysql", body)
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    doc = public(outcome)
    assert doc["status"] == "VERIFIED"
    assert ("IF(`m1`.`c0` IS NULL, NULL, `m1`.`c1`)" in doc["sql"]) == _FILLED[value]


@pytest.mark.parametrize("value", ["lhs.key + rhs.key", "l.more + rhs.key"])
def test_mysql_writes_a_let_that_reads_a_computed_value_of_its_row(tmp_path, value):
    """The row of a `let` with a capture is there without a partner too: a sum of it can
    fail then, a field cannot."""
    row = value.partition(".")[0]
    body = (
        "table l:\n    from lhs\n    select id, more = key + 1\nquery result:\n"
        f"    let last:\n        capture {row}\n        from rhs\n        where rhs.id == {row}.id\n"
        f"        select id, v = {value}\n    from {row}\n    left join last on True\n"
        f"    select a = {row}.id, b = last.v\n"
    )
    doc = public(emit(tmp_path, "mysql", body))
    assert doc["status"] == "VERIFIED"
    assert (" IS NULL, NULL, " in doc["sql"]) == (row == "l")


def test_mysql_merges_a_let_with_a_capture_whose_value_can_fail(tmp_path):
    """Its rows need no LIMIT for a guard above the JOIN, which counts no filter of the let."""
    body = (
        "query result:\n    let last:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.id\n        select rate = 7 / rhs.key\n    from lhs\n"
        "    left join last on True\n    select a = lhs.id, b = last.rate\n"
    )
    doc = public(emit(tmp_path, "mysql", body))
    assert doc["status"] == "VERIFIED"
    assert " LIMIT " not in doc["sql"] and " IS NULL, NULL, " not in doc["sql"]


_FAILS = "q = key + 9223372036854775807"


@pytest.mark.parametrize(
    ("columns", "asked"),
    [
        (f"id, {_FAILS}", "(`m1`.`c0` IS NULL OR `m1`.`kept`)"),
        ("q = id * 2", "(`m1`.`c0` IS NULL OR `m1`.`kept`)"),
        (f"id, v = 7 / key, {_FAILS}", "(`m1`.`c0` IS NULL OR `m1`.`kept`)"),
        # Each of these is None in a removed row whose `key` is: it would read as a missing one.
        (_FAILS, None),
        (f"key, {_FAILS}", None),
        ("q = key", None),
        # Pietto's own SQL can fail to compute `v` for a row that the filter removes, so no
        # column can be asked: MySQL stores the relation, without those rows.
        (f"key, v = 7 / key, {_FAILS}", None),
        (f"key, v = 7 + coalesce(7 / key, 0) - key, {_FAILS}", None),
    ],
)
def test_mysql_asks_each_column_whether_a_row_is_left_out(tmp_path, columns, asked):
    """`key` alone can be None in a row that is there, and the guard of `7 / k.q` would
    then compute it for a row that the filter of `g` removes."""
    body = (
        f"table g:\n    from rhs\n    where key != 0\n    select {columns}\n"
        "table h:\n    from lhs\n    let k = g\n    left join k on True\n"
        "    select a = lhs.id, r = 7 / k.q\nquery result:\n    from h\n"
        "    where r > 1\n    select a\n"
    )
    doc = public(emit(tmp_path, "mysql", body))
    assert doc["status"] == "VERIFIED"
    assert (" LIMIT " in doc["sql"]) is (asked is None)
    assert re.findall(r"\([^()]* OR `m1`\.`kept`\)", doc["sql"]) == (
        [asked] if asked else []
    )


# Relations `g` that a filter at any depth leaves rows out of, and how the SQL then tells a row
# that the JOIN of `h` misses: by a column of `g` that is never None, or not at all, and `g`
# ends in the LIMIT.
_REMOVED = {
    "field": ("table g:\n    from rhs\n    where id != 2\n    select q = key\n", None),
    "below": (
        "table f:\n    from rhs\n    where id != 2\n    select key\n"
        "table g:\n    from f\n    select q = key * 2\n",
        None,
    ),
    # No other row of `g` has a None, but the rows that the ON removes do.
    "narrowed": (
        "table g:\n    from rhs\n    let l = lhs\n"
        "    inner join l on rhs.key is not None and rhs.id != 2\n    select q = rhs.key\n",
        None,
    ),
    "narrowed sum": (
        "table g:\n    from rhs\n    let l = lhs\n"
        "    inner join l on rhs.key is not None and rhs.id != 2\n"
        "    select q = rhs.key + 1\n",
        None,
    ),
    # MySQL stores the groups, and tests a reader's condition on a key after the filter.
    "group": (
        "table g:\n    from rhs\n    where id != 2\n    group by key\n"
        "    select q = key, top = max(key)\n",
        "(`m1`.`c0` IS NULL AND `m1`.`c1` IS NULL OR `m1`.`kept`)",
    ),
    "its own JOIN": (
        "table g:\n    from rhs\n    let l = lhs\n    left join l on l.id == rhs.id\n"
        "    where rhs.id != 2\n    select q = rhs.key, r = l.key\n",
        None,
    ),
    # `r` is None in a row of `g` without a partner.
    "its own JOIN, key": (
        "table g:\n    from rhs\n    let l = lhs\n    left join l on l.id == rhs.id\n"
        "    where rhs.id != 2\n    select q = rhs.key, r = l.id\n",
        None,
    ),
    "key of another table": (
        "table g:\n    from rhs\n    let l = lhs\n    inner join l on l.key == rhs.id\n"
        "    where rhs.id != 2\n    select q = rhs.key, r = l.id\n",
        "(`m1`.`c1` IS NULL OR `m1`.`kept`)",
    ),
    # Pietto's type of a test says nothing of None; `r` has a value in each row.
    "test": (
        "table g:\n    from rhs\n    where key != 0\n    select q = key, r = not (id > 1)\n",
        "(`m1`.`c0` IS NULL AND `m1`.`c1` IS NULL OR `m1`.`kept`)",
    ),
    "no filter": ("table g:\n    from rhs\n    select q = key\n", ""),
}


@pytest.mark.parametrize("kind", ["left", "right"])
@pytest.mark.parametrize("shape", _REMOVED)
def test_mysql_takes_no_row_that_a_filter_removes_for_a_missing_one(
    tmp_path, shape, kind
):
    """MySQL can test `7 / coalesce(k.q, 0)` on a row before the filter of `g` does."""
    relation, asked = _REMOVED[shape]
    left, right = ("g", "lhs") if kind == "right" else ("lhs", "g")
    k, other = ("g", "k") if kind == "right" else ("k", "lhs")
    body = (
        f"{relation}table h:\n    from {left}\n    let k = {right}\n"
        f"    {kind} join k on {k}.q == {other}.id\n"
        f"    select a = {other}.id, r = 7 / coalesce({k}.q, 0)\nquery result:\n    from h\n"
        "    where r > 1\n    select a\n"
    )
    doc = public(emit(tmp_path, "mysql", body))
    assert doc["status"] == "VERIFIED", doc["blockers"]
    assert (" LIMIT 18446744073709551615" in doc["sql"]) is (asked is None)
    form = r"\(`m\d`[^()]* OR `m\d`\.`kept`\)"
    found = {re.sub("`m\\d`", "`m1`", item) for item in re.findall(form, doc["sql"])}
    assert found == ({asked} if asked else set())


@pytest.mark.parametrize(("kind", "value"), [("left", "q"), ("full", "r")])
def test_mysql_stores_no_relation_that_needs_no_limit(tmp_path, kind, value):
    """No guard asks for the filter, or MySQL makes no inner JOIN of a FULL JOIN and tests the
    condition after the filter."""
    body = (
        "table g:\n    from rhs\n    where id != 2\n    select q = key\n"
        f"table h:\n    from lhs\n    let k = g\n    {kind} join k on k.q == lhs.id\n"
        "    select a = lhs.id, k.q, r = 7 / coalesce(k.q, 0)\nquery result:\n    from h\n"
        f"    where {value} > 1\n    select a, r\n"
    )
    doc = public(emit(tmp_path, "mysql", body))
    assert doc["status"] == "VERIFIED"
    assert " LIMIT " not in doc["sql"]
    assert (" IS NULL OR `m1`.`kept`)" in doc["sql"]) is (kind == "full")


def test_mysql_asks_a_full_join_for_a_column_of_the_tested_table(tmp_path):
    """MySQL makes no inner JOIN of it, so no column of another table is needed."""
    relation, _ = _REMOVED["key of another table"]
    body = (
        f"{relation}table h:\n    from lhs\n    let k = g\n    full join k on k.q == lhs.id\n"
        "    select a = lhs.id, r = 7 / coalesce(k.q, 0)\nquery result:\n    from h\n"
        "    where r > 1\n    select a\n"
    )
    doc = public(emit(tmp_path, "mysql", body))
    assert doc["status"] == "VERIFIED"
    assert "(`m1`.`c0` IS NULL OR `m1`.`kept`)" in doc["sql"].replace("`m3`", "`m1`")


def test_mysql_asks_the_columns_that_the_on_compares(tmp_path):
    """Neither `q`, which it can fail to compute, nor all three columns."""
    body = (
        f"table g:\n    from rhs\n    select key, half = nullif(key, 2), {_FAILS}\n"
        "table h:\n    from lhs\n    let k = g\n"
        "    left join k on k.key == lhs.id and k.half != 0\n"
        "    select a = lhs.id, r = 7 / k.half, k.q\nquery result:\n    from h\n"
        "    where r > 1\n    select a\n"
    )
    doc = public(emit(tmp_path, "mysql", body))
    assert doc["status"] == "VERIFIED"
    assert "(`m1`.`c0` IS NULL AND `m1`.`c1` IS NULL OR " in doc["sql"]


def test_the_replay_refuses_a_kept_row_beside_a_column_that_can_be_none(tmp_path):
    body = (
        "table g:\n    from rhs\n    where key != 0\n    select id, q = key\n"
        "table h:\n    from lhs\n    let k = g\n    left join k on True\n"
        "    select a = lhs.id, r = 7 / k.q\nquery result:\n    from h\n"
        "    where r > 1\n    select a\n"
    )
    doc = public(emit(tmp_path, "mysql", body))
    assert "(`m1`.`c0` IS NULL OR `m1`.`kept`)" in doc["sql"]
    with pytest.raises(ValueError, match="a value in each row"):
        public(reformed(doc, {"kept_missing_column": "`c1`"}))


def test_the_replay_refuses_a_filled_value_that_is_null_by_itself(tmp_path):
    """The IF would keep MySQL from planning the JOIN as an inner one."""
    body = f"{_VALUES}query result:\n    {_READS['strict'][0]}\n"
    doc = public(emit(tmp_path, "mysql", body))
    with pytest.raises(ValueError, match="a column that tells"):
        public(wrapped(doc, "c3", "c0"))


def wrapped(doc, label, witness):
    """The document with the last JOIN column published as `label` written
    IF(<scope>.<witness> IS NULL, NULL, <column>) in the renderer's tokens."""
    sql, ranges = doc["sql"].encode(), doc["ranges"]
    text = [sql[item["start"] : item["end"]].decode() for item in ranges]
    *_, end = [
        i
        for i, item in enumerate(ranges)
        if item["role"] == "label"
        and text[i] == f"`{label}`"
        and ranges[i - 4]["role"] == "join_column_scope"
    ]
    port, scope = ranges[end - 1], text[end - 4]
    (read,) = [
        item
        for i, item in enumerate(ranges)
        if item["role"] == "join_column"
        and text[i] == f"`{witness}`"
        and text[i - 2] == scope
    ]
    before = {
        end - 4: [
            ("syntax", "null_extension_open", "IF(", port),
            ("identifier", "null_extension_scope", scope, port),
            ("syntax", "null_extension_qualifier", ".", port),
            ("identifier", "null_extension_column", f"`{witness}`", read),
            ("syntax", "null_extension_then", " IS NULL, NULL, ", port),
        ],
        end - 1: [("syntax", "null_extension_close", ")", port)],
    }
    tokens = [item for item in ranges if item["kind"] != "expression_range"]
    out, made, offset, points = b"", [], 0, []
    for i, item in enumerate(tokens):
        out += sql[offset : item["start"]]
        for kind, role, piece, owner in before.get(i, []):
            made.append({**owner, "kind": kind, "role": role, "start": len(out)})
            out += piece.encode()
            made[-1]["end"] = len(out)
            points.append((item["start"], len(piece.encode())))
        made.append({**item, "start": len(out)})
        out += sql[item["start"] : item["end"]]
        made[-1]["end"], offset = len(out), item["end"]
    out += sql[offset:]
    # An expression keeps its own tokens: it starts after and ends before an insertion.
    for item in ranges[len(tokens) :]:
        start = item["start"] + sum(n for p, n in points if p <= item["start"])
        end = item["end"] + sum(n for p, n in points if p < item["end"])
        made.append({**item, "start": start, "end": end})
    return probe.encoded({**doc, "sql": out.decode(), "ranges": made})


def test_the_replay_refuses_a_filled_value_of_a_stored_relation(tmp_path):
    """MySQL stores `marks` for its LIMIT and computes its value no more, so the IF
    that the JOIN of `marked` wrote around it before is refused."""
    body = f"{_VALUES}query result:\n    {_READS['stored'][0]}\n"
    doc = public(emit(tmp_path, "mysql", body))
    assert not re.search(r"\bIF\(", doc["sql"])
    with pytest.raises(ValueError, match="a column that tells"):
        public(wrapped(doc, "c3", "c0"))


_FLOATS = """table plain:
    from sa
    select z = ratio
table few:
    from sb
    select:
        rid
        z = ratio
    limit 3
table wide:
    from few
    where rid > 0
    select:
        rid
        z
table picked:
    from sa
    where any(o.rid == sa.rid for o in sb)
    select:
        rid
        z = ratio
table filled:
    let near:
        capture picked
        from sb
        where sb.rid == picked.rid
        select:
            rid = sb.rid
        order by:
            rid
        limit 1
    from picked
    let n = near
    left join n on True
    select:
        z = picked.z
query result:
"""
_EQUAL_FLOATS = {
    # Rows of source tables: MySQL compares the columns, and can use an index.
    "row": ("    from sa\n    select:\n        r = sa.ratio == sa.ratio\n", 0),
    "tables": (
        "    from sa\n    let o = sb\n    inner join o on o.ratio == sa.ratio\n"
        "    where sa.ratio != o.ratio\n    select:\n        r = sa.ratio\n",
        0,
    ),
    "full": (
        "    from sa\n    let o = sb\n    full join o on o.ratio == sa.ratio\n"
        "    select:\n        r = sa.ratio\n",
        0,
    ),
    "literal": (
        "    from sa\n    where ratio == 0.0 or 0.0 <= ratio <= 0.0\n"
        "    select:\n        r = ratio in (0.0, 1.5)\n",
        0,
    ),
    "any of a literal": (
        "    from sa\n    where any(o.ratio == 0.0 for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        0,
    ),
    "any of a literal before a join": (
        "    from sa\n    where any(o.rid == sa.rid and o.ratio == 0.0 for o in sb)\n"
        "    let p = sb\n    inner join p on p.rid == sa.rid\n"
        "    select:\n        r = sa.ratio\n",
        0,
    ),
    "any of a band": (
        "    from sa\n    where any(o.ratio <= sa.ratio <= o.ratio for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        0,
    ),
    "any beside bounds": (
        "    from sa\n    where any(o.rid == sa.rid and sa.ratio <= 0.0 <= sa.ratio "
        "for o in sb)\n    select:\n        r = sa.ratio\n",
        0,
    ),
    "captured own literal": (
        "    let u:\n        capture sa\n        from sb\n"
        "        where sb.rid == sa.rid and sb.ratio == 0.0\n"
        "        select:\n            rid = sb.rid\n"
        "    from sa\n    where exists u\n    select:\n        r = ratio\n",
        0,
    ),
    "lateral own literal": (
        "    let u:\n        capture sa\n        from sb\n"
        "        where sb.rid == sa.rid and sb.ratio == 0.0\n"
        "        select:\n            rid = sb.rid\n"
        "    from sa\n    inner join u on True\n    select:\n        r = sa.ratio\n",
        0,
    ),
    # A relation read, a semijoin of MySQL's.
    "any": (
        "    from sa\n    where any(o.ratio == sa.ratio for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        2,
    ),
    "not any": (
        "    from sa\n    where not any(same_value(o.ratio, sa.ratio) for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        2,
    ),
    # There also the row outside beside a constant, which can be -0.0 itself.
    "any beside a literal": (
        "    from sa\n    where any(o.rid == sa.rid and sa.ratio == -0.0 for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        2,
    ),
    "not any beside literals": (
        "    from sa\n    where not any(o.rid == sa.rid and sa.ratio in (0.0, 1.5) "
        "and 0.0 <= sa.ratio <= 0.0 for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        6,
    ),
    "not any beside a literal before a join": (
        "    from sa\n"
        "    where not any(o.rid == sa.rid and sa.ratio == 0.0 for o in sb)\n"
        "    let p = sb\n    inner join p on p.rid == sa.rid\n"
        "    select:\n        r = sa.ratio\n",
        2,
    ),
    "nested any beside a literal": (
        "    from sa\n    where any(o.rid == sa.rid and any(i.rid == o.rid and "
        "o.ratio == 0.0 for i in sa) for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        2,
    ),
    "captured beside a literal": (
        "    let u:\n        capture sa\n        from sb\n"
        "        where sb.rid == sa.rid and sa.ratio == 0.0\n"
        "        select:\n            rid = sb.rid\n"
        "    from sa\n    where exists u\n    select:\n        r = ratio\n",
        2,
    ),
    # The guard of the product writes its operands three times.
    "any of a product": (
        "    from sa\n    where any(sa.ratio * (1.0 if o.ratio == sa.ratio else 2.0) "
        "== o.ratio for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        8,
    ),
    "order in any": (
        "    from sa\n    where any(o.ratio < sa.ratio for o in sb)\n"
        "    select:\n        r = sa.ratio\n",
        0,
    ),
    "member": (
        "    from plain\n    where z in plain\n    select:\n        r = 1.5 not in plain\n",
        4,
    ),
    "captured": (
        "    let u:\n        capture sa\n        from sb\n        where sb.rid == sa.rid\n"
        "        select:\n            z = ratio\n"
        "    from sa\n    where ratio in u\n    select:\n        r = ratio\n",
        2,
    ),
    "captured, limited": (
        "    let u:\n        capture sa\n        from sb\n        where sb.ratio == sa.ratio\n"
        "        select:\n            z = ratio\n        order by:\n            rid\n        limit 1\n"
        "    from sa\n    where ratio in u\n    select:\n        r = ratio\n",
        4,
    ),
    # Rows of a relation that MySQL stores, here for its LIMIT, also through one it merges.
    "stored": (
        "    from sa\n    let o = few\n    left join o on o.z == sa.ratio\n"
        "    select:\n        r = sa.ratio\n",
        2,
    ),
    "merged": (
        "    from sa\n    let o = wide\n    inner join o on o.rid == sa.rid\n"
        "    where o.z == sa.ratio\n    select:\n        r = sa.ratio in (o.z, 0.5)\n",
        5,
    ),
    # There also beside a constant, and in a range, which can be one of one value.
    "stored literal": (
        "    from wide\n    where -0.0 == z or z in (0.0, 1.5)\n"
        "    select:\n        r = same_value(z, 0.0) and z < 1.5\n",
        7,
    ),
    "stored range": (
        "    from wide\n    where 0.0 <= z <= 0.0\n    select:\n        r = z\n",
        3,
    ),
    "stored bounds": (
        "    from wide\n    where z <= 0.0 <= z\n    select:\n        r = z\n",
        3,
    ),
    "any of stored bounds": (
        "    from sa\n    where any(o.rid == sa.rid and o.z <= -0.0 <= o.z for o in few)\n"
        "    select:\n        r = sa.ratio\n",
        3,
    ),
    "any of a stored literal": (
        "    from sa\n    where any(o.z == 0.0 for o in few)\n"
        "    select:\n        r = sa.ratio\n",
        2,
    ),
    # MySQL stores `picked` too, which ends in HAVING TRUE for the LATERAL table beside it.
    "any of a relation apart from a LATERAL table": (
        "    from filled\n    where any(o.z == 0.0 for o in picked)\n"
        "    select:\n        r = filled.z\n",
        2,
    ),
    # MySQL misreads no equality of two sums over an outer JOIN, so none is coalesced.
    "two sides of a FULL JOIN": (
        "    from sa\n    full join sb on sa.rid == sb.rid\n"
        "    where sa.ratio == sb.ratio\n    select:\n        r = sa.ratio\n",
        2,
    ),
    "any beside a stored literal": (
        "    from few\n    where any(o.rid == few.rid and few.z == 0.0 for o in sb)\n"
        "    select:\n        r = few.z\n",
        2,
    ),
    "any beside stored bounds": (
        "    from few\n    where any(o.rid == few.rid and few.z <= 0.0 <= few.z for o in sb)\n"
        "    select:\n        r = few.z\n",
        3,
    ),
    "any of a band around a stored value": (
        "    from few\n    where any(o.ratio <= few.z <= o.ratio for o in sb)\n"
        "    select:\n        r = few.z\n",
        3,
    ),
    "captured stored literal": (
        "    let u:\n        capture sa\n        from few\n"
        "        where few.rid == sa.rid and few.z == 0.0\n"
        "        select:\n            rid = few.rid\n"
        "    from sa\n    where exists u\n    select:\n        r = ratio\n",
        2,
    ),
}


def _float_emission(tmp_path, target, shape):
    item = probe.float_program(target, ("sa", "sb"), _FLOATS + _EQUAL_FLOATS[shape][0])
    return probe.compile_case(tmp_path, *(item[k] for k in ("source", "contract")))[1]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", _EQUAL_FLOATS)
def test_mysql_compares_two_floats_as_sums_with_zero_where_it_may_store_one(
    tmp_path, target, shape
):
    """MySQL finds a Float in a temporary table in MEMORY by its bits, so -0.0 and 0.0
    are apart there; `x + 0e0` is 0.0 for both. Elsewhere it compares the columns."""
    doc = public(_float_emission(tmp_path, target, shape))
    assert doc["status"] == "VERIFIED", doc["blockers"]
    zeros = _EQUAL_FLOATS[shape][1] if target == "mysql" else 0
    assert doc["sql"].count(" + 0e0") == zeros


@pytest.mark.parametrize(
    "shape", [name for name, (_, zeros) in _EQUAL_FLOATS.items() if zeros]
)
def test_the_replay_refuses_a_bare_float_where_mysql_may_store_one(tmp_path, shape):
    doc = public(_float_emission(tmp_path, "mysql", shape))
    with pytest.raises(ValueError, match="canonical"):
        public(reformed(doc, {"float_comparison_zero": ""}))


_FLOAT = {
    "storage": {"kind": "my_double"},
    "nullable": True,
    "domain": probe.FINITE_FLOAT,
}
_ONE_ROW = """    let one:
        from rows
        where id == 1
        select x
    from rows
    where {}
"""


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize(
    ("body", "bound", "written"),
    [
        (_ONE_ROW.format("x in one"), {}, "`x` + 0e0 IN (SELECT `e0`.`c0` + 0e0 FROM"),
        (
            _ONE_ROW.format("not (x not in one)"),
            {},
            "`x` + 0e0 NOT IN (SELECT `e0`.`c0` + 0e0 FROM",
        ),
        # A literal that a `?` holds stands once: a list with a NULL is a range too.
        (
            "    let o = rows\n    left join o on o.id == rows.id and 0.0 == o.x\n",
            {"0": "`m1`.`x` IN (CAST(? AS DOUBLE), NULL)"},
            "(CAST(0.0e0 AS DOUBLE) >= `m1`.`x` AND CAST(0.0e0 AS DOUBLE) <= `m1`.`x`)",
        ),
        (
            "    from rows\n    where any(o.id == rows.id and o.x in (0.0,) for o in rows)\n",
            {"0": "`e0`.`x` IN (CAST(? AS DOUBLE), NULL)"},
            "(`e0`.`x` >= CAST(0.0e0 AS DOUBLE) AND `e0`.`x` <= CAST(0.0e0 AS DOUBLE))",
        ),
    ],
)
def test_mysql_finds_both_zeros_of_a_float_where_it_reads_an_index_in_order(
    tmp_path, body, bound, written, policy
):
    """MySQL looks a zero up by its bits for an ORDER BY, a MIN or a MAX. The replay
    derives the form of each such test and refuses the test without it."""
    body = (
        body
        if "    from rows\n    where" in body
        else body.replace("    let o", "    from rows\n    let o")
    )
    if bound and policy == "bind_safe_literals":
        written = bound["0"]
    for tail, forms in (("", 0), ("    order by rows.id desc\n    limit 5\n", 1)):
        _, data = probe.temporal_case(
            tmp_path,
            "mysql",
            body + "    select r = rows.id\n" + tail,
            policy,
            fields=(("id", "Int", False), ("x", "Float", True)),
            representations={"x": _FLOAT},
            environment=(
                {
                    "key": "parameter_protocol",
                    "scope": "statement",
                    "value": "mysql_prepared",
                },
            ),
        )
        doc = public(data)
        assert doc["status"] == "VERIFIED", doc
        # The two values of a membership read are sums in every statement.
        always = " IN (SELECT" in written
        assert doc["sql"].count(written) == (1 if always else forms)
    for role, text in (("float_comparison_zero", ""), ("float_comparison_null", ")")):
        if any(item["role"] == role for item in doc["ranges"]):
            with pytest.raises(ValueError):
                public(reformed(doc, {role: text}))


_STORED = """table limited:
    from rhs
    select id, key
    limit 3
table placed:
    from rhs
    select:
        id
        key
        place = rank() window(order by id)
table both:
    union all:
        from lhs
        from rhs
table seeds:
    values(id: Int, key: Int | None):
        1, 2
        2, None
table nothing:
    values(id: Int, key: Int | None)
table asked:
    from rhs
    select id, key, seen = any(o.key == rhs.id for o in rhs)
table padded:
    from rhs
    select id, code = lpad("ab" if key > 7 else "c", 3, "0")
table overall:
    from rhs
    select n = count(), top = max(rhs.id)
table kept:
    from totals
    where totals.n > 0
    select key, n
table paired_full:
    from lhs
    let r = rhs
    full join r on r.id == lhs.id
    select id = lhs.id, rid = r.id
table common:
    intersect distinct:
        from lhs
        from rhs
table rest:
    except distinct:
        from lhs
        from rhs
table left_part:
    from lhs
    select id, part = Float(id)
table right_part:
    from rhs
    select id, part = Float(id)
table common_part:
    intersect distinct left_part, right_part
table bumped:
    from rhs
    select id, key, seen = any(o.key == rhs.id and o.id > 1 for o in rhs)
table numbered:
    from rhs
    select:
        id
        row = row_number() window(order by key)
table summed:
    from rhs
    select:
        id
        row = row_number() window(order by key)
        total = sum(id) window(partition by key)
table latest:
    let recent:
        capture lhs
        from rhs
        where rhs.id >= lhs.id
        select id
        order by key
        limit 1
    from lhs
    let r = recent
    cross join r
    select id = lhs.id, row = r.id
table tested:
    let recent:
        capture lhs
        from rhs
        where rhs.id >= lhs.id
        select id
        order by key
        limit 1
    from lhs
    where lhs.id {test}
    select id, key
"""
# A query that reads a relation, the literal policy, and on MySQL: "named" (each read
# selects every row of the relation's name), "kept" (so read, of a relation that MySQL
# would merge but for its LIMIT), None (read by its bare name), or the relation that it
# refuses to read more than once.
_FULL = "from lhs\n    let {a} = {table}\n    full join {a} on {a}.{key} == lhs.id\n"
_LIMITED = ("in recent", "not in recent", "== scalar recent.id")
_TWICE = {
    "every_row": (
        "from lhs\n    let m = marks\n    left join m on True\n    let p = paired\n"
        "    left join p on p.id == lhs.key\n    select a = lhs.id, b = p.mark",
        "named",
    ),
    "every_row_thrice": (
        "from lhs\n"
        + "".join(f"    let {a} = marks\n    left join {a} on True\n" for a in "uvw")
        + "    select a = lhs.id, b = u.mark, c = v.mark, d = w.mark",
        "named",
    ),
    "limit": (
        _FULL.format(a="x", table="limited", key="id")
        + "    select a = lhs.id, b = x.key",
        "named",
    ),
    "numbered": (
        _FULL.format(a="n", table="numbered", key="id")
        + "    select a = lhs.id, b = n.row",
        "named",
    ),
    "summed": (
        _FULL.format(a="n", table="summed", key="id")
        + "    select a = lhs.id, b = n.row, c = n.total",
        "kept",
    ),
    "summed, three reads": (
        _FULL.format(a="n", table="summed", key="id")
        + "    let m = summed\n    left join m on m.id == lhs.id\n"
        + "    select a = lhs.id, b = n.row, c = m.row",
        "kept",
    ),
    "summed once": (
        "from lhs\n    let n = summed\n    left join n on n.id == lhs.id\n"
        "    select a = lhs.id, b = n.row",
        None,
    ),
    "limited let": (
        "from latest\n    let n = latest\n    left join n on n.id == latest.id\n"
        "    select a = latest.row, b = n.row",
        "kept",
    ),
    "limited let, three operands": (
        "union all:\n        from latest\n        from latest\n        from latest",
        "kept",
    ),
    "limited let, three reads": (
        "from latest\n    let n = latest\n    left join n on n.id == latest.id\n"
        "    let m = latest\n    left join m on m.id == latest.id\n"
        "    select a = latest.row, b = n.row, c = m.row",
        "kept",
    ),
    **{
        f"where {test}": (
            "from lhs\n    let n = tested\n    left join n on n.id == lhs.id\n"
            "    let m = tested\n    left join m on m.id == lhs.key\n"
            "    select a = lhs.id, b = n.key, c = m.key",
            "kept",
        )
        for test in _LIMITED
    },
    "distinct": (
        _FULL.format(a="o", table="once", key="id")
        + "    select a = lhs.id, b = o.found",
        "named",
    ),
    "group": (
        _FULL.format(a="t", table="totals", key="key")
        + "    select a = lhs.id, b = t.n",
        "named",
    ),
    "window": (
        _FULL.format(a="w", table="placed", key="id")
        + "    select a = lhs.id, b = w.place",
        "named",
    ),
    "set": (
        _FULL.format(a="u", table="both", key="id")
        + "    select a = lhs.id, b = u.key",
        "named",
    ),
    "values": (
        _FULL.format(a="v", table="seeds", key="id")
        + "    select a = lhs.id, b = v.key",
        "named",
    ),
    "subquery": (
        _FULL.format(a="q", table="asked", key="id")
        + "    select a = lhs.id, b = q.seen",
        "named",
    ),
    "pad": (
        _FULL.format(a="p", table="padded", key="id")
        + "    select a = lhs.id, b = p.code",
        "named",
    ),
    "full": (
        _FULL.format(a="f", table="paired_full", key="id")
        + "    select a = lhs.id, b = f.rid",
        "named",
    ),
    "self": (
        "from totals\n    let t = totals\n    inner join t on t.key == totals.key\n"
        "    select a = totals.key, b = t.n",
        "named",
    ),
    "merged": (
        _FULL.format(a="k", table="kept", key="key") + "    select a = lhs.id, b = k.n",
        "named",
    ),
    "three": (
        _FULL.format(a="t", table="totals", key="key")
        + "    let u = totals\n    left join u on u.key == lhs.key\n"
        "    select a = lhs.id, b = t.n, c = u.n",
        "named",
    ),
    "intersect": (
        _FULL.format(a="c", table="common", key="id")
        + "    select a = lhs.id, b = c.key",
        "common",
    ),
    "except": (
        _FULL.format(a="e", table="rest", key="id")
        + "    select a = lhs.id, b = e.key",
        "rest",
    ),
    "float intersect": (
        _FULL.format(a="c", table="common_part", key="id")
        + "    select a = lhs.id, b = c.part",
        "named",
    ),
    "float intersect three": (
        _FULL.format(a="c", table="common_part", key="id")
        + "    let d = common_part\n    left join d on d.id == lhs.key\n"
        "    select a = lhs.id, b = c.part, e = d.part",
        "named",
    ),
    "parameter": (
        _FULL.format(a="b", table="bumped", key="id")
        + "    select a = lhs.id, b = b.seen",
        "named",
        "bind_safe_literals",
    ),
    "literal": (
        _FULL.format(a="b", table="bumped", key="id")
        + "    select a = lhs.id, b = b.seen",
        "named",
    ),
    "operands": (
        "union all:\n        from limited\n        from limited\n        from limited",
        "named",
    ),
    "seven": (
        "union all:\n" + "\n".join(["        from totals"] * 7),
        "named",
    ),
    "aggregate": (
        _FULL.format(a="o", table="overall", key="n")
        + "    select a = lhs.id, b = o.top",
        None,
    ),
    "empty": (
        _FULL.format(a="v", table="nothing", key="id")
        + "    select a = lhs.id, b = v.key",
        None,
    ),
    "once": (
        "from lhs\n    let t = totals\n    left join t on t.key == lhs.id\n"
        "    select a = lhs.id, b = t.n",
        None,
    ),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", _TWICE)
def test_mysql_reads_every_row_of_a_stored_relation_that_it_reads_more_than_once(
    tmp_path, target, shape
):
    """MySQL keeps such a relation in one temporary table for the statement, and 8.4.12
    loses rows of the later reads of its bare name once that table leaves memory: each read
    is a SELECT of all its rows, which MySQL computes once. MySQL merges a relation with a
    `sum` window or a limited let, joined or read by its `where`, into each read and so
    would pick other tied rows for each: it ends in a LIMIT too. Two reads of MySQL's own
    INTERSECT or EXCEPT are refused at the first JOIN that reads it, with its own
    declaration beside it."""
    query, expected, *policy = _TWICE[shape]
    test = shape.removeprefix("where ")
    stored = _STORED.replace("{test}", test if test in _LIMITED else _LIMITED[0])
    body = f"{_VALUES}{stored}query result:\n    {query}\n"
    raw = emit(tmp_path, target, body, policy=(policy or ["preserve_literals"])[0])
    # The decoder reads no `lpad` and no `sum` window of an Int; Rust mutants hold the latter.
    doc = (document if shape == "pad" or shape.startswith("summed") else public)(raw)
    if target == "postgres" or expected in (None, "named", "kept"):
        assert doc["status"] == "VERIFIED"
        ranges = doc["ranges"]
        named = target == "mysql" and expected is not None
        opened = [i for i in ranges if i["role"] == "shared_open"]
        # A relation that MySQL merges reads a stored one once in the text for all its reads.
        assert bool(opened) == named
        assert doc["sql"].count("(SELECT * FROM ") == len(opened)
        assert doc["sql"].count(" LIMIT 18446744073709551615)") >= len(opened)
        limits = [i for i in ranges if i["role"] == "every_row"]
        if not shape.startswith("every_row"):
            assert len(limits) == (target == "mysql" and expected == "kept")
        assert not any(i["role"].startswith("copy_") for i in ranges)
        return
    assert doc["status"] == "BLOCKED"
    (blocker,) = doc["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == (
        "PIE-B1003",
        "relation_read_limit_exceeded",
    )
    # `float intersect` above: a set whose rows hold a Float has another form.
    assert "an INTERSECT or EXCEPT whose rows hold no Float" in blocker["suggestion"]
    lines = probe.join_witness(target, body)["source"].splitlines()
    declared = lines.index(f"table {expected}:") + 1
    related = [item["line"] for item in blocker["related"] if item is not None]
    joined = lines.index(query.split("\n")[2]) + 1
    assert (blocker["location"]["line"], related) == (joined, [declared])


def _let(
    picked,
    read="    let r = recent\n    cross join r\n    select id = lhs.id, row = r.v",
):
    return (
        "    let recent:\n        capture lhs\n        from rhs\n"
        f"        where rhs.id >= lhs.id\n        {picked}\n        limit 1\n"
        f"    from lhs\n{read}\n"
    )


def _placed(
    window, source="    from lhs\n", total="sum(lhs.id) window(partition by lhs.key)"
):
    return f"{source}    select:\n        id = lhs.id\n        row = {window}\n        total = {total}\n"


_HALVED = "    from lhs\n    let d = lhs.id % 2\n"
# The key of the shape, a relation that MySQL would merge, and whether it must store the
# relation for two reads, as the relation's picks among tied rows could differ.
_SETTLED = {
    "let": ("unique(id)", _let("select v = rhs.id\n        order by id desc"), False),
    "let, key last": (
        "unique(id)",
        _let("select v = rhs.id\n        order by key, id"),
        False,
    ),
    "let, two fields": (
        "unique(id, twin)",
        _let("select v = rhs.id\n        order by twin, id"),
        False,
    ),
    "tested let": (
        "unique(id)",
        _let(
            "select v = rhs.id\n        order by id desc",
            "    where lhs.id in recent\n    select id = lhs.id, row = lhs.key",
        ),
        False,
    ),
    "let, one of two fields": (
        "unique(id, twin)",
        _let("select v = rhs.id\n        order by id"),
        True,
    ),
    "let, no key": (None, _let("select v = rhs.id\n        order by id desc"), True),
    "let, no order": ("unique(id)", _let("select v = rhs.id"), True),
    # Two rows may both have None there.
    "let, nullable": (
        "unique(key)",
        _let("select v = rhs.id\n        order by key"),
        True,
    ),
    "window": (
        "unique(id)",
        _placed("row_number() window(partition by lhs.key order by lhs.id)"),
        False,
    ),
    "window, partition": (
        "unique(id, twin)",
        _placed("lag(lhs.key) window(partition by lhs.twin order by lhs.id)"),
        False,
    ),
    "window, frame": (
        "unique(id)",
        _placed(
            "max(lhs.key) window(order by lhs.id rows between 1 preceding and current row)"
        ),
        False,
    ),
    "window over a value": (
        "unique(id)",
        _placed("row_number() window(order by d, lhs.id)", _HALVED),
        False,
    ),
    "window over a value alone": (
        "unique(id)",
        _placed("row_number() window(order by d)", _HALVED),
        True,
    ),
    "named window": (
        "unique(id)",
        _placed(
            "last_value(lhs.key) window w",
            "    from lhs\n    let w = window(order by lhs.id"
            " rows between 2 preceding and current row)\n",
        ),
        False,
    ),
    "named window, tied": (
        "unique(id)",
        _placed(
            "last_value(lhs.key) window w",
            "    from lhs\n    let w = window(order by lhs.key"
            " rows between 2 preceding and current row)\n",
        ),
        True,
    ),
    "window, one tied": (
        "unique(id)",
        _placed(
            "row_number() window(order by lhs.id)",
            total="sum(lhs.id) window(partition by lhs.key)\n"
            "        n = ntile(2) window(order by lhs.key)",
        ),
        True,
    ),
    "window, tied frame": (
        "unique(id)",
        _placed(
            "max(lhs.id) window(order by lhs.key rows between 1 preceding and current row)"
        ),
        True,
    ),
    "window, no key": (None, _placed("row_number() window(order by lhs.id)"), True),
    "window over a join": (
        "unique(id)",
        _placed(
            "row_number() window(order by lhs.id)",
            "    from lhs\n    let r = rhs\n    left join r on r.key == lhs.key\n",
        ),
        True,
    ),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", _SETTLED)
def test_mysql_stores_a_relation_that_it_would_merge_only_where_rows_can_tie(
    tmp_path, target, shape
):
    """Where the order of a let's `limit` or of a window holds a whole `unique` key of its
    source, each read of the relation has the same rows, so MySQL may merge it into each
    read, where it can look up the few rows that a condition keeps."""
    key, relation, stored = _SETTLED[shape]
    body = (
        f"table latest:\n{relation}query result:\n    from latest\n    let n = latest\n"
        "    left join n on n.id == latest.id\n    where latest.id == 5\n"
        "    select a = latest.row, b = n.row\n"
    )
    item = probe.join_witness(target, body)
    contract = json.loads(item["contract"])
    for source in contract["sources"]:
        twin = {**source["fields"][0], "ordinal": 2, "name": "twin", "column": "twin"}
        source["fields"].append(twin)
    nullable = "    key: Int | None\n"
    keys = f"    row_key = {key}\n" if key else ""
    _, outcome = probe.compile_case(
        tmp_path,
        item["source"].replace(nullable, f"{nullable}    twin: Int\n{keys}"),
        json.dumps(contract),
        item["policy"],
    )
    # The decoder reads no `sum` window of an Int.
    doc = (document if "window" in shape else public)(outcome)
    assert doc["status"] == "VERIFIED", doc["blockers"]
    whole = [i for i in doc["ranges"] if i["role"] == "every_row"]
    assert len(whole) == (target == "mysql" and stored)
    assert ("(SELECT * FROM " in doc["sql"]) == (target == "mysql" and stored)


@pytest.mark.parametrize("read", ("full join", "two joins"))
@pytest.mark.parametrize("operation", ("intersect", "except"))
@pytest.mark.parametrize("kept", ("distinct", "all"))
def test_mysql_takes_the_advice_of_a_refused_second_read_of_a_set(
    tmp_path, kept, operation, read
):
    """A FULL JOIN takes both of its reads from one authored read, so a second declaration
    of the set does not help it: the refusal names a relation that MySQL stores."""
    query = (
        "from lhs\n    let c = {0}\n    full join c on c.id == lhs.id\n"
        "    select a = lhs.id, b = c.key"
        if read == "full join"
        else "from lhs\n    let c = {0}\n    left join c on c.id == lhs.id\n"
        "    let d = {0}\n    left join d on d.id == lhs.key\n"
        "    select a = lhs.id, b = c.key, c = d.key"
    )
    number = "n = row_number() window(order by id)"
    columns = (
        " distinct id, key"
        if kept == "distinct"
        else f":\n        id\n        key\n        {number}"
    )
    tables = (
        f"table common:\n    {operation} {kept}:\n        from lhs\n        from rhs\n"
        f"table w:\n    from common\n    select{columns}\n"
    )

    def result(table):
        (tmp_path / table).mkdir()
        body = f"{tables}query result:\n    {query.format(table)}\n"
        return public(emit(tmp_path / table, "mysql", body))

    (blocker,) = result("common")["blockers"]
    assert blocker["subject"]["detail"] == "relation_read_limit_exceeded"
    for part in (
        "`table w:` with `from common` and `select distinct id, key`",
        f"select `id`, `key` and `{number}` in `w` instead",
    ):
        assert part in blocker["suggestion"]
    doc = result("w")
    assert doc["status"] == "VERIFIED", doc["blockers"]


_CHAINED = """table outer:
    from lhs
    let x = lhs
    left join x on lhs.id == 3
    select id = lhs.id, xid = x.id
table joined:
    from lhs
    let r = rhs
    inner join r on lhs.id == r.id
    select id = lhs.id, xid = r.id
table chained:
    from lhs
    let x = lhs
    left join x on lhs.id == 3
    let r = rhs
    inner join r on lhs.id == r.id
    select id = lhs.id, xid = x.id
table stamped:
    from lhs
    let x = lhs
    left join x on lhs.id == 3
    let r = rhs
    inner join r on lhs.id == r.id
    select id = lhs.id, xid = x.id, stamp = 7
table ids:
    from chained
    select id
table both:
    from rhs
    select id
table asked:
    from lhs
    let x = lhs
    left join x on lhs.id == 3
    let r = rhs
    inner join r on lhs.id == r.id
    select id = lhs.id, xid = x.id, seen = exists both
table tested:
    from lhs
    let x = lhs
    left join x on lhs.id == 3
    where any(r.id == lhs.id for r in rhs)
    select id = lhs.id, xid = x.id
table above:
    from lhs
    let c = chained
    left join c on c.id == lhs.id
    select id = lhs.id, xid = c.xid
table filtered:
    from lhs
    let r = rhs
    inner join r on lhs.id == r.id
    where not any(z.id == lhs.key for z in rhs)
    select id = lhs.id, xid = r.id
table without:
    from lhs
    where not any(o.id == lhs.id for o in outer)
    select id = lhs.id, xid = lhs.key
table neither:
    from lhs
    where not any(j.id == lhs.id for j in joined) and lhs.key not in both
    select id = lhs.id, xid = lhs.key
table matched:
    from lhs
    let r = rhs
    inner join r on lhs.id == r.id and any(o.id == lhs.id for o in outer)
    select id = lhs.id, xid = r.id
table unmarked:
    from lhs
    let x = lhs
    left join x on lhs.id == 3
    let r = rhs
    inner join r on lhs.id == r.id
    select xid = x.id, seven = 7
table asking:
    from lhs
    where any(o.id == lhs.id for o in outer)
    let r = rhs
    inner join r on lhs.id == r.id
    select id = lhs.id, xid = r.id
table shared:
    intersect distinct both, both
"""
_LEFT = "from lhs\n    let c = {}\n    left join c on c.id == lhs.key\n"
_READ = "    select a = lhs.id, b = c.xid"
_ANY = "from lhs\n    where {}any({} for c in {})\n    select id"
_LET = (
    """let c:
        capture lhs
        from outer
        where outer.id == lhs.key and {}
        select xid
    from lhs
    cross join c
"""
    + _READ
)
# A let that reads the relation once per outer row, up to its own LIMIT.
_TOP = (
    "let {0}:\n        capture lhs\n        from {1}\n        where {1}.id == lhs.key\n"
    "        select id\n        order by id desc\n        limit 1\n    "
)
# A query that reads a relation, and how many of its SQL's relations end in MySQL's largest
# LIMIT, each of two or more reads of one among them, or the relation that it refuses.
_RERUN = {
    "left": (_LEFT.format("chained") + _READ, 1),
    "right": (
        "from chained\n    let c = lhs\n    right join c on c.key == chained.id\n"
        "    select a = c.id, b = chained.xid",
        1,
    ),
    "full": (_LEFT.format("chained").replace("left", "full") + _READ, 3),
    "any": (_ANY.format("", "c.id == lhs.key", "chained"), 1),
    "not any": (_ANY.format("not ", "c.id == lhs.key", "chained"), 1),
    # MySQL may make an EXISTS of it that reads the outer row.
    "in": ("from lhs\n    where lhs.key in ids\n    select id", 1),
    "let": (
        _LET.replace(" and {}", "").replace("outer", "chained"),
        1,
    ),
    "in an ordered let": (
        _TOP.format("m", "chained") + "from lhs\n    where lhs.id in m\n    select id",
        1,
    ),
    "not in an ordered let": (
        _TOP.format("m", "chained")
        + "from lhs\n    where lhs.id not in m\n    select id",
        1,
    ),
    "ordered let over an outer join alone": (
        _TOP.format("m", "outer") + "from lhs\n    where lhs.id in m\n    select id",
        0,
    ),
    # MySQL merges a relation whose output is a subquery that reads no column of its row.
    "subquery output": (_LEFT.format("asked") + _READ, 1),
    "chain of outer joins": (_LEFT.format("above") + _READ, 1),
    # A test inside the reader's own test is the other JOIN, and one in the relation's WHERE;
    # inside an outer JOIN each is compared and is none.
    "nested any": (
        _ANY.format(
            "not ", "c.id == lhs.key and any(r.key == c.id for r in rhs)", "outer"
        ),
        1,
    ),
    # Also where the outer `any` compares with 0, before a RIGHT JOIN.
    "nested any before a right join": (
        "from lhs\n    let c = rhs\n    where any(\n"
        "        o.id == lhs.key and any(r.key == o.id for r in rhs) for o in outer\n"
        "    )\n    right join c on c.id == lhs.key\n    select a = c.id, b = lhs.id",
        1,
    ),
    "tested any": (_ANY.format("", "c.id == lhs.key", "tested"), 1),
    "tested left": (_LEFT.format("tested") + _READ, 0),
    "tested in on": (_ANY.format("not ", "c.id == lhs.key", "matched"), 1),
    "tested before a join": (_ANY.format("not ", "c.id == lhs.key", "asking"), 1),
    "tested in a let": (_LET.format("outer.id in both"), 1),
    # A `not any` is an antijoin: it needs a JOIN beside it, or an outer JOIN in what it reads.
    "filtered any": (_ANY.format("", "c.id == lhs.key", "filtered"), 1),
    "filtered left": (_LEFT.format("filtered") + _READ, 0),
    "without any": (_ANY.format("", "c.id == lhs.key", "without"), 1),
    "two not any": (_ANY.format("", "c.id == lhs.key", "neither"), 0),
    "nested not any": (
        _ANY.format(
            "", "c.id == lhs.key and not any(d.xid == c.id for d in outer)", "outer"
        ),
        3,
    ),
    "nested not any beside a join": (
        _ANY.format(
            "", "c.id == lhs.key and not any(r.key == c.id for r in rhs)", "joined"
        ),
        1,
    ),
    "nested not in": (
        _ANY.format("", "c.id == lhs.key and c.xid not in both", "outer"),
        1,
    ),
    "nested not any over a join": (
        _ANY.format(
            "", "c.id == lhs.key and not any(d.xid == c.id for d in joined)", "both"
        ),
        0,
    ),
    "inner": (_LEFT.format("chained").replace("left", "inner") + _READ, 0),
    "no outer row": (_ANY.format("", "c.id == 1", "chained"), 0),
    "outer join alone": (_LEFT.format("outer") + _READ, 0),
    "inner join alone": (_LEFT.format("joined") + _READ, 0),
    "twice": (
        _LEFT.format("chained")
        + "    where any(e.id == lhs.id for e in chained)\n"
        + _READ,
        3,
    ),
    "two ordered lets": (
        _TOP.format("m", "chained")
        + _TOP.format("n", "chained")
        + "from lhs\n    where lhs.id in m\n    select id, last = lhs.id in n",
        3,
    ),
    "three ordered lets": (
        _TOP.format("m", "chained")
        + _TOP.format("n", "chained")
        + _TOP.format("o", "chained")
        + "from lhs\n    where lhs.id in m and lhs.id not in n\n"
        "    select id, last = lhs.id in o",
        4,
    ),
    "two ordered lets over an intersection": (
        _TOP.format("m", "shared")
        + _TOP.format("n", "shared")
        + "from lhs\n    where lhs.id in m\n    select id, last = lhs.id in n",
        "shared",
    ),
    "twice with a parameter": (
        _LEFT.format("stamped")
        + "    where any(e.id == lhs.id for e in stamped)\n"
        + _READ,
        3,
        "bind_safe_literals",
    ),
    # A FULL JOIN after a JOIN whose ON tests a parameter reads those rows twice.
    "full join with a parameter": (
        """from lhs
    let x = lhs
    left join x on lhs.id == x.key
    let r = rhs
    inner join r on lhs.id == r.id and r.key == 5
    let z = rhs
    full join z on z.id == lhs.key
    select a = lhs.id, b = x.id, c = z.id""",
        3,
        "bind_safe_literals",
    ),
    "three joins": (
        _LEFT.format("chained")
        + "    let d = chained\n    left join d on d.id == lhs.id\n"
        "    let e = chained\n    left join e on e.id == lhs.id\n" + _READ,
        4,
    ),
    "three joins of a subquery output": (
        _LEFT.format("asked") + "    let d = asked\n    left join d on d.id == lhs.id\n"
        "    let e = asked\n    left join e on e.id == lhs.id\n" + _READ,
        4,
    ),
    "three tests": (
        _ANY.format("", "c.id == lhs.key", "chained").replace(
            "\n    select",
            " or any(d.id == lhs.id for d in chained)"
            " or any(e.xid == lhs.id for e in chained)\n    select",
        ),
        4,
    ),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", _RERUN)
def test_mysql_computes_once_a_relation_that_it_would_run_again(
    tmp_path, target, shape
):
    """MySQL 8.4.12 and 8.4.13 can return wrong rows where they run the SQL of a relation with an
    outer JOIN or a `not any` filter beside another JOIN once per row of an outer JOIN, a
    test or a let that reads it: such a relation ends in a LIMIT that keeps every row, so
    MySQL computes it once, for any number of reads. MySQL's own INTERSECT is refused at its
    declaration where no JOIN reads it twice."""
    query, expected, *policy = _RERUN[shape]
    body = f"{_VALUES}{_CHAINED}query result:\n    {query}\n"
    doc = public(
        emit(tmp_path, target, body, policy=(policy or ["preserve_literals"])[0])
    )
    if target == "postgres" or isinstance(expected, int):
        assert doc["status"] == "VERIFIED", doc["blockers"]
        limits = expected if target == "mysql" else 0
        assert doc["sql"].count(" LIMIT 18446744073709551615") == limits
        named = doc["sql"].count("(SELECT * FROM ")
        assert named == (limits - 1 if limits > 1 else 0)
        return
    assert doc["status"] == "BLOCKED"
    (blocker,) = doc["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == (
        "PIE-B1003",
        "relation_read_limit_exceeded",
    )
    lines = probe.join_witness(target, body)["source"].splitlines()
    declared = lines.index(f"table {expected}:") + 1
    assert blocker["location"]["line"] == declared
    assert not any(blocker["related"])


_BESIDE = "c.id == lhs.key and not any(r.key == c.id for r in rhs)"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("query", "compared"),
    [
        pytest.param(
            _ANY.format("", f"{_BESIDE} and any(l.id == c.id for l in lhs)", "rhs"),
            1,
            id="any",
        ),
        pytest.param(
            _ANY.format(
                "not ",
                "c.id == lhs.key and c.key not in both and c.id in both",
                "rhs",
            ),
            1,
            id="in",
        ),
        pytest.param(
            _ANY.format(
                "", f"{_BESIDE} and any(l.id == c.id for l in lhs)", "rhs"
            ).replace(
                "    select id", "    let j = rhs\n    inner join j on j.id == lhs.id"
            )
            + "\n    select id = lhs.id",
            1,
            id="before a join",
        ),
        pytest.param(
            _LET.replace("from outer", "from rhs")
            .replace("outer.", "rhs.")
            .replace("xid", "id")
            .format("rhs.id not in both and rhs.key in both"),
            1,
            id="let",
        ),
        pytest.param(_ANY.format("", _BESIDE, "rhs"), 0, id="alone"),
        pytest.param(
            _ANY.format("", f"{_BESIDE} and c.key not in both", "rhs"),
            0,
            id="two not any",
        ),
        pytest.param(
            _ANY.format("", "c.id == lhs.id", "rhs"),
            0,
            id="any alone",
        ),
        pytest.param(
            "from lhs\n    where not any(r.key == lhs.id for r in rhs)"
            " and any(l.id == lhs.id for l in rhs)\n    select id",
            0,
            id="the statement's where",
        ),
    ],
)
def test_mysql_compares_a_not_any_beside_an_any_that_it_may_run_again(
    tmp_path, target, query, compared
):
    """MySQL 8.4.12 and 8.4.13 also return wrong rows where they run the antijoin of a `not any` beside
    the semijoin of an `any` once per outer row. No relation holds the JOINs of a test's own
    condition, or of a let's WHERE, so the `not any` compares with 0 there and is no JOIN."""
    doc = public(emit(tmp_path, target, f"{_CHAINED}query result:\n    {query}\n"))
    assert doc["status"] == "VERIFIED", (doc["blockers"], doc["diagnostics"])
    expected = compared if target == "mysql" else 0
    assert len(re.findall(r"\) <> 0\)", doc["sql"])) == expected
    assert " LIMIT 18446744073709551615" not in doc["sql"]


# A relation that MySQL stores over an outer JOIN, and conditions of its reader.
_OUTER = """from lhs
    let j = lhs
    inner join j on lhs.id == j.id
    let r = rhs
    {} join r on lhs.key == r.key
    """
_OUTPUTS = """select{}:
        a = lhs.id
        ja = j.key
        la = lhs.key
        rk = r.key
        ri = r.id
"""
_RANKED = "        n = rank() window(partition by {} order by lhs.id)"
_OVER_OUTER = {
    "grouped": _OUTER.format("left")
    + "group by lhs.id, j.key, lhs.key, r.key, r.id\n    "
    + _OUTPUTS.format("")
    + "        n = count()",
    "window": _OUTER.format("left")
    + _OUTPUTS.format("")
    + _RANKED.format("lhs.id, j.key, lhs.key, r.key, r.id"),
    "distinct": _OUTER.format("left") + _OUTPUTS.format(" distinct"),
    "right": _OUTER.format("right") + _OUTPUTS.format(" distinct"),
    "full": _OUTER.format("full") + _OUTPUTS.format(""),
    "inner": _OUTER.format("inner") + _OUTPUTS.format(" distinct"),
    "merged": _OUTER.format("left") + _OUTPUTS.format(""),
    "limited": _OUTER.format("left")
    + _OUTPUTS.format("")
    + "    order by lhs.id, r.id\n    limit 9",
    "partly": _OUTER.format("left") + _OUTPUTS.format("") + _RANKED.format("j.key"),
    "any": _OUTER.format("left")
    + _OUTPUTS.format("")
    + "        n = any(x.id == lhs.id for x in rhs)",
}
_OVER_OUTER["regrouped"] = (
    "from m\n    group by a, ja, la, rk, ri\n    select:\n        a\n        ja\n"
    f"        la\n        rk\n        ri\n        n = count()\ntable m:\n    {_OVER_OUTER['grouped']}"
)
_OVER_OUTER |= {
    operation: f"{operation}:\n        from m\n        from m\ntable m:\n    {_OVER_OUTER['merged']}"
    for operation in (
        "union all",
        "union distinct",
        "intersect all",
        "intersect distinct",
        "except distinct",
    )
}
# The `let` captures a column of the FULL JOIN, which its own LEFT JOIN writes as an IF.
_OVER_OUTER["captured"] = """let kept:
        capture r
        from rhs
        where rhs.id == r.id
        select:
            rk = r.key
            ri = rhs.id
    from lhs
    let r = rhs
    full join r on lhs.key == r.key
    let z = kept
    left join z on True
    select:
        a = lhs.id
        ja = lhs.key
        rk = z.rk
        ri = z.ri
"""
_OVER_OUTER["handed on"] = _OVER_OUTER["captured"].replace(
    "left join z on True", "inner join z on lhs.key == z.rk"
)
# The JOINs before the LATERAL table stand in a relation that ends in HAVING TRUE.
_OVER_OUTER["apart"] = """let low:
        capture j
        from rhs
        where rhs.id == j.id
        select v = rhs.key
        order by:
            rhs.id
        limit 1
    from lhs
    let r = rhs
    left join r on lhs.key == r.key
    let j = lhs
    inner join j on r.id == j.id
    let l = low
    left join l on True
    where j.key == r.key
    select:
        a = lhs.id
        v = l.v
"""
_TESTING = "from s\n    where {}\n    select a"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("stored", "query", "held"),
    [
        *(
            pytest.param(stored, _TESTING.format("ja == rk"), held, id=stored)
            for stored, held in {
                "grouped": "{} = COALESCE({})",
                "window": "{} = COALESCE({})",
                "distinct": "{} = COALESCE({})",
                "full": "{} = COALESCE({})",
                "right": "COALESCE({}) = {}",
                "any": "{} = COALESCE({})",
                "regrouped": "{} = COALESCE({})",
                "union all": "{} = COALESCE({})",
                "union distinct": "{} = COALESCE({})",
                "intersect all": None,
                "intersect distinct": None,
                "except distinct": None,
                "captured": None,
                "inner": None,
                "merged": None,
                "limited": None,
                "partly": None,
            }.items()
        ),
        *(
            pytest.param("full", _TESTING.format(test), held, id=test)
            for test, held in {
                "rk == ja": "COALESCE({}) = {}",
                "not ja != rk": "{} <> COALESCE({})",
                "ja in (rk)": "{} IN (COALESCE({}))",
                "not rk not in (ja)": "COALESCE({}) NOT IN ({})",
                "ja == rk or 1 == 2": "{} = COALESCE({})",
                "ja == +rk": "{} = COALESCE((+{}))",
                "ja != rk": None,
                "ja <= rk": None,
                "ja in (rk, 3)": None,
                "rk == 5 and ja == 5": None,
                "ja == rk + 0": None,
                "ja == la": None,
                "ri == rk": None,
                "(ja == rk) == True": None,
            }.items()
        ),
        pytest.param(
            "full",
            "from rhs\n    where any(z.ja == z.rk and z.a == rhs.id for z in s)\n    select id",
            "{} = COALESCE({})",
            id="in an any",
        ),
        pytest.param(
            "handed on",
            "from s\n    select a",
            "{} = COALESCE({})",
            id="in an on beside a captured column",
        ),
        pytest.param(
            "apart",
            "from s\n    select a",
            "{} = COALESCE({})",
            id="over joins kept apart from a lateral table",
        ),
        pytest.param(
            "full",
            "from w\n    select id, n\ntable w:\n    from rhs\n    select:\n        id\n"
            "        n = any(z.ja == z.rk and z.a == rhs.id for z in s)",
            "{} = COALESCE({})",
            id="in an any of an output",
        ),
        pytest.param(
            "full",
            "from rhs\n    let z = s\n"
            "    inner join z on z.a == rhs.id and z.ja == z.rk\n    select id = rhs.id",
            "{} = COALESCE({})",
            id="in an on",
        ),
    ],
)
def test_mysql_keeps_the_test_of_an_outer_join_beside_an_equality_that_it_pushes(
    tmp_path, target, stored, query, held
):
    """MySQL 8.4.12 pushes a condition into a relation that it stores once it has turned the outer
    JOINs there that it can into inner ones. An equality of a column of the NULL-extended side
    with another column then costs the JOIN its own test, so that column stands in a COALESCE."""
    body = f"table s:\n    {_OVER_OUTER[stored]}\nquery result:\n    {query}\n"
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED", (doc["blockers"], doc["diagnostics"])
    opened = [
        item for item in doc["ranges"] if item["role"] == "equality_coalesce_open"
    ]
    assert len(opened) == (target == "mysql" and held is not None)
    if opened:
        assert held is not None
        text = re.escape(held).replace(r"\{\}", r"`\w+`\.`\w+`")
        assert re.search(rf"\({text}\)", doc["sql"]), doc["sql"]
        for form in ("", "IFNULL("):
            forms = {"equality_coalesce_open": form}
            if not form:
                forms["equality_coalesce_close"] = ""
            with pytest.raises(ValueError):
                public(reformed(doc, forms))


_UNMATCHED_HEADER = """shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
relationship link(l: Row, r: Row):
    l.key == r.id
query result:
    from lhs
    let c = rhs
    right join c on link(lhs, c)
    let r = rhs
    {join}
{where}    group by lhs.id
    select:
        lid = lhs.id
        n = count(r.id)
"""


@pytest.mark.parametrize("target", ("postgres",))
@pytest.mark.parametrize(
    ("join", "where", "status"),
    (
        ("cross join r", "", "BLOCKED"),
        ("cross join r", "r.id is None", "VERIFIED"),
        ("cross join r", "lhs.id is not None or r.id is None", "VERIFIED"),
        ("cross join r", "c.id > 5 and c.id < 3", "VERIFIED"),
        ("inner join r on lhs.id == r.id or r.id is None", "", "VERIFIED"),
        ("cross join r", "c.id == 3", "VERIFIED"),
        ("cross join r", "c.id is not None", "BLOCKED"),
        ("cross join r", "c.key == 3", "BLOCKED"),
    ),
)
def test_a_value_that_excludes_unmatched_rows_emits_the_aggregate(
    tmp_path, target, join, where, status
):
    """D-11: an aggregate over a RIGHT JOIN's preserved rows emits VERIFIED
    SQL when that SQL never reads a row that matches no left row twice in a
    group: a never-None field tested `is None`, a vacuous `or` test or
    contradictory bounds (0.1.4 emitted these VERIFIED too), or a key of the
    preserved input held to one value, which leaves one such row. Without
    such a proof the CROSS JOIN repeats those rows in the NULL group and the
    relation stays BLOCKED."""

    source = _UNMATCHED_HEADER.format(
        target=target, join=join, where=f"    where {where}\n" if where else ""
    )
    item = probe.join_witness(target, {"main.pietto": source})
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    doc = public(outcome)
    assert doc["status"] == status
    if status == "VERIFIED":
        assert " RIGHT JOIN " in doc["sql"] and "COUNT(" in doc["sql"]


_PROVED_HEADER = """shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
"""


# The two-level route: `per_lhs` counts the rhs rows of each lhs row, grouped
# by the declared key of lhs, and `result` sums its rows, one per lhs row.
_TWO_LEVEL = """query per_lhs:
    from lhs
    let r = rhs
    left join r on r.key == lhs.id
    group by:
        lhs.id
        lhs.key
    select:
        id = lhs.id
        key = lhs.key
        n = count(r.id)
query result:
    from per_lhs
    group by key
    select:
        key
        ids = sum(id)
        n = sum(n)
"""


@pytest.mark.parametrize("target", TARGETS)
def test_the_two_level_route_counts_per_key_then_sums_on_postgresql_only(
    tmp_path, target
):
    """PostgreSQL emits the count per lhs key and the checked sums over its
    rows, VERIFIED; MySQL blocks each `sum` of Int (PIE-B1004): this route
    groups by a nullable key and sums a key column, no S03 form (D77.24)."""

    source = _PROVED_HEADER.format(target=target) + _TWO_LEVEL
    item = probe.join_witness(target, {"main.pietto": source})
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    doc = public(outcome)
    if target == "mysql":
        assert doc["status"] == "BLOCKED" and doc["diagnostics"] == []
        assert [
            (item["code"], item["subject"]["detail"], item["location"]["line"])
            for item in doc["blockers"]
        ] == [("PIE-B1004", "sum_range_proof_missing", line) for line in (23, 24)]
        # The checked form that each hint names emits over the counted rows.
        for item in doc["blockers"]:
            assert "Write `sum(qty)` as `sum(qty * 1)`, " in item["suggestion"]
        source = source.replace("sum(id)", "sum(id * 1)").replace("(n)", "(n * 1)")
        item = probe.join_witness(target, {"main.pietto": source})
        _, outcome = probe.compile_case(
            tmp_path / "way", item["source"], item["contract"], item["policy"]
        )
        assert public(outcome)["status"] == "VERIFIED", document(outcome)
        return
    assert doc["status"] == "VERIFIED", document(outcome)
    int8 = "pg_catalog.int8"
    assert doc["sql"] == (
        'WITH "p0" ("c0", "c1", "c2", "c3") AS (SELECT "m0"."order.id" AS "c0", '
        '"m0"."key value" AS "c1", "m1"."order.id" AS "c2", "m1"."key value" AS '
        '"c3" FROM "public"."phase66 lhs é" AS "m0" LEFT JOIN "public"."phase66 '
        'rhs é" AS "m1" ON ("m1"."key value" = "m0"."order.id")), "p1" ("c0", '
        '"c1", "c2") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", '
        'COUNT("t0"."c2") AS "c2" FROM "p0" AS "t0" GROUP BY "t0"."c0", '
        '"t0"."c1"), "p2" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", '
        '"t1"."c1" AS "c1", "t1"."c2" AS "c2" FROM "p1" AS "t1"), "p3" ("c0", '
        '"c1", "c2") AS (SELECT "s2"."c1" AS "c0", '
        f'CAST(SUM(CAST("s2"."c0" AS {int8})) AS {int8}) AS "c1", '
        f'CAST(SUM(CAST("s2"."c2" AS {int8})) AS {int8}) AS "c2" FROM "p2" AS '
        '"s2" GROUP BY "s2"."c1") SELECT "t3"."c0" AS "key", "t3"."c1" AS "ids", '
        '"t3"."c2" AS "n" FROM "p3" AS "t3"'
    )


# --------------------------------------------------------------------------
# Authored literals inside the ON condition, under both policies
# --------------------------------------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_a_preserved_on_literal_is_emitted_inline_with_no_argument(tmp_path, target):
    outcome = emit(
        tmp_path, target, kinds_body("inner", predicate="lhs.id == r.id and r.id > 7")
    )
    doc = public(outcome)
    assert doc["status"] == "VERIFIED"
    assert emission_parameters.decoded_arguments(doc) == ()
    assert doc["fixed_values"] == []


_HINT_FROM = "query result:\n    from lhs\n    let r = {}\n"
_HINT_ROWS = "    from lhs\n    let r = rhs\n    left join r on r.key == lhs.id\n"
_HINT_FILTER = (
    "query result:\n    from lhs\n    let r = rhs\n    let s = {}\n"
    "    where any(o.id == lhs.id and {} for o in s)\n"
    "    inner join r on lhs.id == r.id\n    select a = lhs.id\n"
)
_HINT_TAGS = (
    "table tags:\n    from rhs\n    group by id\n    select id, key = max(key)\n"
)
_HINT_WINDOW = (
    "    select:\n        a = lhs.id\n        n = lag(r.key) window(order by lhs.id)\n"
)
# A `let` that reads a row of `{0}`, and a query that keeps the rows of `joined` beside it.
_HINT_SEEN = (
    "    let seen:\n        capture {0}\n        from rhs\n"
    "        where key == {0}.id{1}\n        select id\n"
)
_HINT_NEAR = f"{_HINT_SEEN.format('lhs', '')}    from lhs\n    let o = seen\n"
_HINT_NEAR_JOIN = "    left join o on True\n"
_HINT_LISTED = (
    f"table listed:\n{_HINT_SEEN.format('lhs', '')}        order by id\n"
    "    from lhs\n    select id, key, ids = collect seen\n"
)
_HINT_SOME = "    where any(o.id == lhs.id for o in s)\n"
# A form at each place of a statement with a JOIN, beside what else a statement may hold there.
_JOINED_FORMS = {
    "on": (
        _HINT_FROM.format("rhs")
        + "    left join r on lhs.id == r.id and coalesce(r.key, 0) == 1\n"
        "    select a = lhs.id\n"
    ),
    "on, earlier rows": (
        f"query result:\n{_HINT_ROWS}".replace("rhs\n", "rhs\n    let s = rhs\n", 1)
        + "    left join s on s.id == coalesce(r.key, 7)\n"
        "    select a = lhs.id, b = s.id\n"
    ),
    "on, both sides": (
        _HINT_FROM.format("rhs")
        + "    left join r on lhs.id == r.id and (lhs.key if r.key > 1 else r.id) == 2\n"
        "    select a = lhs.id, b = r.key\n"
    ),
    "on, two JOINs": (
        _HINT_FROM.format("rhs")
        + "    let s = rhs\n    left join r on lhs.id == r.id and coalesce(r.key, 0) == 1\n"
        "    left join s on s.id == coalesce(lhs.key, 7)\n    select a = lhs.id, b = s.id\n"
    ),
    "filter": (_HINT_FILTER.format("rhs", "coalesce(o.key, 0) == 1")),
    "where": (
        f"query result:\n{_HINT_ROWS}    where coalesce(r.key, 0) == 1\n"
        "    select a = lhs.id\n"
    ),
    "let": (
        f"query result:\n{_HINT_ROWS}    let low = coalesce(r.key, 0)\n"
        "    where low > 1\n    select a = lhs.id\n"
    ),
    "where, None in a list": (
        f"query result:\n{_HINT_ROWS}    where lhs.key not in (1, None)\n"
        "    select a = lhs.id\n"
    ),
    "where, sum": (
        f"query result:\n{_HINT_ROWS}    where coalesce(r.key, 0) == 1\n"
        "    group by lhs.key\n    select k = lhs.key, n = sum(r.id)\n"
    ),
    "where, sum of a Float": (
        "table parts:\n    from rhs\n    select id, key, part = Float(id)\n"
        + _HINT_FROM.format("parts")
        + "    left join r on r.id == lhs.id\n    where coalesce(r.key, 0) == 1\n"
        "    group by lhs.key\n    select k = lhs.key, n = sum(r.part)\n"
    ),
    "aggregate": (
        f"table joined:\n{_HINT_ROWS}    select a = lhs.id, k = r.key\n"
        "query result:\n    from joined\n    group by a\n"
        "    select a, n = sum(1 for x in group if (x.k if x.a > 1 else 0) == 2)\n"
    ),
    "qualify": (
        f"query result:\n{_HINT_ROWS}{_HINT_WINDOW}    qualify coalesce(n, 0) == 1\n"
    ),
    "on, parameter": (
        _HINT_FROM.format("rhs").replace(":", "(low: Int):", 1)
        + "    left join r on lhs.id == r.id and coalesce(r.key, low) == 1\n"
        "    select a = lhs.id\n"
    ),
    "where, parameter": (
        f"query result(low: Int):\n{_HINT_ROWS}    where coalesce(r.key, low) == 1\n"
        "    select a = lhs.id\n"
    ),
    "on, parameter, any": (
        "query result(low: Int):\n    from lhs\n    let r = rhs\n    let s = rhs\n"
        "    left join r on lhs.id == r.id and coalesce(r.key, low) == 1\n"
        f"{_HINT_SOME}    select a = lhs.id\n"
    ),
    "where, parameter in on, any": (
        "query result(low: Int):\n    from lhs\n    let r = rhs\n    let s = rhs\n"
        "    left join r on lhs.id == r.id and r.key > low\n"
        f"{_HINT_SOME.rstrip()} and coalesce(r.key, 0) == 1\n    select a = lhs.id\n"
    ),
    "where, any over a parameter's JOIN": (
        "query result(low: Int):\n    from lhs\n    let r = rhs\n    let s = rhs\n"
        "    left join r on lhs.id == r.id and r.key > low\n"
        "    where any(o.id == r.key for o in s) and coalesce(r.key, 0) == 1\n"
        "    select a = lhs.id\n"
    ),
    "where, captured": (
        f"query result(low: Int):\n{_HINT_NEAR}{_HINT_NEAR_JOIN}"
        "    where coalesce(o.id, low) == 1\n    select a = lhs.id\n"
    ),
    "where, captured, no parameter": (
        f"query result:\n{_HINT_NEAR}{_HINT_NEAR_JOIN}"
        "    where coalesce(o.id, 0) == 1\n    select a = lhs.id\n"
    ),
    "let, captured, parameter in a JOIN": (
        f"query result(low: Int):\n{_HINT_NEAR}    let r = rhs\n"
        f"    left join r on r.id == lhs.key and r.key > low\n{_HINT_NEAR_JOIN}"
        "    let c = coalesce(o.id, 0)\n    where c == 1\n    select a = lhs.id, b = r.id\n"
    ),
    "on, captured": (
        f"query result(low: Int):\n{_HINT_NEAR}    let r = rhs\n{_HINT_NEAR_JOIN}"
        "    left join r on r.id == coalesce(o.id, low)\n    select a = lhs.id, b = r.id\n"
    ),
    "qualify, captured": (
        f"query result(low: Int):\n{_HINT_NEAR}{_HINT_NEAR_JOIN}"
        "    select:\n        a = lhs.id\n        n = lag(o.id) window(order by lhs.id)\n"
        "    qualify coalesce(n, low) == 1\n"
    ),
    "where, captured with the parameter": (
        "query result(low: Int):\n"
        + _HINT_SEEN.format("lhs", " and id > low")
        + _HINT_ROWS
        + "    where coalesce(r.key, 0) == 1 and exists seen\n    select a = lhs.id\n"
    ),
    "qualify, captured with the parameter": (
        "query result(low: Int):\n"
        + _HINT_SEEN.format("lhs", " and id > low")
        + _HINT_ROWS
        + f"    where exists seen\n{_HINT_WINDOW}"
        "    qualify n == 1 and coalesce(r.key, 0) == 1\n"
    ),
    "where, unnest": (
        f"{_HINT_LISTED}query result(low: Int):\n    from listed\n"
        f"    let o = unnest(listed.ids)\n{_HINT_NEAR_JOIN}"
        "    where coalesce(o.id, low) == 1\n    select a = listed.id\n"
    ),
    "where, nested field": (
        f"{_HINT_LISTED}query result(low: Int):\n"
        + _HINT_ROWS.replace("lhs", "listed")
        + "    where coalesce(r.key, low) == 1\n    select a = listed.id, ids = listed.ids\n"
    ),
    "where, collected": (
        "query result:\n"
        + _HINT_SEEN.format("lhs", "")
        + "        order by id\n"
        + _HINT_ROWS
        + "    where coalesce(r.key, 0) == 1\n    select a = lhs.id, ids = collect seen\n"
    ),
}
# A form in a FULL JOIN `on`, and the key that takes it.
_FULL_FORMS = {
    # No `let` block holds the `let` with `capture` lines, so its rows go first.
    "full on, captured": (
        (
            f"query result(low: Int):\n{_HINT_NEAR}    let r = rhs\n{_HINT_NEAR_JOIN}"
            "    full join r on lhs.id == r.id and coalesce(r.key, low) == 1\n"
            "    select a = o.id, b = r.key\n"
        ),
        (
            f"table first:\n{_HINT_NEAR}{_HINT_NEAR_JOIN}    select a = lhs.id, v = o.id\n"
            "query result(low: Int):\n    let keyed:\n        from rhs\n"
            "        select id, key, k = id if coalesce(key, low) == 1 else None\n"
            "    from first\n    let r = keyed\n    full join r on first.a == r.k\n"
            "    select a = first.v, b = r.key\n"
        ),
    ),
    "full on": (
        (
            _HINT_FROM.format("rhs")
            + "    full join r on lhs.id == r.id and coalesce(r.key, 0) == 1\n"
            "    select b = r.key\n"
        ),
        (
            "table keyed:\n    from rhs\n"
            "    select id, key, k = id if coalesce(key, 0) == 1 else None\n"
            + _HINT_FROM.format("keyed")
            + "    full join r on lhs.id == r.k\n    select b = r.key\n"
        ),
    ),
    "full on, aggregate": (
        (
            _HINT_TAGS
            + _HINT_FROM.format("tags")
            + "    full join r on lhs.id == r.id and r.key in (1, 2)\n"
            "    group by lhs.key\n    select k = lhs.key, n = count(lhs.id)\n"
        ),
        (
            _HINT_TAGS
            + "table keyed:\n    from tags\n    select id, k = id if key in (1, 2) else None\n"
            "table joined:\n    from lhs\n    let r = keyed\n"
            "    full join r on lhs.id == r.k\n    select k = lhs.key, id = lhs.id\n"
            "query result:\n    from joined\n    group by k\n    select k, n = count(id)\n"
        ),
    ),
}


@pytest.mark.parametrize("target", TARGETS)
def test_a_form_emits_at_every_place_of_a_join_statement(tmp_path, target):
    header = _PROVED_HEADER.format(target=target)

    def emitted(name, body):
        # The bind-safe witness declares the protocol that a header parameter needs.
        policy = "bind_safe_literals" if "(low: Int)" in body else "preserve_literals"
        source = {"main.pietto": header + body}
        return public(emit(tmp_path / name, target, source, policy=policy))

    for place, body in _JOINED_FORMS.items():
        # MySQL emits no `collect`.
        if target == "postgres" or "collect " not in body:
            assert emitted(place, body)["status"] == "VERIFIED", place
    for place, (refused, way) in _FULL_FORMS.items():
        (blocker,) = emitted(place, refused)["blockers"]
        hint = blocker["suggestion"]
        assert "Put a test over one side in the key" in hint, place
        assert (probe.BESIDE_BLOCKS in hint) == place.endswith("captured"), place
        outcome = emitted(f"{place}, way", way)
        assert outcome["status"] == "VERIFIED", (place, outcome["blockers"])


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "test",
    (
        "1 <= scalar one.h <= lhs.id",
        "scalar one.h in (1, 2)",
        "scalar one.h not in (1, 2)",
        "same_value(scalar one.h, lhs.key)",
        f"lhs.key in ({', '.join(map(str, range(100)))})",
    ),
    ids=("chain", "list", "not in", "same_value", "long list"),
)
def test_a_form_over_a_relation_read_emits_after_a_join(tmp_path, target, test):
    one = "    let one:\n        from rhs\n        select h = max(key)\n"
    one = one if "one." in test else ""
    source = _PROVED_HEADER.format(target=target) + (
        f"query result:\n{one}{_HINT_ROWS}    where {test}\n    select a = lhs.id\n"
    )
    doc = public(emit(tmp_path, target, {"main.pietto": source}))
    assert doc["status"] == "VERIFIED", doc


@pytest.mark.parametrize("target", TARGETS)
def test_an_inner_join_on_a_computed_test_proves_its_column(tmp_path, target):
    """No row of an INNER JOIN has `None` in a column that its `on` tests, whatever test
    or number an earlier query computes there."""
    tests = {
        "comparison": "key > 1",
        "and": "key > 1 and id < 5",
        "or": "key > 1 or key < 0",
        "chain": "1 <= key <= 3",
        "matches": 'matches(label, "a")',
        "conditional": "(key > 1) if id > 2 else (key < 0)",
    }
    numbers = {
        "sum": "key + 1",
        "product": "key * id",
        "negation": "-key",
        "conditional number": "key if id > 2 else -key",
    }
    for name, value in (tests | numbers).items():
        on = "r.ok" if name in tests else "lhs.id < r.ok"
        body = (
            f"table tested:\n    from rhs\n    select id, ok = {value}\n"
            "query result:\n    from lhs\n    let r = tested\n"
            f"    inner join r on lhs.id == r.id and {on}\n    select a = lhs.id, b = r.ok\n"
        )
        item = probe.labelled_join_witness(target, body)
        _, outcome = probe.compile_case(
            tmp_path / name, item["source"], item["contract"], item["policy"]
        )
        doc = public(outcome)
        assert doc["status"] == "VERIFIED", (name, doc["blockers"])
        assert doc["columns"][1]["nullable"] is False, name


@pytest.mark.parametrize(
    ("target", "case", "variant"),
    [
        ("postgres", "V_join_nullsafe", "inner_nulls"),
        ("mysql", "V_join_nullsafe", "inner_nulls"),
        ("mysql", "V_row_blocked", "float_arithmetic"),
    ],
)
def test_a_structure_limit_is_named_before_a_form_of_the_older_sql(
    tmp_path, target, case, variant
):
    """The older SQL of these statements is refused, but they are emitted, so a
    contract that allows fewer nodes is what the author must hear of."""
    item = probe.fixture(target, case, variant)

    def limited(name, **limits):
        contract = json.loads(item["contract"])
        contract["environment"].append(
            {"key": "resource_limits", "scope": "statement", "value": limits}
        )
        _, outcome = probe.compile_case(
            tmp_path / name, item["source"], json.dumps(contract), item["policy"]
        )
        doc = public(outcome)
        return doc["status"], [
            (b["code"], b["subject"]["detail"]) for b in doc.get("blockers", [])
        ]

    assert limited("wide", nodes=1000) == ("VERIFIED", [])
    refused = ("BLOCKED", [("PIE-B1007", "generated_structure_limit_exceeded")])
    assert limited("nodes", nodes=8) == refused


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("read", "nullable"),
    [
        ("    where exists near\n    select a = lhs.id, b = r.v\n", False),
        ("    cross join near\n    select a = lhs.id, b = near.mine\n", "unknown"),
        ("    left join near on True\n    select a = lhs.id, b = near.mine\n", True),
    ],
    ids=["exists", "cross", "left"],
)
def test_a_let_captures_a_computed_column_that_an_inner_join_proves(
    tmp_path, target, read, nullable
):
    """The JOIN proves `v` for the rows after it; the captured field keeps the
    nullability that its own relation gives it."""
    from pietto import execution

    for name, value, test in (
        ("sum", "key + 1", "r.v == lhs.id"),
        ("comparison", "key > 1", "r.v"),
        ("chain", "1 <= key <= 3", "r.v"),
        ("not", "not (key > 1)", "r.v"),
    ):
        body = (
            f"table computed:\n    from rhs\n    select id, v = {value}\n"
            "query result:\n    let near:\n        capture r\n        from rhs\n"
            "        where rhs.id == r.id and r.v is not None\n"
            "        select id, mine = r.v\n    from lhs\n    let r = computed\n"
            f"    inner join r on r.id == lhs.id and {test}\n{read}"
        )
        item = probe.join_witness(target, body)
        root = tmp_path / name
        _, outcome = probe.compile_case(
            root, item["source"], item["contract"], item["policy"]
        )
        doc = public(outcome)
        assert doc["status"] == "VERIFIED", (name, doc["blockers"])
        assert doc["columns"][1]["nullable"] == nullable, name
        query = execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=target,
            emission_contract="contract.json",
        )
        assert query.emission == outcome, name


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "read", ("exists seen", "not exists seen", "tested.id in seen")
)
def test_a_captured_computed_column_meets_an_inner_join_on_it(tmp_path, target, read):
    """The `on` proves the column non-null, and the `let` that captures it still reads one
    of unknown nullability."""
    for name, value, on in (
        ("sum", "key + 1", "rhs.key == tested.v"),
        ("test", "key > 1", "rhs.id == tested.id and tested.v"),
    ):
        inner = "rhs.key == tested.v" if name == "sum" else "tested.v"
        item = probe.labelled_join_witness(
            target,
            f"table tested:\n    from lhs\n    select id, v = {value}\n"
            "query result:\n    let seen:\n        capture tested\n        from rhs\n"
            f"        where {inner}\n        select id\n"
            f"    from tested\n    inner join rhs on {on}\n    where {read}\n"
            "    select a = tested.id, b = tested.v\n",
        )
        _, outcome = probe.compile_case(
            tmp_path / name, item["source"], item["contract"], item["policy"]
        )
        doc = public(outcome)
        assert doc["status"] == "VERIFIED", (name, doc["blockers"])
        assert doc["columns"][1]["nullable"] is False, name


_TYPED_FIELDS = (
    ("id", "Int", False),
    ("qty", "Int", True),
    ("fee", "Decimal(9, 2)", True),
    ("cost", "Decimal(12, 3)", True),
    ("day", "Date", False),
    ("due", "Date", True),
    ("stamp", "Timestamp", False),
)
_TYPED_HEADER = (
    "shape Row:\n"
    + "".join(
        f"    {name}: {kind}{' | None' if nullable else ''}\n"
        for name, kind, nullable in _TYPED_FIELDS
    )
    + "    row_key = unique(id)\n"
    + "".join(f'source {n}: Row = {{target}}.table("{n}")\n' for n in ("lhs", "rhs"))
)


def _typed(directory, target, body):
    """The document of ``body`` over sources with Decimals of two scales and Dates, and
    whether a single file emits the same source."""
    source = _TYPED_HEADER.format(target=target) + body
    sides = (("main.pietto", name, _TYPED_FIELDS) for name in ("lhs", "rhs"))
    contract = json.loads(packages.sources_contract(target, *sides))
    protocol = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}[target]
    contract["environment"].append(
        {"key": "parameter_protocol", "scope": "statement", "value": protocol}
    )
    _, outcome = probe.compile_case(
        directory, {"main.pietto": source}, json.dumps(contract)
    )
    return public(outcome), probe.file_emits(source, target)


@pytest.mark.parametrize(
    ("value", "is_filled"),
    [
        ("day if id > 1 else day", True),
        ("due if id > 1 else day", True),
        ("year(day if id > 1 else day)", True),
        ("stamp if id > 1 else stamp", True),
        ("date_of(stamp if id > 1 else stamp)", True),
        ('(day if id > 1 else day) > "2020-01-01"', True),
        ("fee if id > 1 else fee", False),
        ("fee * 2", False),
        ('due > "2020-01-01"', False),
        ("year(day)", False),
        ("date_of(stamp)", False),
    ],
)
def test_mysql_writes_a_conditional_of_dates_behind_an_outer_join(
    tmp_path, value, is_filled
):
    """Over columns that are never None, MySQL takes a CASE of dates for a value that is
    never NULL: `not (v > "2021-01-01")` kept the rows without a partner."""
    body = (
        f"table r:\n    from rhs\n    select id, v = {value}\nquery result:\n    from lhs\n"
        "    let k = r\n    left join k on k.id == lhs.qty\n    select a = lhs.id, b = k.v\n"
    )
    doc, _ = _typed(tmp_path, "mysql", body)
    assert doc["status"] == "VERIFIED", doc["blockers"]
    form = "IF(`m1`.`c0` IS NULL, NULL, `m1`.`c1`)"
    assert (form in doc["sql"]) is is_filled


def test_mysql_coalesces_no_side_of_an_equality_that_it_reads_through_a_cast(tmp_path):
    """The CAST of two Decimals leaves MySQL no equality of two columns to misread."""
    body = (
        "table s:\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n"
        "    select distinct a = lhs.id, fee = lhs.fee, cost = r.cost\n"
        "query result:\n    from s\n    where fee == cost\n    select a\n"
    )
    doc, _ = _typed(tmp_path, "mysql", body)
    assert doc["status"] == "VERIFIED", doc["blockers"]
    assert "COALESCE(" not in doc["sql"]
    assert re.search(r"\(CAST\(\S+ AS DECIMAL\(\d+,3\)\) = \S+\)", doc["sql"]), doc[
        "sql"
    ]


# Forms over types that no query of a project takes in them, and those that one takes.
_TYPED_FORMS = {
    "comparison": "lhs.fee < 1.5",
    "chain": "lhs.fee <= 1.5 <= r.cost",
    "same_value": "same_value(lhs.fee, 1.5)",
    "list with None": "lhs.fee in (1.5, None)",
}
_ADMITTED_FORMS = {
    "Decimals": "lhs.fee < r.cost",
    "chain of Decimals": "lhs.fee <= r.cost <= lhs.fee",
    "list of Decimals": "lhs.fee in (r.cost, r.cost)",
    "not in Decimals": "lhs.fee not in (r.cost, r.cost)",
    "same_value of Decimals": "same_value(lhs.fee, r.cost)",
    "list of Decimals with None": "lhs.fee in (r.cost, None)",
    "coalesce of Decimals": "coalesce(lhs.fee, r.cost) is None",
    "nullif of Decimals": "nullif(lhs.fee, r.cost) is None",
    "conditional of Decimals": "(lhs.fee if lhs.id > 1 else r.cost) is None",
    "list of Dates with None": "lhs.due in (r.day, None)",
    "coalesce of Dates": "coalesce(lhs.due, r.day) is None",
    "nullif of Dates": "nullif(lhs.due, r.day) is None",
    "conditional of Dates": "(lhs.due if lhs.id > 1 else r.day) is None",
    "Text of an Int": 'Text(lhs.qty) == "1"',
}


@pytest.mark.parametrize("target", TARGETS)
def test_a_form_over_types_that_no_project_takes_gets_the_single_file(tmp_path, target):
    """Beside a JOIN as in the query after it, which takes the forms over
    Dates, over Decimals of two scales and the `Text` of an Int."""
    rows = "    from lhs\n    let r = rhs\n    left join r on r.id == lhs.id{}\n"
    for name, test in (_TYPED_FORMS | _ADMITTED_FORMS).items():
        for place, body in (
            ("where", f"{rows.format('')}    where {test}\n"),
            ("on", rows.format(f" and {test}")),
        ):
            doc, one_file = _typed(
                tmp_path / f"{name} {place}",
                target,
                f"query result:\n{body}    select a = lhs.id\n",
            )
            status = "VERIFIED" if name in _ADMITTED_FORMS else "BLOCKED"
            assert (doc["status"], one_file) == (status, True), (name, place)
        reads = dict.fromkeys(re.findall(r"\b(lhs|r)\.(\w+)", test))
        columns = ", ".join(f"{side}_{field} = {side}.{field}" for side, field in reads)
        later = re.sub(r"\b(lhs|r)\.(\w+)", r"\1_\2", test)
        doc, one_file = _typed(
            tmp_path / f"{name} later",
            target,
            f"table joined:\n{rows.format('')}    select id = lhs.id, {columns}\n"
            f"query result:\n    from joined\n    where {later}\n    select id\n",
        )
        status = "VERIFIED" if name in _ADMITTED_FORMS else "BLOCKED"
        assert (doc["status"], one_file) == (status, True), name


@pytest.mark.parametrize("target", TARGETS)
def test_a_form_stands_beside_an_asof_join_and_a_header_parameter(tmp_path, target):
    doc, _ = _typed(
        tmp_path,
        target,
        "query result(low: Int):\n    from lhs\n    let r = rhs\n    let s = rhs\n"
        "    left join r on lhs.id == r.id and r.qty > low\n"
        "    asof left join s on lhs.id == s.id and lhs.day >= s.day\n"
        "    where coalesce(r.qty, 0) == 1\n    select a = lhs.id, b = s.day\n",
    )
    assert doc["status"] == "VERIFIED", (doc["blockers"], doc["diagnostics"])
    # An asof JOIN that matches the rows of the JOIN on the parameter stays with it in the block.
    doc, _ = _typed(
        tmp_path / "after the parameter",
        target,
        "query result(low: Int):\n    let ranked:\n        from lhs\n        let r = rhs\n"
        "        let s = rhs\n        left join r on lhs.id == r.id and r.qty > low\n"
        "        left join s on r.id == s.id and lhs.day >= s.day\n"
        "        select a = lhs.id, b = s.day, qty = r.qty\n        qualify row_number()"
        " window(partition by lhs.id order by s.day desc) == 1\n"
        "    from ranked\n    where coalesce(qty, 0) == 1\n    select a, b\n",
    )
    assert doc["status"] == "VERIFIED", (doc["blockers"], doc["diagnostics"])


# What a FULL JOIN `on` matches, and the key that takes a test over one side.
_FULL_FIELDS = {
    "postgres": (
        "two Int or two Float fields of its two sides",
        "the key of that side",
    ),
    "mysql": (
        "fields of its two sides that have one type and are no `TEXT` columns",
        "the key of that side",
    ),
}


@pytest.mark.parametrize("target", TARGETS)
def test_a_full_join_on_another_condition_emits_as_a_union(tmp_path, target):
    """The LEFT JOIN on the condition, then the rows of the joined side without a match."""
    fields, key, mysql = {
        "postgres": (*_FULL_FIELDS["postgres"], None),
        "mysql": (*_FULL_FIELDS["mysql"], "full_join_not_admitted"),
    }[target]
    tree = "full_join_condition_not_admitted"
    for name, (detail, on) in {
        "or": (tree, "{0}.id == {1}.id or {0}.key == {1}.key"),
        "less": (tree, "{0}.key < {1}.id"),
        "literal": (tree, "True"),
        "one input": ("full_join_equality_not_admitted", "{1}.id == {1}.key"),
        "form": (tree, "{0}.id == {1}.id and {1}.key in (1, 2)"),
    }.items():

        def emitted(case, body):
            source = {"main.pietto": _PROVED_HEADER.format(target=target) + body}
            return public(emit(tmp_path / name / case, target, source))

        blockers = emitted(
            "refused",
            _HINT_FROM.format("rhs")
            + f"    full join r on {on.format('lhs', 'r')}\n"
            + "    select a = lhs.id, b = r.key\n",
        )["blockers"]
        assert blockers[-1]["subject"]["detail"] == (mysql or detail)
        assert {blocker["suggestion"] for blocker in blockers} == {
            f"A FULL JOIN `on` takes only `==` and `same_value`, joined by `and`, between {fields}. Put a"
            f" test over one side in {key}, in an earlier query that the JOIN reads, such as"
            " `k = id if region == 3 else None`. Write any other FULL JOIN as a `union all`"
            " of a `left join` on its condition and of the rows of `r` without a match;"
            " docs/project-package.md#a-full-join-as-a-union-all shows it."
        }
        way = emitted(
            "way",
            "table matched:\n    from lhs\n    let r = rhs\n"
            f"    left join r on {on.format('lhs', 'r')}\n    select a = lhs.id, b = r.key\n"
            "table unmatched:\n    from rhs\n    let l = lhs\n"
            f"    left join l on {on.format('l', 'rhs')}\n    where l.id is None\n"
            "    select a = l.id, b = rhs.key\n"
            "query result:\n    union all matched, unmatched\n",
        )
        assert way["status"] == "VERIFIED", (name, way["blockers"])


@pytest.mark.parametrize("target", TARGETS)
def test_a_full_join_reads_a_key_on_a_parameter_from_a_block_of_joined_rows(
    tmp_path, target
):
    """The advice of the refused condition: a let computes the key, and a MySQL FULL JOIN
    reads that block twice by its name."""

    def emitted(name, body):
        source = {"main.pietto": _PROVED_HEADER.format(target=target) + body}
        # The bind-safe witness declares the protocol that a header parameter needs.
        return public(
            emit(tmp_path / name, target, source, policy="bind_safe_literals")
        )

    query = "query result(low: Int):\n"
    joins = (
        "    from lhs\n    let r = rhs\n    let s = rhs\n"
        "    left join r on lhs.id == r.key\n    inner join s on lhs.key == s.id\n"
    )
    (blocker,) = emitted(
        "refused",
        f"{query}{joins}    let t = rhs\n    full join t on lhs.id == t.id and lhs.key > low\n"
        "    select a = lhs.id, b = t.id\n",
    )["blockers"]
    assert "such as `k = id if region == 3 else None`" in blocker["suggestion"]
    block = (
        f"{query}    let keyed:\n"
        + "".join(f"    {line}\n" for line in joins.splitlines())
        + "        select a = lhs.id, k = lhs.id if lhs.key > low else None\n"
    )
    full = (
        "    from {0}\n    let t = rhs\n    full join t on {0}.k == t.id\n"
        "    select a = {0}.a, b = t.id\n"
    )
    one = emitted("one block", block + full.format("keyed"))
    assert one["status"] == "VERIFIED", one["blockers"]


def test_a_mysql_full_join_on_a_text_column_emits_as_a_union(tmp_path):
    """A `TEXT` column is no key of a FULL JOIN (docs/project-package.md, Text storages)."""

    def emitted(name, body, entry="table result:", **storage):
        fields = (("id", "Int", False), ("code", "Text", False))
        column = {"code": probe.text_column(**storage)}
        directory = tmp_path / name
        _, data = probe.temporal_case(
            directory, "mysql", body, fields=fields, representations=column, entry=entry
        )
        return json.loads(data)

    text = {"kind": "my_text", "length": 65535}
    full = (
        "    from rows\n    let r = rows\n    full join r on rows.code == r.code\n"
        "    select a = rows.id, b = r.id\n"
    )
    assert emitted("varchar", full, kind="my_varchar", length=8)["status"] == "VERIFIED"
    (blocker,) = emitted("text", full, **text)["blockers"]
    assert blocker["subject"]["detail"] == "full_join_not_admitted"
    fields, key = _FULL_FIELDS["mysql"]
    assert blocker["suggestion"].startswith(
        f"A FULL JOIN `on` takes only `==` and `same_value`, joined by `and`, between {fields}. "
        f"Put a test over one side in {key}, "
    )
    left = "    from rows\n    let r = rows\n    left join r on rows.code == r.code\n"
    union = (
        f"{left}    select a = rows.id, b = r.id\n"
        f"table unmatched:\n{left}    where r.id is None\n    select a = r.id, b = rows.id\n"
        "query result:\n    union all matched, unmatched\n"
    )
    outcome = emitted("union", union, "table matched:", **text)
    assert outcome["status"] == "VERIFIED", outcome["blockers"]


@pytest.mark.parametrize("target", TARGETS)
def test_a_full_join_on_two_types_emits_from_a_single_file(tmp_path, target):
    """A single file takes a FULL JOIN on Int fields of its two sides alone, so the test
    goes into the key of its side, or with both sides into the pairs of their keys. A project
    compares two Decimals, and a Decimal with an Int, so it writes such a FULL JOIN as a
    union."""
    fields, key = _FULL_FIELDS[target]
    project = {"postgres": "project", "mysql": "MySQL project"}[target]
    hint = (
        f"A FULL JOIN `on` takes only `==` and `same_value`, joined by `and`, between {fields}. Put a"
        f" test over one side in {key}, in an earlier query that the JOIN reads, such as"
        " `k = id if region == 3 else None`. "
    )
    typed = (
        f"No {project} compares these types: in place of a literal beside a Date or Decimal"
        " field, read a header parameter of the field's type in the key, in a `let` block;"
        f" otherwise, {probe.SINGLE_FILE};"
        " docs/project-package.md#a-full-join-as-a-union-all shows its FULL JOIN."
    )
    union = (
        "Write any other FULL JOIN as a `union all` of a `left join` on its condition and of the"
        " rows of `r` without a match; docs/project-package.md#a-full-join-as-a-union-all shows it."
    )
    keyed = "{}select id, k = id if {} else None\n"
    matched = "    from keyed\n    let r = rhs\n    full join r on keyed.k == r.id\n"
    matched += "    select a = keyed.id, b = r.id\n"
    pairs = (
        "table pairs:\n    from lhs\n    let r = rhs\n"
        "    inner join r on lhs.id == r.id and {}\n    select a = lhs.id, b = r.id\n"
        "query result:\n    from lhs\n    let p = pairs\n    let r = rhs\n"
        "    left join p on p.a == lhs.id\n    full join r on p.b == r.id\n"
        "    select a = lhs.id, b = r.id\n"
    )
    for name, test, rest, way in (
        (
            "literal",
            "lhs.fee > 1.5",
            typed,
            f"table keyed:\n    from lhs\n{keyed.format('    ', 'fee > 1.5')}"
            f"query result:\n{matched}",
        ),
        ("two scales", "lhs.fee == r.cost", union, pairs.format("lhs.fee == r.cost")),
        ("two types", "lhs.qty == r.fee", union, pairs.format("lhs.qty == r.fee")),
        (
            "chain",
            "r.fee <= lhs.cost <= 9",
            union,
            pairs.format("r.fee <= lhs.cost <= 9"),
        ),
    ):
        refused = (
            f"    full join r on lhs.id == r.id and {test}\n    select a = lhs.id\n"
        )
        doc, one_file = _typed(
            tmp_path / name, target, _HINT_FROM.format("rhs") + refused
        )
        assert {blocker["suggestion"] for blocker in doc["blockers"]} == {
            hint + rest
        }, name
        assert not one_file, name
        assert _typed(tmp_path / f"{name} way", target, way)[1], name
    if target == "postgres":
        body = keyed.format("        ", "fee > low")
        doc, _ = _typed(
            tmp_path / "parameter",
            target,
            "query result(low: Decimal(9, 2)):\n    let keyed:\n        from lhs\n"
            f"{body}{matched}",
        )
        assert doc["status"] == "VERIFIED", doc["blockers"]


# An enum or shape field is outside the initial representation domain of
# project SQL emission, so a source declaring one is BLOCKED whether or not a
# JOIN reads it, whether or not the field's type admits None.
ENUM_TEXT_DOMAIN = {
    "postgres": ({"kind": "pg_text"}, "UTF8", "C"),
    "mysql": ({"kind": "my_varchar", "length": 64}, "utf8mb4", "utf8mb4_0900_bin"),
}
ENUM_STATUS = ("enum Status:\n    active\n    closed\n", "Status")
SHAPE_PAYLOAD = ("shape Payload:\n    a: Int\n", "Payload")


def enum_field_document(directory, target, body, modifier, declared=ENUM_STATUS):
    item = probe.join_witness(target, body)
    declaration, type_name = declared
    source = declaration + item["source"].replace(
        "    key: Int | None\n",
        f"    key: Int | None\n    state: {type_name}{modifier}\n",
    )
    assert f"    state: {type_name}{modifier}\n" in source
    storage, encoding, collation = ENUM_TEXT_DOMAIN[target]
    contract = json.loads(item["contract"])
    for declared in contract["sources"]:
        declared["fields"].append(
            {
                "ordinal": 2,
                "name": "state",
                "column": "state",
                "representation": {
                    "storage": storage,
                    "nullable": modifier == " | None",
                    "domain": {
                        "kind": "text",
                        "max_characters": 64,
                        "encoding": encoding,
                        "collation": collation,
                        "padding": "NO PAD",
                    },
                },
            }
        )
    _, outcome = probe.compile_case(
        directory, source, probe.encoded(contract).decode(), item["policy"]
    )
    return document(outcome)


def state_field(line, type_name, modifier):
    """The authored span of the declared `state` field."""
    end = 5 + len(f"state: {type_name}{modifier}")
    return {"path": "main.pietto", "line": line, "column": 5} | {
        "end_line": line,
        "end_column": end,
    }


@pytest.mark.parametrize("target", TARGETS)
def test_a_window_value_of_a_shape_field_blocks_as_any_window_of_its_source(
    tmp_path, target
):
    """`lag` and `first_value` of a shape field, and a later relation's
    `first_value` of that column, are typed as the shape and blocked as a
    window over the source that reads no shape field is: by the stage input
    and the shape field's source port. Before, `check --project` refused each
    shape window with PIE-S2104 `value type must be concrete`."""
    window = "window(order by id)\n"
    field = state_field(6, "Payload", "")
    blocked = [
        (
            "PIE-B1001",
            {
                "detail": "internal_stage_input_not_bound",
                "reference": {"kind": "stage_port", "position": 2},
            },
            None,
        ),
        (
            "PIE-B1003",
            {
                "detail": "field_storage_not_admitted",
                "reference": {"kind": "source_port", "position": 2},
            },
            field,
        ),
    ]
    for name, body in (
        ("integer", f"        p = lag(id) {window}"),
        ("shape", f"        p = lag(state) {window}"),
        ("first", f"        p = first_value(state) {window}"),
        (
            "later",
            f"        p = lag(state) {window}query result:\n    from navigated\n"
            f"    select:\n        id\n        f = first_value(p) {window}",
        ),
    ):
        relation = "table navigated" if name == "later" else "query result"
        published = enum_field_document(
            tmp_path / name,
            target,
            f"{relation}:\n    from lhs\n    select:\n        id\n{body}",
            "",
            SHAPE_PAYLOAD,
        )
        assert (published["status"], published["diagnostics"]) == ("BLOCKED", [])
        assert [
            (b["code"], b["subject"], b["location"]) for b in published["blockers"]
        ] == blocked


@pytest.mark.parametrize("target", TARGETS)
def test_a_window_of_a_join_relation_computed_column_emits(tmp_path, target):
    """A later relation's `last_value` and `lag` of a JOIN relation's computed
    columns, `v = r.id + 1` and `w = k + 1` with `k = r.id`, emit verified
    SQL. Before, `check --project` refused both windows with
    PIE-S2104 `value type must be concrete`."""
    window = "window(order by id)\n"
    item = probe.join_witness(
        target,
        "table joined:\n    from lhs\n    let r = rhs\n"
        "    inner join r on lhs.key == r.key\n    let k = r.id\n    select:\n"
        "        id = lhs.id\n        v = r.id + 1\n        w = k + 1\n"
        "query result:\n    from joined\n    select:\n        id\n"
        f"        last = last_value(v) {window}"
        f"        previous = lag(w) {window}",
    )
    contract = json.loads(item["contract"])
    for declared in contract["sources"]:
        for field in declared["fields"]:
            # A 32-bit carrier proves `+ 1` inside the 64-bit result.
            field["representation"]["storage"] = {
                "kind": "pg_int4" if target == "postgres" else "my_int"
            }
            field["representation"]["domain"] = {
                "kind": "int_range",
                "min": "-1000",
                "max": "1000",
            }
    _, outcome = probe.compile_case(
        tmp_path, item["source"], probe.encoded(contract).decode(), item["policy"]
    )
    published = public(outcome)

    assert published["status"] == "VERIFIED"
    if target == "mysql":
        # MySQL types the value of a computed Int, so each result stays one.
        assert [
            c["representation"]["storage"]["kind"] for c in published["columns"]
        ] == ["my_int", "my_signed_int", "my_signed_int"]
        assert "LAST_VALUE(`s2`.`c1`) OVER (" in published["sql"]
    else:
        assert published["sql"] == (
            'WITH "p0" ("c0", "c1", "c2", "c3") AS (SELECT "m0"."order.id" AS "c0", '
            '"m0"."key value" AS "c1", "m1"."order.id" AS "c2", "m1"."key value" AS '
            '"c3" FROM "public"."phase66 lhs é" AS "m0" INNER JOIN "public"."phase66 '
            'rhs é" AS "m1" ON ("m0"."key value" = "m1"."key value")), "p1" ("c0", '
            '"c1", "c2", "c3", "c4") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", '
            '"t0"."c2" AS "c2", "t0"."c3" AS "c3", "t0"."c2" AS "c4" FROM "p0" AS '
            '"t0"), "p2" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", ("t1"."c2" '
            '+ CAST(1 AS pg_catalog.int8)) AS "c1", ("t1"."c4" + CAST(1 AS '
            'pg_catalog.int8)) AS "c2" FROM "p1" AS "t1"), "p3" ("c0", "c1", "c2", '
            '"c3", "c4") AS (SELECT "s2"."c0" AS "c0", "s2"."c1" AS "c1", "s2"."c2" AS '
            '"c2", LAST_VALUE("s2"."c1") OVER (ORDER BY "s2"."c0" ASC RANGE BETWEEN '
            'UNBOUNDED PRECEDING AND CURRENT ROW) AS "c3", LAG("s2"."c2") OVER (ORDER '
            'BY "s2"."c0" ASC) AS "c4" FROM "p2" AS "s2") SELECT "t3"."c0" AS "id", '
            '"t3"."c3" AS "last", "t3"."c4" AS "previous" FROM "p3" AS "t3"'
        )
    assert [
        (column["label"], column["logical_type"]["name"], column["nullable"])
        for column in published["columns"]
    ] == [("id", "Int", False), ("last", "Int", True), ("previous", "Int", True)]


_LEFT = (
    "query result:\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id"
)
_ROWS = _LEFT.replace("query result", "table joined") + (
    "\n    select:\n        a = lhs.id\n        b = r.key\n"
)
_ITEM = "\n    select:\n        a = lhs.id\n"


_FULL = _LEFT.replace("left join", "full join")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "body",
    [
        f"{_FULL}\n    let q = rhs\n    left join q on q.key in (1, 2){_ITEM}",
        _FULL.replace(
            "    full", "    where any(e.key in (1, 2) for e in rhs)\n    full"
        )
        + _ITEM,
        f"{_FULL}\n    where r.key in (1, 2){_ITEM}",
    ],
    ids=["left", "any", "where"],
)
def test_a_form_stands_beside_a_full_join_but_not_in_its_on(tmp_path, target, body):
    assert public(emit(tmp_path, target, body))["status"] == "VERIFIED"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "test",
    [
        "1 <= n <= 3",
        "n in (1, 2)",
        "abs(n) == 1",
        "(1 if n > 1 else 2) == 1",
        'Text(n) == "1"',
    ],
    ids=["chain", "list", "call", "conditional", "cast"],
)
def test_check_refuses_each_such_form_in_a_having(tmp_path, target, test):
    """So `group_test_not_admitted` names no `having` of a current query. Of the chains
    only the inclusive one is such a form: the case `having` below has a strict one."""
    body = (
        f"{_LEFT}\n    group by lhs.id\n    select:\n        a = lhs.id\n"
        f"        n = count()\n    having {test}\n"
    )
    outcome = public(emit(tmp_path, target, body))
    assert outcome["status"] == "BLOCKED" and not outcome["blockers"]
    assert {item["code"] for item in outcome["diagnostics"]} == {"PIE-S2327"}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "body",
    [
        f"{_LEFT}{_ITEM}        c = lhs.id in (1, 2)\n        d = abs(r.key)\n",
        # The way past a form in an aggregate: a SELECT item, no `let`, of the JOIN query.
        f"{_ROWS}        hi = r.key in (1, 2)\nquery result:\n    from joined\n"
        "    group by a\n    select:\n        a\n"
        "        n = sum(1 for x in group if x.hi)\n",
        f"{_LEFT}\n    group by lhs.id\n    select:\n        a = lhs.id\n"
        "        n = count()\n    having 1 < n < 3\n",
    ],
    ids=["select", "aggregated", "having"],
)
def test_a_join_statement_takes_a_form_in_a_select_item_and_a_chain_in_having(
    tmp_path, target, body
):
    assert public(emit(tmp_path, target, body))["status"] == "VERIFIED"


# A call, a list, a chain and a conditional, each over both inputs.
_FORMS = (
    "(coalesce({l}, 0) == coalesce({r}, 0) or {l} in (1, {r}) or 1 <= {l} <= {r}"
    " or (1 if {r} is None else {l}) == 2)"
)
_BOTH = _FORMS.format(l="lhs.key", r="r.key")
_READ = _FORMS.format(l="k", r="r_k")
_NUMBER = "    select:\n        {}\n        n = row_number() window(order by {})\n"
_PAIRS = """table pairs:
    from lhs
    let r = rhs
    left join r on lhs.id == r.id
    select id = lhs.id, k = lhs.key, r_k = r.key

"""
_SITES = {
    "on": f"left join r on lhs.id == r.id and {_BOTH}\n    select a = lhs.id",
    "where": f"left join r on lhs.id == r.id\n    where {_BOTH}\n    select a = lhs.id",
    "let": f"left join r on lhs.id == r.id\n    let near = {_BOTH}\n"
    "    where near is None or near\n    select a = lhs.id, near",
    "qualify": "left join r on lhs.id == r.id\n"
    + _NUMBER.format("a = lhs.id", "lhs.id, r.id")
    + f"    qualify n < 3 and {_BOTH}",
    "qualify's let": f"left join r on lhs.id == r.id\n    let near = {_BOTH}\n"
    + _NUMBER.format("a = lhs.id", "lhs.id, r.id")
    + "    qualify n < 3 and near",
    "reader's qualify": _NUMBER.format("id", "id").lstrip()
    + f"    qualify n < 3 or {_READ}",
    "group test": "group by k\n    select k, c = sum(1 for o in group if "
    + _FORMS.format(l="o.k", r="o.r_k")
    + ")",
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("site", "policy"),
    [
        *((site, "preserve_literals") for site in _SITES),
        # A bind-safe statement keeps the literals of a `qualify` or a group test.
        *((site, "bind_safe_literals") for site in ("on", "where", "let")),
    ],
)
def test_a_scalar_form_stands_wherever_a_join_query_has_a_condition(
    tmp_path, target, site, policy
):
    """As in a query without a JOIN: in its `on`, `where`, `let` and `qualify`, and in
    the `qualify` and the group tests of a query that reads its rows."""
    over = site in ("reader's qualify", "group test")
    head = _PAIRS + "query result:\n    from pairs\n    "
    body = (head if over else "query result:\n    from lhs\n    let r = rhs\n    ") + (
        _SITES[site] + "\n"
    )
    doc = public(emit(tmp_path, target, body, policy=policy))
    assert doc["status"] == "VERIFIED", doc
    # The forms stand after the LEFT JOIN, those of its condition right behind it.
    before, after = doc["sql"].split(NATIVE["left"])
    assert "COALESCE(" not in before and " BETWEEN " not in before
    assert " BETWEEN " in after and after.count("COALESCE(") % 2 == 0
    bound = policy == "bind_safe_literals"
    assert len(replayed(tmp_path, target, policy).slots) == len(doc["fixed_values"])
    assert bool(doc["fixed_values"]) == bound


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("let", "test"),
    [("1", "near == n"), ("any(o.id == lhs.id for o in rhs)", "near and n == 1")],
)
def test_a_qualify_beside_a_join_reads_a_let_that_no_field_gives(
    tmp_path, target, let, test
):
    body = (
        f"{_LEFT}\n    let near = {let}\n"
        + _NUMBER.format("a = lhs.id", "lhs.id, r.id")
        + f"    qualify {test}\n"
    )
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED", doc


def replayed(directory, target, policy):
    """The compiled statement after a bundle is exported and loaded again."""
    from pietto import execution

    query = execution.compile_query(
        directory,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy="preserve" if policy == "preserve_literals" else "bind-safe",
    )
    bundle = execution.export_bundle(query)
    return execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )


def null_safe(target, left, right, stand_in="0"):
    """`same_value` of two inputs' values as a JOIN's own condition."""
    if target == "mysql":
        return f"({left} <=> {right})"
    keys = f"COALESCE({left}, {stand_in}) = COALESCE({right}, {stand_in})"
    return f"(({left} IS NULL) = ({right} IS NULL) AND {keys})"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("kind", KINDS[1:])
def test_same_value_joins_on_two_null_keys(tmp_path, target, kind):
    """PostgreSQL joins by hash or merge on `=` alone, and by FULL JOIN on nothing else, so
    a `same_value` between the inputs is written by `=`; a membership test keeps its own."""
    select = "        a = lhs.id\n"
    body = kinds_body(kind, predicate="same_value(lhs.key, r.key)", select=select)
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED", doc
    sql = doc["sql"].replace("`", '"')
    left, right = ('"m0"."key value"', '"m1"."key value"')
    if kind in MEMBERSHIP and target == "postgres":
        assert f"({left} IS NOT DISTINCT FROM {right})" in sql
    else:
        assert null_safe(target, left, right) in sql
    if (kind, target) == ("full", "mysql"):
        # A pair can leave each key NULL: the orphans are the rows without the left row
        # that a generated value stands beside.
        assert sql.count(' CROSS JOIN (SELECT 1 AS "c0") AS "m" RIGHT JOIN ') == 1
        assert sql.count(' WHERE "m"."c0" IS NULL') == 1


@pytest.mark.parametrize("kind", KINDS[1:])
@pytest.mark.parametrize(
    ("beside", "coalesced"),
    [
        ("lhs.key == r.key", True),
        ("not r.key != lhs.key", True),
        ("(lhs.key == r.key or lhs.id < r.id)", True),
        ("+lhs.key == r.key", True),
        ("lhs.key == r.id", True),
        ("lhs.id == r.id", False),
        ("lhs.key <= r.key", False),
    ],
)
def test_mysql_keeps_an_equality_beside_a_null_safe_test_of_its_columns(
    tmp_path, kind, beside, coalesced
):
    """MySQL 8.4 drops `a = b` where an index lookup by `a <=> b` serves a table, and then
    keeps two NULLs: no lookup by a column itself is left to it."""
    predicate = f"same_value(lhs.key, r.key) and {beside}"
    select = "        a = lhs.id\n"
    body = kinds_body(kind, predicate=predicate, select=select)
    doc = public(emit(tmp_path, "mysql", body))
    full = {"lhs.key == r.key", "lhs.key == r.id", "lhs.id == r.id"}
    if kind == "full" and beside not in full:
        assert doc["status"] == "BLOCKED"
        return
    assert doc["status"] == "VERIFIED", doc
    left, right = "`m0`.`key value`", "`m1`.`key value`"
    apart = f"(COALESCE({left}) <=> {right} AND {left} <=> COALESCE({right}))"
    assert (apart in doc["sql"]) == coalesced
    assert (f"({left} <=> {right})" in doc["sql"]) != coalesced


_EQUAL = "    inner join r on lhs.key == r.key\n"
_SHOWN = "    select:\n        a = lhs.id\n"


@pytest.mark.parametrize("mode", ["project", "single file"])
@pytest.mark.parametrize(
    "clauses",
    [
        _EQUAL + "    where same_value(lhs.key, r.key)\n" + _SHOWN,
        _EQUAL + "    let same = same_value(r.key, lhs.key)\n    where same\n" + _SHOWN,
        _EQUAL
        + "    let j = rhs\n    left join j on j.id < 9 and same_value(lhs.key, r.key)\n"
        + _SHOWN,
        _EQUAL + "    where any(same_value(z.key, lhs.key) for z in rhs)\n" + _SHOWN,
        _EQUAL + "    select:\n        a = same_value(lhs.key, r.key)\n",
        "    inner join r on not lhs.key != r.id\n"
        "    where same_value(lhs.key, r.id)\n" + _SHOWN,
        "    left join r on same_value(+lhs.key, r.key) and lhs.key == r.key\n"
        + _SHOWN,
        "    left join r on same_value(lhs.key, r.key)\n    where +(+r.key) == lhs.key\n"
        + _SHOWN,
        "    left join r on same_value(lhs.id, r.key) and r.key == lhs.id\n" + _SHOWN,
        "    left join r on same_value(r.id, lhs.key) and lhs.key in (+r.id, 7)\n"
        + _SHOWN,
    ],
)
def test_mysql_keeps_an_equality_beside_each_null_safe_test_of_the_statement(
    tmp_path, capsys, clauses, mode
):
    """The fields of the null-safe test may be typed as never None only by the equality that
    MySQL would drop, one of them may never be, and MySQL leaves out a unary plus."""
    body = f"query result:\n    from lhs\n    let r = rhs\n{clauses}"
    if mode == "project":
        doc = public(emit(tmp_path, "mysql", body))
        assert doc["status"] == "VERIFIED", doc
        sql = doc["sql"]
    else:
        path = tmp_path / "main.pietto"
        path.write_text(probe.join_witness("mysql", body)["source"], encoding="utf-8")
        assert cli.main(["emit-sql", str(path), "--dialect", "mysql"]) == 0
        sql = capsys.readouterr().out
    assert sql.count(" <=> ") == 2 * sql.count(" <=> COALESCE(") > 0


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("clauses", "zeroed"),
    [
        ("    left join r on same_value(lhs.label, r.label)\n", False),
        (
            "    inner join r on same_value(coalesce(lhs.label, 0.5), r.label)"
            " and lhs.id == r.id\n",
            False,
        ),
        ("    full join r on same_value(lhs.label, r.label)\n", False),
        (
            "    left join r on lhs.id == r.id\n    let j = rhs\n"
            "    left join j on same_value(r.label, j.label)\n",
            False,
        ),
        (
            "    left join r on lhs.id == r.id"
            " and any(same_value(z.label, lhs.label) for z in rhs)\n",
            True,
        ),
        (
            "    left join r on lhs.id == r.id"
            " and not any(same_value(r.label, lhs.label) and z.id == 1 for z in rhs)\n",
            True,
        ),
    ],
)
def test_a_null_safe_test_of_floats_takes_a_zero_where_mysql_may_store_its_rows(
    tmp_path, target, clauses, zeroed
):
    """A table that MySQL keeps in memory tells -0.0 from 0.0: a semijoin is one, and the
    tables of a JOIN are not."""
    body = f"query result:\n    from lhs\n    let r = rhs\n{clauses}{_SHOWN}"
    item = probe.labelled_join_witness(target, body)
    source = json.dumps(item["source"]).replace("label: Text", "label: Float")
    contract = json.loads(item["contract"])
    for described in contract["sources"]:
        described["fields"][2]["representation"] = {
            "storage": {"kind": probe.FLOAT_STORAGE[target]},
            "domain": {"kind": "finite_float", "format": "binary64"},
            "nullable": True,
        }
    _, outcome = probe.compile_case(
        tmp_path, json.loads(source), json.dumps(contract), item["policy"]
    )
    doc = public(outcome)
    assert doc["status"] == "VERIFIED", doc
    assert doc["sql"].count(" + 0e0") == 2 * (zeroed and target == "mysql")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "predicate", ["same_value(lhs.key, r.key) and r.id == lhs.id", "lhs.id == r.id"]
)
def test_a_full_join_tells_its_orphans_by_an_equality_key(tmp_path, target, predicate):
    doc = public(emit(tmp_path, target, kinds_body("full", predicate=predicate)))
    assert doc["status"] == "VERIFIED", doc
    assert " CROSS JOIN " not in doc["sql"]
    assert doc["sql"].count(" WHERE `m0`.`order.id` IS NULL") == (target == "mysql")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("kind", ["inner", "left", "right"])
@pytest.mark.parametrize(
    ("predicate", "keyed"),
    [
        ("same_value(r.key, lhs.key) and lhs.id < r.id", True),
        ("same_value(lhs.key + 1, r.key - 1)", True),
        ("same_value(coalesce(lhs.key, 7), r.key)", True),
        ("same_value(lhs.key, 7) and lhs.id == r.id", False),
        ("same_value(lhs.id, lhs.key) and lhs.id == r.id", False),
        ("same_value(lhs.key + r.key, r.id)", False),
        ("same_value(lhs.key, r.key) or lhs.id == r.id", False),
        ("not same_value(lhs.key, r.key)", False),
    ],
)
def test_same_value_stands_in_an_on_as_an_equality_does(
    tmp_path, target, kind, predicate, keyed
):
    """Beside another clause too; a key by `=` is a conjunct between the two inputs."""
    body = kinds_body(kind, predicate=predicate)
    body = body.replace("    select:", "    where lhs.id > 0\n    select:")
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED", doc
    native = " IS NOT DISTINCT FROM " in doc["sql"]
    assert native == (target == "postgres" and not keyed)


@pytest.mark.parametrize(
    ("storage", "bound"),
    [
        (("pg_int4", "pg_int8"), 1000),
        (("pg_int2", "pg_int4"), 1000),
        (("pg_int8", "pg_int2"), 9),
    ],
)
def test_postgres_full_join_matches_integers_of_two_widths(tmp_path, storage, bound):
    """PostgreSQL's `=` of two integer widths is one of its merge and hash operators."""
    item = probe.join_witness("postgres", kinds_body("full"))
    contract = json.loads(item["contract"])
    for declared, kind in zip(contract["sources"], storage):
        declared["fields"][0]["representation"]["storage"] = {"kind": kind}
        declared["fields"][0]["representation"]["domain"] = {
            "kind": "int_range",
            "min": str(-bound),
            "max": str(bound),
        }
    _, outcome = probe.compile_case(
        tmp_path, item["source"], probe.encoded(contract).decode(), item["policy"]
    )
    doc = public(outcome)
    assert doc["status"] == "VERIFIED", doc
    assert doc["sql"].count(NATIVE["full"]) == 1
