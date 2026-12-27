"""Q3 physical admission for temporal/UUID equality, ordering, grouping and DISTINCT."""

from itertools import product
import json
import re
import uuid

import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import pytest
from _pietto_sql_emission_document import MYSQL_HINT

from pietto import _native


def _emitted(tmp_path, target, body, entry="table result:", **project):
    """The public emission document of `pietto.compiler.compile_sql`."""
    _, data = probe.temporal_case(tmp_path, target, body, entry=entry, **project)
    return emission_public.decode_public(data)


def _file_emits(tmp_path, target):
    """Whether the main.pietto of an `_emitted` project emits as a single file."""
    source = (tmp_path / "main.pietto").read_text(encoding="utf-8")
    return probe.file_emits(source, target)


def _blockers(document):
    return [(b["code"], b["subject"]["detail"]) for b in document["blockers"]]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_temporal_filters_compare_one_carrier_and_refuse_other_text(tmp_path, target):
    public = _emitted(
        tmp_path / "admitted",
        target,
        "    from rows\n    where ts < ts2 and d >= d2 and ts <= ts2 <= ts\n"
        "    select:\n        t = ts\n",
    )
    assert public["status"] == "VERIFIED", public["blockers"]
    q = '"' if target == "postgres" else "`"

    def col(name):
        return f"{q}s0{q}.{q}{name}{q}"

    assert (
        f"WHERE ((({col('ts')} < {col('ts2')}) AND ({col('d')} >= {col('d2')}))"
        f" AND ({col('ts2')} BETWEEN {col('ts')} AND {col('ts')}))"
    ) in public["sql"]
    for name, test, detail in (
        ("month", 'd == "2024-1-01"', "comparison"),
        ("day", 'd < "2023-02-1"', "comparison"),
        ("date_text_beside_timestamp", 'ts < "2024-01-01"', "comparison"),
        ("offset", 'ts < "2024-01-01 00:00:00+00"', "comparison"),
        ("named", "d == day", "comparison"),
        ("bound", '"2024-01-01" <= d < "2024-1-31"', "comparison"),
        ("inclusive", '"2024-01-01" <= d <= "2024-1-31"', "between"),
        ("null_with_short_date", 'None <= "2024-1-01" <= d', "between"),
        ("null_with_no_time", 'ts <= "2024-01-01" <= None', "between"),
        # A literal takes the type of the first of the two in one inclusive chain alone.
        ("date_first", '"2024-01-01 12:00:00" <= d <= ts', "between"),
        ("timestamp_first", '"2024-01-01" <= ts <= d', "between"),
        ("strict", 'd < "2024-01-01" < ts', "comparison"),
        ("falling", 'ts >= "2024-01-01" >= d', "comparison"),
        ("option", 'd in ("2024-01-01", "2024-1-31")', "membership"),
    ):
        named = '    let day = "2024-01-01"\n' if name == "named" else ""
        body = f"    from rows\n{named}    where {test}\n    select:\n        t = ts\n"
        public = _emitted(tmp_path / name, target, body)
        assert public["status"] == "BLOCKED", name
        assert _blockers(public) == [("PIE-B1003", f"{detail}_types_not_admitted")], (
            name
        )


