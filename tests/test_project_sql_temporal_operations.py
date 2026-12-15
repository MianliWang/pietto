"""Q3 physical admission for temporal/UUID equality, ordering, grouping and DISTINCT."""

import json
import uuid

import _pietto_sql_emission as probe
import pytest


def _emitted(tmp_path, target, body, entry="table result:"):
    """The public emission document of `pietto.compiler.compile_sql`."""
    _, data = probe.temporal_case(tmp_path, target, body, entry=entry)
    return probe.decode_public(data)


def _blockers(document):
    return [(b["code"], b["subject"]["detail"]) for b in document["blockers"]]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_temporal_filters_compare_one_carrier_and_refuse_the_rest(tmp_path, target):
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
    for name, body in (
        ("mixed", "    from rows\n    where ts < d\n    select:\n        t = ts\n"),
        ("mixed_eq", "    from rows\n    where ts == d\n    select:\n        t = ts\n"),
    ):
        public = _emitted(tmp_path / name, target, body)
        assert public["status"] == "BLOCKED"
        assert _blockers(public) == [("PIE-B1003", "comparison_type_pair_not_admitted")]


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
    assert "SELECT DISTINCT " in public["sql"]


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
        public = probe.decode_public(data)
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
                "full_join_equality_outside_reviewed_int_domain",
            )
        ]


# Only the JOIN ports a relation reads restrict PostgreSQL FULL and both
# targets' CROSS JOINs beside a Timestamp or UUID field.
JOIN_READS = {
    "select_timestamp": (
        "full join r on rows.id == r.id",
        "    select:\n        b = r.ts\n",
    ),
    "where_uuid": (
        "cross join r",
        "    where r.u == rows.u\n    select:\n        a = rows.id\n",
    ),
    "group_date": (
        "full join r on rows.id == r.id",
        "    group by r.d\n    select:\n        k = r.d\n        n = count()\n",
    ),
    "window_timestamp": (
        "cross join r",
        "    select:\n        a = rows.id\n"
        "        n = row_number() window(partition by r.ts order by rows.id)\n",
    ),
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_full_and_cross_joins_admit_unread_temporal_and_uuid_fields(tmp_path, target):
    refused = [("PIE-B1003", "scalar_meaning_requires_field_projection")]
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
            f"    from rows\n    let r = rows\n    {join}\n" + tail,
            entry="query result:",
        )
        if target == "mysql" and join.startswith("full"):
            assert public["status"] == "VERIFIED", public["blockers"]
            assert " UNION ALL " in public["sql"]
            assert public["columns"][0]["nullable"] is True
            continue
        assert public["status"] == "BLOCKED", name
        assert _blockers(public) == refused, name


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
        assert _blockers(blocked) == [
            ("PIE-B1004", "logical_temporal_or_uuid_meaning_missing")
        ]
    explicit = document("Timestamp(6)")
    assert explicit["status"] == "VERIFIED"
    assert explicit["sql"] == default["sql"]
    assert explicit["columns"] == default["columns"]