# The declaration that a query with header parameters needs.
PARAMETERS = {
    target: ({"key": "parameter_protocol", "scope": "statement", "value": protocol},)
    for target, protocol in (
        ("postgres", "postgres_extended"),
        ("mysql", "mysql_prepared"),
    )
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_date_beside_other_text_gets_a_parameter_or_the_single_file(tmp_path, target):
    """Both ways that the refusal of the literal names emit the comparison."""
    body = "    from rows\n    where d >= {}\n    select id\n"
    literal = tmp_path / "literal"
    public = _emitted(literal, target, body.format('"2024-5-6"'), "query result:")
    assert _blockers(public) == [("PIE-B1003", "comparison_types_not_admitted")]
    hint = public["blockers"][0]["suggestion"]
    assert hint.endswith(f"; otherwise, {probe.SINGLE_FILE}.")
    assert _file_emits(literal, target)
    public = _emitted(
        tmp_path / "parameter",
        target,
        body.format("since"),
        "query result(since: Date):",
        environment=PARAMETERS[target],
    )
    assert public["status"] == "VERIFIED", public["blockers"]


CIVIL = {
    "postgres": ("pg_catalog.date", "pg_catalog.timestamp"),
    "mysql": ("DATE", "DATETIME(6)"),
}


def _text(target, text):
    """A Text literal as project SQL writes it: a colon, which some drivers read,
    keeps the whole text in its bytes."""
    if ":" not in text:
        return f"'{text}'"
    data = text.encode()
    if target == "mysql":
        return f"X'{data.hex()}'"
    return "E'" + "".join(f"\\{byte:03o}" for byte in data) + "'"


def _civil(target):
    """Column, Date literal and Timestamp literal as `target` writes them."""
    q = '"' if target == "postgres" else "`"
    date, timestamp = CIVIL[target]
    return (
        lambda name: f"{q}s0{q}.{q}{name}{q}",
        lambda text: f"CAST({_text(target, text)} AS {date})",
        lambda text: f"CAST({_text(target, text)} AS {timestamp})",
    )


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_text_literal_compares_as_the_date_or_timestamp_it_spells(tmp_path, target):
    """The literal is cast to the type of the value beside it, in every test. MySQL
    rounds a Timestamp to a day to look it up in an index on a Date, so a Date
    beside a Timestamp is cast to DATETIME(6) there."""
    col, date, stamp = _civil(target)
    first, last = date("2024-01-01"), date("2024-02-29")
    noon = stamp("2024-01-01 12:00:00.5")
    null_safe = "IS NOT DISTINCT FROM" if target == "postgres" else "<=>"

    def day(sql):
        return sql if target == "postgres" else f"CAST({sql} AS DATETIME(6))"

    for name, test, sql in (
        ("later", 'd >= "2024-01-01"', f"({col('d')} >= {first})"),
        ("first", '"2024-01-01" < d2', f"({first} < {col('d2')})"),
        ("equal", 'd2 != "2024-02-29"', f"({col('d2')} <> {last})"),
        (
            "range",
            '"2024-01-01" <= d <= "2024-02-29"',
            f"({col('d')} BETWEEN {first} AND {last})",
        ),
        (
            "null_before_date",
            'None <= "2024-01-01" <= d2',
            f"({first} BETWEEN NULL AND {col('d2')})",
        ),
        (
            "null_after_time",
            'ts2 <= "2024-01-01 12:00:00.5" <= None',
            f"({noon} BETWEEN {col('ts2')} AND NULL)",
        ),
        (
            "half",
            '"2024-01-01" <= d < "2024-02-29"',
            f"(({first} <= {col('d')}) AND ({col('d')} < {last}))",
        ),
        (
            "list",
            'd in (d2, "2024-01-01", "2024-02-29")',
            f"({col('d')} IN ({col('d2')}, {first}, {last}))",
        ),
        ("absent", 'd not in ("2024-01-01")', f"({col('d')} NOT IN ({first}))"),
        (
            "same",
            'same_value(d2, "2024-01-01")',
            f"({col('d2')} {null_safe} {first})",
        ),
        ("time", 'ts2 <= "2024-01-01 12:00:00.5"', f"({col('ts2')} <= {noon})"),
        (
            "times",
            'ts in ("2024-01-01 12:00:00.5")',
            f"({col('ts')} IN ({noon}))",
        ),
        ("mixed", "ts < d", f"({col('ts')} < {day(col('d'))})"),
        ("mixed_equal", "d2 == ts2", f"({day(col('d2'))} = {col('ts2')})"),
        (
            "mixed_same",
            "same_value(ts, d)",
            f"({col('ts')} {null_safe} {day(col('d'))})",
        ),
        (
            "mixed_range",
            "d <= ts <= ts2",
            f"({col('ts')} BETWEEN {day(col('d'))} AND {col('ts2')})",
        ),
        (
            "mixed_day",
            'ts <= d <= "2024-02-29"',
            f"({day(col('d'))} BETWEEN {col('ts')} AND {day(last)})",
        ),
        (
            "mixed_time",
            'd <= ts <= "2024-01-01 12:00:00.5"',
            f"({col('ts')} BETWEEN {day(col('d'))} AND {noon})",
        ),
    ):
        body = f"    from rows\n    where {test}\n    select:\n        t = ts\n"
        public = _emitted(tmp_path / name, target, body)
        assert public["status"] == "VERIFIED", (name, public["blockers"])
        assert f"WHERE {sql}" in public["sql"], (name, public["sql"])


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_date_is_tested_against_a_relation_but_a_literal_is_not(tmp_path, target):
    """`in` takes a Date over the one column of a relation, where no value says
    which type a Text literal would spell."""
    days = "table days:\n    from rows\n    select:\n        d2\n\nquery result:"
    q = '"' if target == "postgres" else "`"
    way = 'any(r.day == "2024-03-01" for r in days)'
    for name, test, status in (
        ("in", "d in days", "VERIFIED"),
        ("not_in", "d not in days", "VERIFIED"),
        ("literal", '"2024-01-01" in days', "BLOCKED"),
        # The way that the suggestion of that refusal names.
        ("way", way.replace("r.day", "r.d2"), "VERIFIED"),
    ):
        body = f"    from rows\n    where {test}\n    select:\n        id\n"
        _, data = probe.temporal_case(tmp_path / name, target, body, entry=days)
        public = json.loads(data)
        assert public["status"] == status, (name, public)
        if status == "BLOCKED":
            assert _blockers(public) == [("PIE-B1003", "membership_types_not_admitted")]
            assert f"`where {way}`" in public["blockers"][0]["suggestion"]
        elif name != "way":
            operator = "IN" if name == "in" else "NOT IN"
            assert f"{q}d{q} {operator} (SELECT " in public["sql"], public["sql"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_civil_literal_is_read_in_every_clause_and_replayed(tmp_path, target):
    """A SELECT item, a conditional, a JOIN condition, a HAVING test and the rows
    of `any(...)` read such a literal, and the replay refuses another cast."""
    _, date, _ = _civil(target)
    first = date("2024-01-01")
    selected = _emitted(
        tmp_path / "selected",
        target,
        "    from rows\n    select:\n        id\n"
        '        late = d2 > "2024-01-01"\n'
        '        n = 1 if d < "2024-01-01" else 2\n',
        entry="query result:",
    )
    grouped = _emitted(
        tmp_path / "grouped",
        target,
        "    from rows\n    group by id\n    select:\n        id\n"
        "        last = max(d2)\n"
        '    having last >= "2024-01-01"\n',
        entry="query result:",
    )
    present = _emitted(
        tmp_path / "present",
        target,
        "    from rows\n"
        '    where not any(r.id == rows.id and r.d2 < "2024-01-01" for r in rows)\n'
        "    select:\n        id\n",
        entry="query result:",
    )
    joined = _emitted(
        tmp_path / "joined",
        target,
        "    from rows\n    let r = rows\n"
        '    left join r on r.id == rows.id and r.d2 >= "2024-01-01"\n'
        "    select:\n        id = rows.id\n        other = r.id\n",
        entry="query result:",
    )
    for public, count in ((selected, 2), (grouped, 1), (present, 1), (joined, 1)):
        assert public["status"] == "VERIFIED", public["blockers"]
        assert public["sql"].count(first) == count, public["sql"]
    # The same bytes with another type of the same length.
    wrong = "pg_catalog.text" if target == "postgres" else "TIME"
    selected["sql"] = selected["sql"].replace(first, f"CAST('2024-01-01' AS {wrong})")
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(selected))


def test_a_date_beside_a_timestamp_is_cast_wherever_mysql_tests_the_pair(tmp_path):
    """A JOIN condition over the rows of a relation, a relation filter, the
    condition of an aggregate and an equality over the rows of an outer JOIN,
    which needs no COALESCE beside the cast; the replay refuses the bare Date."""
    joined = _emitted(
        tmp_path / "joined",
        "mysql",
        "    from rows\n    left join s on s.d2 == rows.ts\n"
        '    where s.ts == "2024-01-31 23:59:59.5"\n'
        "    select:\n        id = rows.id\n        other = s.id\n",
        entry="table s:\n    from rows\n    where d == ts\n    select:\n"
        "        id\n        ts\n        d2\n\nquery result:",
    )
    counted = _emitted(
        tmp_path / "counted",
        "mysql",
        "    from rows\n    group by d\n    select:\n        d\n"
        "        n = sum(1 for x in group if x.ts == x.d2)\n",
        entry="query result:",
    )
    paired = _emitted(
        tmp_path / "paired",
        "mysql",
        "    from pairs\n    where d == ts\n    select:\n        n\n",
        entry="table pairs:\n    from rows\n    let r = rows\n"
        "    left join r on r.id == rows.id\n    group by rows.d, r.ts\n"
        "    select:\n        d = rows.d\n        ts = r.ts\n"
        "        n = count()\n\nquery result:",
    )
    for public, tests in (
        (paired, ("(CAST(`s2`.`c0` AS DATETIME(6)) = `s2`.`c1`)",)),
        (
            joined,
            (
                "(CAST(`s0`.`d` AS DATETIME(6)) = `s0`.`ts`)",
                "ON (CAST(`m1`.`c2` AS DATETIME(6)) = `m0`.`ts`)",
            ),
        ),
        (counted, ("WHEN (`s0`.`ts` = CAST(`s0`.`d2` AS DATETIME(6))) THEN",)),
    ):
        assert public["status"] == "VERIFIED", public["blockers"]
        for test in tests:
            assert test in public["sql"], public["sql"]
    # The same bytes with another cast of the same length.
    joined["sql"] = joined["sql"].replace("AS DATETIME(6)) =", "AS DATETIME(5)) =")
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(joined))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_join_matches_a_date_and_a_timestamp_by_same_value(tmp_path, target):
    """Each operand that the null-safe forms repeat keeps its cast."""
    q = '"' if target == "postgres" else "`"
    date, stamp = f"{q}m1{q}.{q}d2{q}", f"{q}m0{q}.{q}ts2{q}"
    literal = f"CAST('2024-01-01' AS {CIVIL[target][0]})"
    if target == "mysql":
        date = f"CAST({date} AS DATETIME(6))"
    for name, on, mysql, postgres in (
        (
            "pair",
            "same_value(s.d2, rows.ts2)",
            f"({date} <=> {stamp})",
            f"(({date} IS NULL) = ({stamp} IS NULL)"
            f" AND COALESCE({date}, '1970-01-01') = COALESCE({stamp}, '1970-01-01'))",
        ),
        (
            "beside an equality",
            "same_value(s.d2, rows.ts2) and s.d2 == rows.ts2",
            f"(COALESCE({date}) <=> {stamp} AND {date} <=> COALESCE({stamp}))",
            f"({date} = {stamp})",
        ),
        (
            "literal",
            'same_value(rows.d2, "2024-01-01") and s.id == rows.id',
            f"({q}m0{q}.{q}d2{q} <=> {literal})",
            f"({q}m0{q}.{q}d2{q} IS NOT DISTINCT FROM {literal})",
        ),
    ):
        public = _emitted(
            tmp_path / name,
            target,
            f"    from rows\n    let s = rows\n    left join s on {on}\n"
            "    select:\n        id = rows.id\n        other = s.id\n",
            entry="query result:",
        )
        assert public["status"] == "VERIFIED", (name, public["blockers"])
        expected = postgres if target == "postgres" else mysql
        assert expected in public["sql"], (name, public["sql"])


# Q3: the 16 bytes compared as unsigned big-endian values. A signed first
# byte, the little-endian `bytes_le` field order or a version-aware order
# each disagrees with it somewhere in this ascending witness.
UUID_ORDER = tuple(
    uuid.UUID(text)
    for text in (
        "00000000-0000-0000-0000-000000000000",
        "00000000-0000-0000-0000-0000000000ff",
        "00000001-0000-0000-0000-000000000000",
        "7fffffff-ffff-ffff-ffff-ffffffffffff",
        "80000000-0000-0000-0000-000000000000",
        "ffffffff-0000-1000-8000-000000000000",
        "ffffffff-ffff-ffff-ffff-ffffffffffff",
    )
)


def test_uuid_order_is_unsigned_big_endian_bytes():
    """PostgreSQL uuid_cmp (memcmp of the 16 bytes), MySQL BINARY(16) and
    Python uuid.UUID agree on this order; nearby orders do not."""
    assert list(UUID_ORDER) == sorted(UUID_ORDER, key=lambda u: u.bytes)
    assert (
        list(UUID_ORDER)
        == sorted(UUID_ORDER)
        == sorted(UUID_ORDER, key=lambda u: u.int)
    )
    for other in (
        lambda u: int.from_bytes(u.bytes, "big", signed=True),
        lambda u: u.bytes_le,
        lambda u: (u.version or 0, u.bytes),
    ):
        assert sorted(UUID_ORDER, key=other) != list(UUID_ORDER)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_uuid_filters_compare_by_order(tmp_path, target):
    """A UUID comparison, inclusive chain and result ORDER key are emitted with
    the target's own operators: PostgreSQL uuid, MySQL BINARY(16)."""
    body = (
        "    from rows\n    where u < u or u >= u or u <= u <= u\n"
        "    select:\n        key = u\n    order by u desc\n"
    )
    public = _emitted(tmp_path, target, body, entry="query result:")
    assert public["status"] == "VERIFIED", public["blockers"]
    q = '"' if target == "postgres" else "`"
    u = f"{q}s0{q}.{q}u{q}"
    assert (
        f"WHERE ((({u} < {u}) OR ({u} >= {u})) OR ({u} BETWEEN {u} AND {u}))"
    ) in public["sql"]
    assert public["sql"].endswith(f" ORDER BY {q}t0{q}.{q}c1{q} DESC")
    assert [
        r["evidence"]
        for r in public["requirements"]
        if r["kind"] in {"comparison", "between"}
    ] == [[{"operator": "<"}], [{"operator": ">="}], [{"operator": "between"}]]


KEY = "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11"


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_text_literal_compares_as_the_uuid_it_spells(tmp_path, target):
    """The literal is read as a UUID in every test, in any case of its letters, and
    the replay refuses another reading of it."""
    q = '"' if target == "postgres" else "`"
    u = f"{q}s0{q}.{q}u{q}"

    def key(text):
        if target == "postgres":
            return f"CAST('{text}' AS pg_catalog.uuid)"
        # Two texts that differ in the case of a letter are never one to MySQL.
        binary = "_binary" if re.search("[A-Za-z]", text) else ""
        return f"UUID_TO_BIN({binary}'{text}', 0)"

    low, high = key(str(UUID_ORDER[0])), key(KEY)
    null_safe = "IS NOT DISTINCT FROM" if target == "postgres" else "<=>"
    for name, test, sql in (
        ("equal", f'u == "{KEY}"', f"({u} = {high})"),
        ("first", f'"{KEY}" != u', f"({high} <> {u})"),
        ("capitals", f'u == "{KEY.upper()}"', f"({u} = {key(KEY.upper())})"),
        ("later", f'u > "{KEY}"', f"({u} > {high})"),
        (
            "range",
            f'"{UUID_ORDER[0]}" <= u <= "{KEY}"',
            f"({u} BETWEEN {low} AND {high})",
        ),
        ("null_low", f'None <= "{KEY}" <= u', f"({high} BETWEEN NULL AND {u})"),
        ("null_high", f'u <= "{KEY}" <= None', f"({high} BETWEEN {u} AND NULL)"),
        (
            "list",
            f'u in (u, "{KEY}", "{UUID_ORDER[0]}")',
            f"({u} IN ({u}, {high}, {low}))",
        ),
        ("absent", f'u not in ("{KEY}",)', f"({u} NOT IN ({high}))"),
        ("same", f'same_value(u, "{KEY}")', f"({u} {null_safe} {high})"),
    ):
        body = f"    from rows\n    where {test}\n    select:\n        id\n"
        public = _emitted(tmp_path / name, target, body)
        assert public["status"] == "VERIFIED", (name, public["blockers"])
        assert f"WHERE {sql}" in public["sql"], (name, public["sql"])
    wrong = (
        ("pg_catalog.uuid", "pg_catalog.text")
        if target == "postgres"
        else ("UUID_TO_BIN(", "BIN_TO_UUID(")
    )
    public["sql"] = public["sql"].replace(*wrong)
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(public))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_source_and_derived_dates_group_count_distinct_and_compare(tmp_path, target):
    public = _emitted(
        tmp_path / "grouped",
        target,
        "    from rows\n    where date_of(ts) <= d\n    group by d\n    select:\n"
        "        day = d\n        n = count(d2)\n        k = count_distinct(d2)\n",
    )
    assert public["status"] == "VERIFIED", public["blockers"]
    q = '"' if target == "postgres" else "`"
    assert f"GROUP BY {q}t1{q}.{q}c3{q}" in public["sql"]
    assert f"COUNT(DISTINCT {q}t1{q}.{q}c4{q})" in public["sql"]
    assert (
        f"(CAST({q}s0{q}.{q}ts{q} AS date) <= {q}s0{q}.{q}d{q})" in public["sql"]
        or f"(DATE({q}s0{q}.{q}ts{q}) <= {q}s0{q}.{q}d{q})" in public["sql"]
    )
    public = _emitted(
        tmp_path / "distinct",
        target,
        "    from rows\n    select distinct:\n        day = d\n        maybe = d2\n",
    )
    assert public["status"] == "VERIFIED", public["blockers"]
    select = (
        f"SELECT {MYSQL_HINT} DISTINCT " if target == "mysql" else "SELECT DISTINCT "
    )
    assert select in public["sql"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("name,other", (("ts", "d"), ("d", "ts"), ("u", "d")))
def test_distinct_names_a_wrong_storage_with_a_registered_word(
    tmp_path, target, name, other
):
    """A contract that gives a `distinct` field another type's storage is refused
    at the DISTINCT field and at the source field; the registry has each word
    for the code that it stands beside."""
    body = f"    from rows\n    select distinct:\n        key = {name}\n"
    _, contract = probe.temporal_project(tmp_path / "right", target, body)
    fields = {
        f["name"]: f["representation"]
        for f in json.loads(contract)["sources"][0]["fields"]
    }
    wrong = fields[other] | {"nullable": fields[name]["nullable"]}
    _, data = probe.temporal_case(
        tmp_path / "wrong", target, body, representations={name: wrong}
    )
    found = _blockers(emission_public.decode_public(data))
    assert found == [
        ("PIE-B1003", "distinct_field_storage_mismatch"),
        ("PIE-B1002", "contract_storage_mismatch"),
    ]
    for code, word in found:
        assert code in _native._detail_words()[word][0]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_date_join_keys_follow_each_targets_equality_domain(tmp_path, target):
    contract = json.loads(
        probe.fixture(target, "T_row_direct", "table_preserve")["contract"]
    )
    pg = target == "postgres"
    field = {
        "ordinal": 0,
        "name": "d",
        "column": "d",
        "representation": {
            "storage": {"kind": "pg_date" if pg else "my_date"},
            "nullable": False,
            "domain": {"kind": "date"},
        },
    }
    left = contract["sources"][0]
    left["fields"] = [field]
    right = json.loads(json.dumps(left))
    right["selector"]["name"] = "other"
    right["relation"]["name"] = "other source"
    contract["sources"].append(right)
    header = (
        "shape Row:\n    d: Date\n"
        f'source rows: Row = {target}.table("opaque.rows")\n'
        f'source other: Row = {target}.table("opaque.other")\n'
    )
    for kind in ("inner join", "left join", "right join", "full join"):
        _, data = probe.compile_case(
            tmp_path / kind.replace(" ", "_"),
            header
            + f"table result:\n    from rows\n    {kind} other on rows.d == other.d\n"
            "    select:\n        x = rows.d\n",
            probe.encoded(contract).decode(),
        )
        public = emission_public.decode_public(data)
        if kind != "full join" or not pg:
            assert public["status"] == "VERIFIED", public["blockers"]
            if kind == "full join":
                assert " UNION ALL " in public["sql"]
                assert public["columns"][0]["nullable"] is True
            continue
        assert public["status"] == "BLOCKED"
        assert _blockers(public) == [
            (
                "PIE-B1003",
                "full_join_operand_type_not_admitted",
            )
        ]


# Every JOIN carries a Timestamp or UUID field; a filter before a JOIN does not beside one
# that a relation reads through a JOIN.
JOIN_READS = {
    "select_timestamp": (
        "full join r on rows.id == r.id",
        "    select:\n        b = r.ts\n",
    ),
    "where_uuid": (
        "cross join r",
        "    where r.u == rows.u\n    select:\n        a = rows.id\n",
    ),
    "group_timestamp": (
        "full join r on rows.id == r.id",
        "    group by r.ts\n    select:\n        k = r.ts\n        n = count()\n",
    ),
    "window_timestamp": (
        "cross join r",
        "    select:\n        a = rows.id\n"
        "        n = row_number() window(partition by r.ts order by rows.id)\n",
    ),
    "from_side_timestamp": ("cross join r", "    select:\n        b = rows.ts\n"),
    "inner_beside_cross": (
        "inner join r on rows.id == r.id\n    cross join s",
        "    select:\n        b = r.ts\n        c = s.id\n",
    ),
    # A `where any(...)` or `not any(...)` filter before a JOIN is a SEMI or ANTI JOIN,
    # which the rule refuses at the filter.
    "any_before_inner": (
        "where any(o.id == rows.id for o in r)\n    inner join r on rows.id == r.id",
        "    select:\n        b = r.ts\n",
    ),
    "not_any_before_left": (
        "where not any(o.id == rows.id for o in r)\n    left join r on rows.id == r.id",
        "    select:\n        b = rows.ts\n        c = r.id\n",
    ),
    # A filter between two JOINs that reads both inputs.
    "not_any_between": (
        "left join r on rows.id == r.id\n"
        "    where not any(o.id == rows.id and o.ts == r.ts for o in s)\n"
        "    right join s on rows.id == s.id",
        "    select:\n        b = rows.ts\n        c = s.id\n",
    ),
}
LETS = "    let r = rows\n    let s = rows\n"
REFUSED_JOIN = (
    "This {} is refused because the statement reads a Timestamp or UUID column"
    " through a JOIN. {}"
)
WRITE_LAST = "Write it in the `where` after the last JOIN, which gives the same rows."
MOVE_EARLIER = (
    "Move it, with any JOIN before it, to an earlier query that this one reads with"
    " `from`."
)
AS_UNION = (
    " Write any other FULL JOIN as a `union all` of a `left join` on its condition and of the rows of `r`"
    " without a match; docs/project-package.md#a-full-join-as-a-union-all shows it."
)
FIELDS = tuple(name for name, _, _ in probe.TEMPORAL_FIELDS)


def _union(left, right, on, read=("id", "ts"), right_read=None):
    """The FULL JOIN of `left` and `right` on `on`, whose sides have no unique key, as the
    project page writes it: the tables that number the rows and pair the numbers, and the
    body that joins the sides back as `l` and `r`."""
    numbered = "".join(
        f"table {name}:\n    from {side}\n    select:\n"
        + "".join(f"        {field}\n" for field in fields)
        + f"        i = row_number() window(order by {', '.join(fields)})\n"
        for name, side, fields in (
            ("lefts", left, read),
            ("rights", right, right_read or read),
        )
    )
    return (
        f"{numbered}table matched:\n    from lefts\n    let r = rights\n"
        f"    left join r on {on.format('lefts', 'r')}\n    select a = lefts.i, b = r.i\n"
        "table unmatched:\n    from rights\n    let l = lefts\n"
        f"    left join l on {on.format('l', 'rights')}\n    where l.i is None\n"
        "    select a = l.i, b = rights.i\n"
        "table pairs:\n    union all matched, unmatched\n",
        "    from pairs\n    let l = lefts\n    let r = rights\n"
        "    left join l on pairs.a == l.i\n    left join r on pairs.b == r.i\n",
    )


def _hinted(join, tail, suggestion):
    """The refused JOIN's hint, checked word for word, and the source that it asks for."""
    head = f"    from rows\n{LETS}"
    *before, test, last = join.split("\n    ")
    if "right join" not in last:
        way = WRITE_LAST
        entry, body = "query result:", f"{head}    {last}\n    {test}\n{tail}"
    else:
        way = MOVE_EARLIER
        kept = "\n    ".join((*before, test))
        entry = (
            f"table kept:\n{head}    {kept}\n    select id = rows.id, ts = rows.ts\n"
        )
        entry += "query result:"
        body = f"{head}    {last}\n{tail}".replace("from rows", "from kept")
        body = body.replace("rows.", "kept.")
    assert suggestion == REFUSED_JOIN.format("filter before a JOIN", way)
    return entry, body


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_full_and_cross_joins_admit_unread_temporal_and_uuid_fields(tmp_path, target):
    refused = [("PIE-B1003", "field_meaning_not_admitted")]
    for kind, join, spelled in (
        ("full", "full join r on rows.id == r.id", "FULL JOIN"),
        ("cross", "cross join r", "CROSS JOIN"),
    ):
        public = _emitted(
            tmp_path / kind,
            target,
            f"    from rows\n    let r = rows\n    {join}\n"
            "    select:\n        a = rows.id\n        b = r.id\n",
            entry="query result:",
        )
        assert public["status"] == "VERIFIED", public["blockers"]
        relation = (
            '"public"."phase66 safe int source" AS "m1"'
            if target == "postgres"
            else "`phase66`.`phase66 safe int source` AS `m1`"
        )
        if (target, kind) == ("mysql", "full"):
            for arm in ("LEFT JOIN", "RIGHT JOIN"):
                assert f" {arm} {relation}" in public["sql"]
            assert public["sql"].count(" UNION ALL ") == 1
        else:
            assert f" {spelled} {relation}" in public["sql"]
        if kind == "full" and target == "postgres":
            assert public["sql"].count(' ON ("m0"."id" = "m1"."id")') == 1
        assert [column["label"] for column in public["columns"]] == ["a", "b"]
    for name, (join, tail) in JOIN_READS.items():
        public = _emitted(
            tmp_path / name,
            target,
            f"    from rows\n{LETS}    {join}\n" + tail,
            entry="query result:",
        )
        if join.startswith("full"):
            assert public["status"] == "VERIFIED", public["blockers"]
            whole = " UNION ALL " if target == "mysql" else " FULL JOIN "
            assert whole in public["sql"]
            assert public["columns"][0]["nullable"] is True
            continue
        if "any(" not in join:
            assert public["status"] == "VERIFIED", public["blockers"]
            assert " CROSS JOIN " in public["sql"]
            continue
        assert public["status"] == "BLOCKED", name
        assert _blockers(public) == refused, name
        # At the JOIN or the filter, with the way past it, which the project emits.
        (blocker,) = public["blockers"]
        assert blocker["location"]["column"] == 11, name
        entry, body = _hinted(join, tail, blocker["suggestion"])
        way = _emitted(tmp_path / f"{name}_way", target, body, entry=entry)
        assert way["status"] == "VERIFIED", (name, way["blockers"])
    # The same filter after the last JOIN is no JOIN of the statement, nor is it where the
    # value over a window puts the filter into a query of its own.
    inner = "    inner join r on rows.id == r.id\n"
    for name, join, window in (
        ("any_after_inner", inner, ""),
        ("any_below_a_window", inner, "        w = max(rows.id) window() + 1\n"),
        ("any_alone", "", "        w = max(rows.id) window() + 1\n"),
    ):
        public = _emitted(
            tmp_path / name,
            target,
            f"    from rows\n    let r = rows\n{join}"
            "    where any(o.id == rows.id for o in r)\n    select:\n"
            f"        b = {'r' if join else 'rows'}.ts\n{window}",
            entry="query result:",
        )
        assert public["status"] == "VERIFIED", (name, public["blockers"])


# Clauses that read a Date, one of each kind.
DATE_READS = {
    "select": "    select a = rows.d, b = r.d2\n",
    "where": "    where r.d >= rows.d\n    select a = rows.id\n",
    "group": "    group by r.d\n    select k = r.d, n = count()\n",
    "distinct": "    select distinct a = rows.d2, b = r.d\n",
    "aggregate": "    select a = max(r.d), b = count_distinct(rows.d)\n",
    "order": "    select a = rows.id\n    order by r.d, rows.id\n",
    "window": "    select:\n        a = rows.id\n"
    "        n = lag(r.d) window(partition by rows.d2 order by r.d, r.id, rows.id)\n",
}
DATE_JOINS = {
    "full": "full join r on rows.id == r.id",
    "cross": "cross join r",
    "any": "where any(o.id == rows.id and o.d == rows.d for o in r)\n"
    "    inner join r on rows.id == r.id",
    "not any": "where not any(o.d > rows.d for o in r)\n    left join r on rows.id == r.id",
    # A `let` with `capture` lines reads the fields that it names, and no other.
    "capture": "cross join r\n    where exists same_day",
}
DATE_FIELDS = tuple(f for f in probe.TEMPORAL_FIELDS if f[1] in ("Int", "Date"))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("join", DATE_JOINS)
def test_a_date_reads_through_every_join_beside_an_unread_timestamp(
    tmp_path, target, join
):
    """The answer is the same whether or not the shape has a Timestamp or UUID field."""
    entry = "query result:"
    if join == "capture":
        entry += (
            "\n    let same_day:\n        capture rows\n        from other\n"
            "        where other.d == rows.d\n        select id"
        )
    for name, tail in DATE_READS.items():
        body = f"    from rows\n    let r = rows\n    {DATE_JOINS[join]}\n{tail}"
        body = body.replace("same_day\n    where ", "same_day and ")
        columns = []
        for fields in (DATE_FIELDS, probe.TEMPORAL_FIELDS):
            public = _emitted(
                tmp_path / f"{name}_{len(fields)}",
                target,
                body,
                "table other:\n    from rows\n    select id, d\n" + entry,
                fields=fields,
            )
            assert public["status"] == "VERIFIED", (name, fields, public["blockers"])
            columns.append([(c["label"], c["nullable"]) for c in public["columns"]])
        assert columns[0] == columns[1], name


TWICE = "table few:\n    from rows\n    select id, ts\ntable both:\n    union all few, few\n"


@pytest.mark.parametrize(
    "tables, left, on",
    (
        ("", "rows", "{0}.d == {1}.d"),
        ("", "rows", "{0}.u == {1}.u"),
        ("", "rows", "{0}.ts < {1}.ts or {0}.id == {1}.id"),
        (TWICE, "both", "{0}.id == {1}.id and {1}.id > 1"),
    ),
    ids=("date key", "uuid key", "another condition", "set operation"),
)
def test_a_refused_full_join_emits_as_a_union(tmp_path, tables, left, on):
    """No side has a unique key, so the pairs hold numbers; nor would a set operation, which
    has no Date or UUID column, take such a key itself."""
    select = "    select a = {}.ts, b = r.ts\n"
    public = _emitted(
        tmp_path / "full",
        "postgres",
        f"    from {left}\n    let r = rows\n    full join r on {on.format(left, 'r')}\n"
        + select.format(left),
        f"{tables}query result:",
    )
    (blocker,) = public["blockers"]
    assert blocker["suggestion"].endswith(AS_UNION)
    read = ("id", "ts") if tables else FIELDS
    entry, body = _union(left, "rows", on, read)
    public = _emitted(
        tmp_path / "union",
        "postgres",
        body + select.format("l"),
        f"{tables}{entry}query result:",
    )
    assert public["status"] == "VERIFIED", public["blockers"]


def test_a_second_full_join_reads_the_first_as_numbered_rows(tmp_path):
    """Beside a header parameter the helper queries of both are `let` blocks."""
    first, second = "{0}.id == {1}.id and {1}.id > low", "{0}.other == {1}.id"
    entry = "query result(low: Int):"
    own = {"environment": PARAMETERS["postgres"]}
    # Beside an `any(...)` no `let` block stands, so this goes into a query before them.
    test = "any(o.d == rows.d for o in s)"
    public = _emitted(
        tmp_path / "any",
        "postgres",
        f"    from rows\n{LETS}    full join r on {first.format('rows', 'r')}\n"
        f"    where {test}\n    select a = rows.ts, b = r.ts\n",
        entry,
        **own,
    )
    hint = public["blockers"][0]["suggestion"]
    assert hint.endswith(AS_UNION) and probe.BESIDE_BLOCKS in hint
    tables, body = _union("seen", "rows", first, ("id", "ts", "ok"), ("id", "ts"))
    blocks = re.sub(r"(?m)^", "    ", tables).replace("    table ", "    let ")
    public = _emitted(
        tmp_path / "any way",
        "postgres",
        f"{body}    where l.ok\n    select a = l.ts, b = r.ts\n",
        f"table seen:\n    from rows\n    let s = rows\n    select id, ts, ok = {test}\n"
        f"{entry}\n{blocks.rstrip()}",
        **own,
    )
    assert public["status"] == "VERIFIED", public["blockers"]
    public = _emitted(
        tmp_path / "full",
        "postgres",
        f"    from rows\n{LETS}    full join r on {first.format('rows', 'r')}\n"
        "    full join s on r.id == s.id\n    select a = rows.ts, b = s.ts\n",
        entry,
        **own,
    )
    (blocker,) = public["blockers"]
    assert blocker["suggestion"].endswith(AS_UNION)
    tables, body = _union("rows", "rows", first)
    tables = re.sub(r"\b(lefts|rights|matched|unmatched|pairs)\b", r"\1_1", tables)
    body = re.sub(r"\b(lefts|rights|pairs)\b", r"\1_1", body)
    tables += f"table both:\n{body}    select ts = l.ts, other = r.id\n"
    more, body = _union("both", "rows", second, ("ts", "other"), ("id", "ts"))
    blocks = re.sub(r"(?m)^", "    ", tables + more).replace("    table ", "    let ")
    public = _emitted(
        tmp_path / "union",
        "postgres",
        f"{body}    select a = l.ts, b = r.ts\n",
        f"{entry}\n{blocks.rstrip()}",
        **own,
    )
    assert public["status"] == "VERIFIED", public["blockers"]


def test_an_aggregate_over_a_refused_full_join_reads_each_row_once(tmp_path):
    """Beside the pairs a side is counted where each of its rows is in one pair, by the
    unique `id`; pairs on `day` repeat rows, also for a later query, which counts the pairs."""
    sides = (
        "table sides:\n    from rows\n    group by id\n"
        "    select id, day = max(d), at = max(ts)\n"
    )
    tail = (
        "    group by {0}.day\n"
        "    select day = {0}.day, n = count({0}.id), latest = max(r.at)\n"
    )

    def emitted(name, body, entry):
        return _emitted(tmp_path / name, "postgres", body, sides + entry)

    on = "{0}.id == {1}.id and {1}.id > 1"
    body = f"    from sides\n    let r = sides\n    full join r on {on.format('sides', 'r')}\n"
    public = emitted("full", body + tail.format("sides"), "query result:")
    (blocker,) = public["blockers"]
    assert blocker["suggestion"].endswith(AS_UNION)
    entry, body = _union("sides", "sides", on, ("id", "day", "at"))
    public = emitted("beside", body + tail.format("l"), f"{entry}query result:")
    assert public["status"] == "VERIFIED", public["diagnostics"] or public["blockers"]
    by_day = "{0}.day == {1}.day and {1}.id > 1"
    entry, body = _union("sides", "sides", by_day, ("id", "day", "at"))
    public = emitted("repeated", body + tail.format("l"), f"{entry}query result:")
    assert [d["code"] for d in public["diagnostics"]] == ["PIE-S2333"]
    for name, counted, codes in (
        ("later", "count(id)", ["PIE-S2333"]),
        ("rows", "count(1 if id is not None else None)", []),
        ("each", "count_distinct(id)", []),
    ):
        public = emitted(
            name,
            "    from joined\n    group by day\n"
            f"    select day, n = {counted}, latest = max(at)\n",
            f"{entry}table joined:\n{body}    select day = l.day, id = l.id, at = r.at\n"
            "query result:",
        )
        assert [d["code"] for d in public["diagnostics"]] == codes
        assert codes or public["status"] == "VERIFIED", public["blockers"]


# Forms that only a project has, beside a refused JOIN: the lines before the body, what `r`
# reads, a test in `where`, the SELECT and the project's own parts.
PROJECT_ONLY = {
    "imported name": (
        'from "defs.pietto" import def twice\nquery result:',
        "rows",
        "",
        "select a = twice(rows.id), b = r.ts",
        {
            "modules": {
                "defs.pietto": "export def twice\n"
                "def twice(x: Int | None) -> Int | None: return x + x\n"
            }
        },
    ),
    "header parameter": (
        "query result(low: Int):",
        "rows",
        "rows.id > low",
        "select b = r.ts",
        {},
    ),
    # Only the `let` reads a Timestamp column, one of the captured input.
    "capture": (
        "table later:\n    from rows\n    select id, ts\nquery result:\n"
        "    let recent:\n        capture rows\n        from later\n"
        "        where later.id == rows.id and later.ts == rows.ts\n        select id",
        "recent",
        "",
        "select b = r.id",
        {},
    ),
    "relation read": (
        "query result:\n    let counted:\n        from rows\n        select n = count()",
        "rows",
        "rows.id < scalar counted.n",
        "select b = r.ts",
        {},
    ),
    "distinct": ("query result:", "rows", "", "select distinct:\n        b = r.ts", {}),
    "table function": (
        "table days:\n    from generate_series(1, 3, 1) as n\n    select k = n\n"
        "query result:",
        "days",
        "",
        "select a = rows.ts, b = r.k",
        {},
    ),
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_refused_join_beside_a_project_only_form_gets_a_way_in_the_project(
    tmp_path, target
):
    """No single file takes the source, so the hint must not send its reader there."""
    test = "any(o.id == rows.id for o in s)"
    refusals = {
        "filter": (
            f"where {test}\n    inner join r on True",
            "filter before a JOIN",
            WRITE_LAST,
            test,
        ),
    }
    on = "{{0}}.id == {{1}}.{0} and {{1}}.{0} > 1"
    if target == "postgres":
        refusals["full"] = (f"full join r on {on}", "", AS_UNION, "")
    for name, (entry, r, where, select, own) in PROJECT_ONLY.items():
        if (target, name) == ("mysql", "table function"):
            continue
        if name == "header parameter":
            own = {"environment": PARAMETERS[target]}
        for kind, (join, refused, way, moved) in refusals.items():
            # A query with a `let` block takes no `any(...)`, and a `let` with `capture`
            # lines no FULL JOIN.
            if moved and "    let " in entry or (name, kind) == ("capture", "full"):
                continue
            root = tmp_path / f"{name}_{kind}".replace(" ", "_")
            key, read = ("k", ("k",)) if r == "days" else ("id", ("id", "ts"))
            join = join.format(key).format("rows", "r")

            def emitted(directory, join, *tests):
                tests = " and ".join(filter(None, tests))
                body = f"    from rows\n    let r = {r}\n    let s = rows\n    {join}\n"
                body += f"    where {tests}\n" if tests else ""
                return _emitted(
                    directory, target, f"{body}    {select}\n", entry, **own
                )

            public = emitted(root, join, where)
            word = "full_join_condition" if kind == "full" else "field_meaning"
            assert _blockers(public) == [("PIE-B1003", f"{word}_not_admitted")], (
                name,
                kind,
            )
            hint = public["blockers"][0]["suggestion"]
            if kind == "full":
                assert hint.endswith(way), (name, kind)
            else:
                assert hint == REFUSED_JOIN.format(refused, way), (name, kind)
            assert not _file_emits(root, target), (name, kind)
            if kind == "full":
                tables, body = _union("rows", r, on.format(key), right_read=read)
                tail = f"    where {where}\n" if where else ""
                tail = f"{tail}    {select}\n".replace("rows.", "l.")
                passed = _emitted(
                    root / "way", target, body + tail, tables + entry, **own
                )
            else:
                passed = emitted(root / "way", "inner join r on True", moved, where)
            assert passed["status"] == "VERIFIED", (name, kind, passed["blockers"])


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_refused_filter_that_reads_a_header_parameter_becomes_a_join(
    tmp_path, target
):
    """An earlier query takes no header parameter and a query with a `let` block takes no
    `any(...)`, so a filter before the JOINs is a JOIN in a block: over a source, a set
    operation and the rows of an earlier JOIN alike. After the JOINs the filter stands."""
    own = {"environment": PARAMETERS[target]}
    entry = "query result(low: Int):"
    test = "o.id == {0}.id and o.id > low"
    way = (
        "A header parameter is available only in this query and its `let` blocks, beside"
        " which `any(...)` is not available: write the filter, with any JOIN before it, in a"
        " `let` block that this query reads with `from`, as {}."
        " docs/project-package.md#a-filter-that-reads-a-header-parameter shows it."
    )
    ways = {
        "": way.format("an `inner join` on the same test with `select distinct`"),
        "not ": way.format(
            "a `left join` on the same test that keeps the rows without a match"
        ),
    }

    def hint(name, tables, body):
        public = _emitted(tmp_path / name, target, body, tables + entry, **own)
        (blocker,) = public["blockers"]
        return blocker["suggestion"].split("through a JOIN. ")[1]

    joined = "    let t = rows\n    left join t on rows.id == t.id\n"
    for name, tables, side, before in (
        ("source", "", "rows", ""),
        ("set operation", TWICE, "both", ""),
        ("earlier JOIN", "", "rows", joined),
    ):
        # The rows have no unique key, so an earlier query numbers them.
        numbered = (
            f"{tables}table numbered:\n    from {side}\n{before}    select:\n"
            f"        id = {side}.id\n        ts = {side}.ts\n"
            f"        i = row_number() window(order by {side}.id, {side}.ts)\n"
        )
        for negated, kind in product(ways, ("left", "right")):
            root = f"{name} {negated}{kind}"
            on = "    {1} join r on {0}.id == r.id\n    select a = {0}.ts, b = r.id\n"
            assert (
                hint(
                    root,
                    tables,
                    f"    from {side}\n{LETS}{before}"
                    f"    where {negated}any({test.format(side)} for o in s)\n"
                    + on.format(side, kind),
                )
                == ways[negated]
            ), root
            join, rows, distinct = (
                ("left", "        where o.id is None\n", "")
                if negated
                else ("inner", "", "distinct i = numbered.i, ")
            )
            public = _emitted(
                tmp_path / f"{root} way",
                target,
                "    from kept\n    let r = rows\n" + on.format("kept", kind),
                f"{numbered}{entry}\n    let kept:\n        from numbered\n"
                f"        let o = rows\n        {join} join o on {test.format('numbered')}\n"
                f"{rows}        select {distinct}id = numbered.id, ts = numbered.ts",
                **own,
            )
            assert public["status"] == "VERIFIED", (root, public["blockers"])
    head, on = f"    from rows\n{LETS}", "join r on rows.id == r.id"
    tail = "    select a = rows.ts, b = r.id\n"
    # A JOIN before the filter moves with it, so a header parameter of its `on` counts too.
    assert (
        hint(
            "before",
            "",
            f"{head}    left {on} and r.id > low\n"
            "    where any(o.id == rows.id for o in s)\n"
            f"    right join s on rows.id == s.id\n{tail}",
        )
        == ways[""]
    )
    # A second filter, which reads no parameter, stands beside no `let` block.
    seen = "any(o.d == rows.d for o in r)"
    assert hint(
        "two filters",
        "",
        f"{head}    where any({test.format('rows')} for o in s) and {seen}\n"
        f"    left {on}\n{tail}",
    ) == (ways[""] + probe.BESIDE_BLOCKS)
    public = _emitted(
        tmp_path / "two filters way",
        target,
        "    from kept\n    let r = rows\n    left join r on kept.id == r.id\n"
        "    select a = kept.ts, b = r.id\n",
        f"table numbered:\n    from rows\n    let r = rows\n    where {seen}\n"
        "    select:\n        id\n        ts\n"
        "        i = row_number() window(order by rows.id, rows.ts)\n"
        f"{entry}\n    let kept:\n        from numbered\n        let o = rows\n"
        f"        inner join o on {test.format('numbered')}\n"
        "        select distinct i = numbered.i, id = numbered.id, ts = numbered.ts",
        **own,
    )
    assert public["status"] == "VERIFIED", public["blockers"]
    after = (
        f"{head}    left {on}\n    where any({test.format('rows')} for o in s)\n{tail}"
    )
    public = _emitted(tmp_path / "after", target, after, entry, **own)
    assert public["status"] == "VERIFIED", public["blockers"]
    # What the hints say of `any(...)`.
    block = f"{entry}\n    let few:\n        from rows\n        where id > low\n        select id"
    body = f"{head}    left {on}\n    where any(o.id == rows.id for o in s)\n{tail}"
    public = _emitted(tmp_path / "beside", target, body, block, **own)
    assert "PIE-S2334" in [d["code"] for d in public["diagnostics"]]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_explicit_microseconds_keep_the_timestamp_source_law(tmp_path, target):
    """Only the precision that matches the physical timestamp is unambiguous."""
    body = "    from rows\n    select ts\n"
    files, contract = probe.temporal_project(
        tmp_path, target, body, fields=(("ts", "Timestamp", True),)
    )
    source = files["main.pietto"]

    def document(declaration):
        _, data = probe.compile_case(
            tmp_path, source.replace("ts: Timestamp", f"ts: {declaration}"), contract
        )
        return json.loads(data)

    default = document("Timestamp")
    assert default["status"] == "VERIFIED"
    for precision in ("Timestamp(3)", "Timestamp(7)"):
        blocked = document(precision)
        assert blocked["status"] == "BLOCKED"
        assert _blockers(blocked) == [("PIE-B1004", "field_meaning_missing")]
    explicit = document("Timestamp(6)")
    assert explicit["status"] == "VERIFIED"
    assert explicit["sql"] == default["sql"]
    assert explicit["columns"] == default["columns"]
