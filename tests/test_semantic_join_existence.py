"""Authored existence JOINs retain left occurrences and predicate dependencies,
through the public `pietto check`, `pietto check --project` and `pietto emit-sql`."""

from pathlib import Path
from collections.abc import Callable
import json
import re

import pytest

import _pietto_cli_public as cli_public
from _pietto_cli_public import emit_sql, run
from _pietto_project_join import _source
from _pietto_project_join_full import _two_current_globals_full, _unique_source
from _pietto_project_join_output import _tail_source
from _pietto_semantic_check import check, projections
from _pietto_semantic_join_facts import located
from _pietto_semantic_joins import JOIN_PREFIX
from pietto import cli
from pietto.parser_api import parse_source


type Row = tuple[int, int | None]
type Predicate = Callable[[int | None, int | None], bool | None]
type Span = tuple[str, str, int, int, int, int]


def _project_spans(root: Path, source: str) -> list[Span]:
    """`check --project` of the one-file project `root/project`, with full spans."""

    root.mkdir(parents=True, exist_ok=True)
    project = cli_public.project(root, {"main.pietto": source})
    result = run("check", "--project", str(project), "--format", "json")
    diagnostics = result.json["diagnostics"]
    errors = any(item["severity"] == "error" for item in diagnostics)
    assert result.code == int(errors) and result.err == b"", result
    return [
        (
            item["code"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
            item["location"]["end_line"],
            item["location"]["end_column"],
        )
        for item in diagnostics
    ]


def _project(root: Path, source: str) -> list[tuple[str, str, int, int]]:
    """`check --project` of a one-file project: (code, message, line, column)."""

    return [item[:4] for item in _project_spans(root, source)]


def _spans(source: str) -> list[Span]:
    """Single-file `check` of `main.pietto`, with full spans."""

    return [
        (
            item.code,
            item.message,
            item.location.line,
            item.location.column,
            item.location.end_line,
            item.location.end_column,
        )
        for item in check(source).diagnostics
    ]


def _sql(root: Path, source: str) -> str:
    """Single-file PostgreSQL `emit-sql` of `source`, which must succeed."""

    root.mkdir(parents=True, exist_ok=True)
    result = emit_sql(root, source, "postgres")
    assert result.code == 0 and result.err == b"", result
    return result.text


def _existence(kind: str, name: str, predicate: str) -> str:
    """The `where any(...)` filter that replaces a retired semi or anti JOIN."""
    negation = "not " if kind == "anti" else ""
    return f"where {negation}any({predicate} for {name} in {name})"


def _existence_source(predicate: str, kind: str) -> str:
    """`_source` with its JOIN of `r` replaced by an existence filter of `r`."""
    return _source(predicate).replace(
        f"    inner join r on {predicate}\n",
        f"    {_existence(kind, 'r', predicate)}\n",
    )


def _exists(kind: str) -> str:
    return "NOT EXISTS (" if kind == "anti" else "EXISTS ("


@pytest.mark.parametrize("kind", ("inner", "left", "cross", "right", "full"))
def test_old_kind_green_control(tmp_path: Path, kind: str) -> None:
    source = _source(None if kind == "cross" else "lhs.id == r.id", kind=kind)
    assert _project(tmp_path, source) == []


@pytest.mark.parametrize("kind", ("semi", "anti"))
@pytest.mark.parametrize("predicate", ("r.id == next_right.id", "Link(r, next_right)"))
def test_consumed_right_cannot_be_a_later_condition_source(
    tmp_path: Path, kind: str, predicate: str
) -> None:
    """The existence filter consumes `r`: a later ON that reads it is refused,
    while the filter's own predicate stays ready."""

    following = f"    let next_right = rhs\n    inner join next_right on {predicate}\n"
    source = _existence_source("lhs.id == r.id", kind).replace(
        "    select:\n", following + "    select:\n"
    )
    assert _project(tmp_path, source) == CONSUMED[predicate]


CONSUMED = {
    "r.id == next_right.id": [
        ("PIE-S2335", "JOIN ON reference is unknown: r.id", 14, 30)
    ],
    "Link(r, next_right)": [
        (
            "PIE-S2604",
            "Unavailable row argument for relationship Link parameter l",
            14,
            35,
        )
    ],
}


@pytest.mark.parametrize("kind", ("semi", "anti"))
@pytest.mark.parametrize("later_kind", ("inner", "right", "full"))
def test_following_join_keeps_left_and_its_new_right_without_resurrection(
    tmp_path: Path, kind: str, later_kind: str
) -> None:
    source = _existence_source("lhs.id == r.id", kind).replace(
        "    select:\n",
        "    let next_right = rhs\n"
        f"    {later_kind} join next_right on lhs.id == next_right.id\n    select:\n",
    )
    assert _project(tmp_path, source) == []
    if later_kind != "inner":
        emitted = emit_sql(tmp_path, source, "postgres")
        if later_kind == "full":
            # A single file emits no SEMI or ANTI JOIN before a FULL JOIN.
            assert emitted.code == 1 and b"PIE-S2385 warning" in emitted.err
            return
        # Before a RIGHT JOIN, the existence test still reads the left row.
        exists = b"NOT EXISTS" if kind == "anti" else b"EXISTS"
        assert emitted.code == 0 and emitted.err == b""
        assert b'RIGHT JOIN "rhs" AS "next_right" ON ' in emitted.out
        assert emitted.out.endswith(
            b"(" + exists + b' (SELECT 1 FROM "rhs" AS "_pietto_any_1" '
            b'WHERE "lhs"."id" = "_pietto_any_1"."id"));\n'
        )
        return
    # The later ON reads the retained left row and its own new right only.
    sql = _sql(tmp_path, source)
    assert 'ON "lhs"."id" = "next_right"."id"\n' in sql
    assert (
        _exists(kind) + 'SELECT 1 FROM "rhs" AS "_pietto_any_1" '
        'WHERE "lhs"."id" = "_pietto_any_1"."id");'
    ) in sql


# A JOIN-prefix `[not] any` is one hidden SEMI/ANTI JOIN, the only way left to
# reach the existence JOIN that `semi join`/`anti join` authored before S6: its
# output is the left row, so the left keys, FDs, grain and nulling carry over.
_LATER_JOIN = "    let later = rhs\n    cross join later\n"


def _prefix_existence(source: str, join: str, kind: str, predicate: str) -> str:
    """``source`` with the JOIN line ``join`` of `r` replaced by a JOIN-prefix
    existence filter of `r`, followed by a later JOIN."""
    assert source.count(join) == 1
    return source.replace(
        join, f"    {_existence(kind, 'r', predicate)}\n" + _LATER_JOIN
    )


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_prefix_any_keeps_left_keys_fds_and_grain_as_exact_images(
    tmp_path: Path, kind: str
) -> None:
    predicate = "lhs.key == r.key or lhs.allow_any"
    source = _prefix_existence(
        _unique_source("inner", predicate),
        f"    inner join r on {predicate}\n",
        kind,
        predicate,
    )
    assert _project(tmp_path, source) == []
    assert _exists(kind) in _sql(tmp_path, source)


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_prefix_any_keeps_prior_nulling_and_a_global_left_at_most_one(
    tmp_path: Path, kind: str
) -> None:
    chained = _source("Link(lhs, r)", kind="left").replace(
        "    let r = rhs\n    left join r on Link(lhs, r)\n",
        "    let mid = rhs\n    left join mid on Link(lhs, mid)\n"
        "    let nulled = lhs\n    left join nulled on Link(nulled, mid)\n"
        "    let r = rhs\n    inner join r on nulled.id == r.id\n",
    )
    source = _prefix_existence(
        chained, "    inner join r on nulled.id == r.id\n", kind, "nulled.id == r.id"
    )
    assert _project(tmp_path / "nulling", source) == []
    # A global left keeps at most one row, which the existence test may drop.
    source = _prefix_existence(
        _two_current_globals_full("        total = left_global.total\n"),
        "    full join r on False\n",
        kind,
        "False",
    )
    assert _project(tmp_path / "global", source) == []


def test_finite_bag_null_reference_and_metamorphics() -> None:
    import sqlite3

    def equality(left: int | None, right: int | None) -> bool | None:
        return None if left is None or right is None else left == right

    def existence(
        kind: str,
        left: tuple[Row, ...],
        right: tuple[int | None, ...],
        predicate: Predicate,
    ) -> tuple[Row, ...]:
        return tuple(
            row
            for row in left
            if any(predicate(row[1], value) is True for value in right)
            == (kind == "semi")
        )

    left = ((0, 1), (1, 1), (2, None))
    right = (1, 1, None)
    assert existence("semi", left, right, equality) == left[:2]
    assert existence("anti", left, right, equality) == left[2:]
    for kind in ("semi", "anti"):
        global_row = ((0, 5),)
        assert existence(kind, global_row, (), equality) == (
            () if kind == "semi" else global_row
        )
        assert existence(kind, global_row, (5, 5), equality) == (
            global_row if kind == "semi" else ()
        )
        assert existence(kind, (), right, equality) == ()
        assert existence(kind, left, (), equality) == (() if kind == "semi" else left)
        for predicate in (
            equality,
            lambda left_value, right_value: True,
            lambda left_value, right_value: False,
            lambda left_value, right_value: None,
            lambda left_value, right_value: left_value is None and right_value is None,
        ):
            retained = existence(kind, left, right, predicate)
            assert existence(kind, left, right * 3, predicate) == retained
            assert existence(kind, left * 2, right, predicate) == retained * 2
            assert existence(kind, retained, right, predicate) == retained
            semi = existence("semi", left, right, predicate)
            anti = existence("anti", left, right, predicate)
            assert tuple(sorted((*semi, *anti), key=lambda row: row[0])) == left
    # A TRUE and a FALSE match coexist: ANTI is not SEMI of the negated predicate.
    assert existence("anti", ((0, 1),), (1, 2), equality) == ()
    assert existence(
        "semi",
        ((0, 1),),
        (1, 2),
        lambda left_value, right_value: left_value != right_value,
    ) == ((0, 1),)
    assert (
        existence(
            "semi",
            left,
            right,
            lambda left_value, right_value: left_value is None and right_value is None,
        )
        == left[2:]
    )
    with sqlite3.connect(":memory:") as db:
        db.execute("create table l(occ integer, value integer)")
        db.execute("create table r(value integer)")
        db.executemany("insert into l values (?, ?)", left)
        db.executemany("insert into r values (?)", ((value,) for value in right))
        for kind, negation in (("semi", ""), ("anti", "not ")):
            observed = tuple(
                db.execute(
                    f"select occ, value from l where {negation}exists "
                    "(select 1 from r where l.value = r.value) order by occ"
                )
            )
            assert observed == existence(kind, left, right, equality)


@pytest.mark.parametrize("kind", ("semi", "anti"))
@pytest.mark.parametrize(
    "tail",
    (
        "let",
        "where",
        "group",
        "aggregate",
        "having",
        "window",
        "qualify",
        "select",
        "order",
    ),
)
def test_predicate_only_right_is_absent_from_every_later_tail_scope(
    tmp_path: Path, kind: str, tail: str
) -> None:
    replacement = {
        "let": "    select:\n        id = lhs.id\n",
        "where": "    select:\n        id = lhs.id\n",
        "group": "    group by:\n        r.id\n    select:\n        total = count()\n",
        "aggregate": "    select:\n        total = sum(r.id)\n",
        "having": "    select:\n        total = count()\n    having:\n        r.id > 0\n",
        "window": "    select:\n        rn = row_number() window(order by r.id)\n",
        "qualify": "    select:\n        id = lhs.id\n    qualify:\n        r.id > 0\n",
        "select": "    select:\n        id = r.id\n",
        "order": "    select:\n        id = lhs.id\n    order by:\n        r.id\n",
    }[tail]
    existence = f"    {_existence(kind, 'r', 'lhs.id == r.id')}\n"
    source = _existence_source("lhs.id == r.id", kind).split("    select:\n", 1)[0]
    if tail == "let":  # The relation's lets precede its one tail WHERE.
        source = source.replace(existence, "    let value = r.id\n" + existence)
    elif tail == "where":
        source = source.replace(existence, existence[:-1] + " and r.id > 0\n")
    # A GROUP BY key and an aggregate argument read r.id as every later
    # clause does, as in a single file.
    expected = {
        "let": [("PIE-S2102", "Unknown field: r.id", 12, 17)],
        "where": [
            ("PIE-S2102", "Unknown field: r.id", 12, 50 if kind == "anti" else 46)
        ],
        "group": [("PIE-S2102", "Unknown field: r.id", 14, 9)],
        "aggregate": [("PIE-S2102", "Unknown field: r.id", 14, 21)],
        "having": [("PIE-S2323", "`having` requires GROUP BY", 15, 5)],
        "window": [("PIE-S2102", "Unknown field: r.id", 14, 43)],
        "qualify": [
            (
                "PIE-S2331",
                "QUALIFY requires at least one selected or predicate window computation",
                15,
                5,
            ),
            ("PIE-S2332", "Unknown QUALIFY reference: r.id", 16, 9),
        ],
        "select": [("PIE-S2102", "Unknown field: r.id", 14, 14)],
        "order": [("PIE-S2102", "Unknown field: r.id", 16, 9)],
    }[tail]
    assert _project(tmp_path, source + replacement) == expected


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_self_use_keeps_binding_role_and_does_not_make_unqualified_field_ambiguous(
    tmp_path: Path, kind: str
) -> None:
    source = (
        _existence_source("lhs.id == r.id", kind)
        .replace("let r = rhs", "let r = lhs")
        .replace("id = lhs.id", "id = id")
    )
    assert _project(tmp_path, source) == []
    assert tuple(projections(source)["result"]) == ("id",)


@pytest.mark.parametrize("kind", ("semi", "anti"))
@pytest.mark.parametrize(
    "tail", ("row", "grouped", "global", "selected_window", "hidden_window")
)
@pytest.mark.parametrize("side", ("left", "right"))
def test_existing_completed_tails_in_both_roles_and_result_replay_join(
    tmp_path: Path, kind: str, tail: str, side: str
) -> None:
    source, field = _tail_source(tail)
    existence = _existence(kind, "r", "lhs.id == r.id")
    source = source.replace("    inner join r on lhs.id == r.id\n", "")
    if "    where adjusted > 0\n" in source:  # One tail WHERE follows the lets.
        source = source.replace(
            "    where adjusted > 0\n", f"    {existence} and adjusted > 0\n"
        )
    else:
        source = source.replace(
            "    let r = rhs\n", f"    let r = rhs\n    {existence}\n"
        )
    left, right, selected = (
        ("upstream", "rhs", f"upstream.{field}")
        if side == "left"
        else ("lhs", "upstream", "lhs.id")
    )
    source += f"""table result:
    from {left}
    let fresh = {right}
    {_existence(kind, "fresh", "True")}
    select:
        value = {selected}
table replay:
    from result
    select:
        value
query last:
    from replay
    let newest = lhs
    inner join newest on replay.value > 0
    select:
        value = replay.value
"""
    assert _project(tmp_path, source) == []


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_existing_left_fanout_remains_an_aggregate_risk(
    tmp_path: Path, kind: str
) -> None:
    source = (
        _source("True")
        .replace(
            "    select:\n",
            f"    let predicate_right = rhs\n    {_existence(kind, 'predicate_right', 'True')}\n    select:\n",
        )
        .replace("id = lhs.id", "total = sum(lhs.id)")
    )
    assert _project(tmp_path, source) == [
        (
            "PIE-S2333",
            "An aggregate "
            "may read rows repeated by JOIN r; match a unique key of r in `on`, "
            "use `any(...)` for an input that only filters rows, or aggregate in a "
            "separate query first; two-level route: group a first query by a unique key of each input the aggregate reads and by every other field that query selects, select an aggregate such as `count()` in it too, then aggregate in a second query that reads `from` it; to add a value once for each joined row instead, select `lines = count()` in that first query and sum the value times `lines`",
            16,
            17,
        )
    ]


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_right_dependency_cycle_blocks_owner_but_independent_branch_survives(
    tmp_path: Path, kind: str
) -> None:
    source = _existence_source("True", kind).replace(
        "query result:", "query independent:"
    )
    source += f"""table a:
    from lhs
    let dependency = b
    {_existence(kind, "dependency", "False")}
    select:
        id = lhs.id
table b:
    from a
    select:
        id
query dependent:
    from a
    select:
        id
"""
    column = 15 if kind == "anti" else 11
    # The read that closes the cycle reports it; a, b and dependent follow.
    assert _project(tmp_path, source) == [
        ("PIE-S2302", "Relation cycle detected: a -> b -> a", 18, column),
    ]


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_real_explicit_project_check_and_unchanged_json_shape(
    tmp_path: Path, kind: str
) -> None:
    project = cli_public.project(
        tmp_path, {"main.pietto": _existence_source("lhs.id == r.id", kind)}
    )
    result = run("check", "--project", str(project), "--format", "json")
    assert result.code == 0 and not result.err
    document = result.json
    assert document["ok"] and not document["diagnostics"]
    assert set(document) == {
        "schema_version",
        "command",
        "mode",
        "ok",
        "project",
        "inputs",
        "diagnostics",
        "cli_errors",
        "result",
    }


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_single_file_and_combined_ir_retain_existence_inputs(
    tmp_path: Path, kind: str
) -> None:
    # A tail existence filter is a scalar value of the row; before a later JOIN
    # it is the hidden SEMI/ANTI JOIN of that JOIN prefix (a semi/anti JOIN
    # before S6), which only a completed project admits.
    tail = _existence_source("True", kind)
    prefix = _prefix_existence(
        _source("True"), "    inner join r on True\n", kind, "True"
    )
    for name, source in (("tail", tail), ("prefix", prefix)):
        assert check(source).diagnostics == ()
        assert _exists(kind) in _sql(tmp_path / name, source)
        assert _project(tmp_path / name, source) == []


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_consumed_right_producer_failure_still_blocks_even_constant_condition(
    tmp_path: Path, kind: str
) -> None:
    source = (
        _existence_source("False", kind)
        .replace(
            "query result:\n",
            "table broken:\n    from rhs\n    select:\n        bad = missing\nquery result:\n",
        )
        .replace("let r = rhs", "let r = broken")
    )
    source += "query valid:\n    from lhs\n    select:\n        id\n"
    assert _project(tmp_path, source) == [
        # The ANY over the failed producer follows its error.
        ("PIE-S2102", "Unknown field: missing", 12, 15),
    ]


@pytest.mark.parametrize("kind", ("semi", "anti"))
@pytest.mark.parametrize("value,ok", (("True", True), ("1", False)))
def test_changed_right_producer_rebuilds_operative_type_evidence(
    tmp_path: Path, kind: str, value: str, ok: bool
) -> None:
    source = (
        _source("True")
        .replace("query result:", "table upstream:")
        .replace("id = lhs.id", f"flag = {value}")
    )
    source += f"query result:\n    from lhs\n    let r = upstream\n    {_existence(kind, 'r', 'r.flag')}\n    select:\n        id = lhs.id\n"
    # The predicate is typed by the completed producer's `flag`, not its source.
    assert _project(tmp_path, source) == (
        []
        if ok
        else [
            (
                "PIE-S2202",
                "Expected Bool expression in ANY; a condition is a test: write `r.flag != 0`",
                18,
                19 if kind == "anti" else 15,
            )
        ]
    )


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_duplicate_binding_name_is_not_reusable_after_existence(
    tmp_path: Path, kind: str
) -> None:
    source = _existence_source("True", kind).replace(
        "    select:\n",
        "    let r = rhs\n    inner join r on True\n    select:\n",
    )
    assert parse_source(source).diagnostics == ()
    assert _project(tmp_path, source) == [
        ("PIE-S2604", "Duplicate query local name: r", 13, 5)
    ]


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_legacy_flat_remains_at_its_existing_public_boundary(
    tmp_path: Path, kind: str
) -> None:
    project = cli_public.project(
        tmp_path,
        {"main.pietto": _existence_source("True", kind)},
        config='schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n',
    )
    # A legacy flat project has no any(...) in the current syntax: a tail any
    # value is one PIE-S2334 at the any(...).
    result = run("check", "--project", str(project), "--format", "json")
    assert result.code == 1
    document = result.json
    column = 11 if kind == "semi" else 15
    assert (document["ok"], document["diagnostics"]) == (
        False,
        [
            {
                "code": "PIE-S2334",
                "severity": "error",
                "message": "any(...): a schema_version = 1 project has no any(...) "
                "in the current syntax; set schema_version = 2 to check it.",
                "location": {
                    "path": "main.pietto",
                    "line": 12,
                    "column": column,
                    "end_line": 12,
                    "end_column": column + 20,
                },
                "suggestion": None,
                "related_locations": [],
            }
        ],
    )


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_package_root_does_not_admit_existence_sources(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 3\n[package]\npath = "pkg"\nnamespace = "test"\nname = "example"\nversion = "1.0.0"\nsha256 = "'
        + "a" * 64
        + '"\n'
    )
    (tmp_path / "main.pietto").write_text(_existence_source("True", kind))
    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 2
    captured = capsys.readouterr()
    assert not captured.err
    assert not json.loads(captured.out)["ok"]


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_later_predicate_join_uses_retained_left_and_new_right(
    tmp_path: Path, kind: str
) -> None:
    source = _existence_source("True", kind).replace(
        "    select:\n",
        "    let next_right = rhs\n    inner join next_right on Link(lhs, next_right)\n    select:\n",
    )
    source += "        other = next_right.id\n"
    assert _project(tmp_path, source) == []
    sql = _sql(tmp_path, source)
    assert (
        'SELECT\n    "lhs"."id" AS "id",\n    "next_right"."id" AS "other"\nFROM' in sql
    )


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_prefix_existence_of_the_left_relation_then_a_join_completes(
    tmp_path: Path, kind: str
) -> None:
    """An existence filter over the FROM relation itself, then a later JOIN,
    keeps each role: the later ON reads the retained left row."""

    source = _existence_source("lhs.id == r.id", kind).replace(
        "let r = rhs", "let r = lhs"
    )
    source = source.replace(
        "    select:\n",
        "    let next_right = rhs\n    inner join next_right on lhs.id == next_right.id\n    select:\n",
    )
    assert _project(tmp_path, source) == []
    assert _exists(kind) in _sql(tmp_path, source)


@pytest.mark.parametrize("negation", ("", "not "), ids=("semi", "anti"))
def test_single_file_existence_binding_is_read_only_by_its_own_on(
    negation: str,
) -> None:
    """The hidden SEMI/ANTI JOIN of a JOIN-prefix `any` binds its input under a
    generated name only its own ON reads; the binder's name reaches nothing."""
    source = (
        JOIN_PREFIX + "query q:\n    from orders\n    let s = customers\n"
        f"    where {negation}any(s.id == orders.customer_id for s in s)\n"
        "    let r = regions\n"
        '    inner join r on r.id == s.region_id and r.label != ""\n'
        "    select:\n        n = s.name\n        name\n        label\n"
    )
    # The tail row holds no field of s, so a bare `name` is no binding read.
    assert located(check(source, "joins.pietto").diagnostics) == SINGLE_FILE_BINDING


SINGLE_FILE_BINDING = [
    ("PIE-S2335", "JOIN ON reference is unknown: s.region_id", 23, 29),
    ("PIE-S2102", "Unknown field: s.name", 25, 13),
    ("PIE-S2102", "Unknown field: name", 26, 9),
]


_ANY_SOURCE = """shape Order:
    id: Int
    customer_id: Int | None
shape Customer:
    id: Int
    floor: Int
    active: Bool | None
source orders: Order = postgres.table("shop.orders")
source customers: Customer = postgres.table("shop.customers")
relationship OrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id and customer.active
"""


def _any_check(body: str) -> list[tuple[str, str, int, int]]:
    """Single-file `check` of `_ANY_SOURCE + body`."""
    return located(check(_ANY_SOURCE + body, "any.pietto").diagnostics)


def _any_sql(root: Path, body: str) -> str:
    """Single-file PostgreSQL SQL of `_ANY_SOURCE + body`, which checks clean."""
    assert _any_check(body) == []
    return _sql(root, _ANY_SOURCE + body)


@pytest.mark.parametrize("negative", (False, True))
def test_any_generator_uses_exact_hidden_occurrence_and_keeps_authored_provenance(
    tmp_path: Path, negative: bool
) -> None:
    body = (
        "query q:\n    from orders\n    where "
        + ("not " if negative else "")
        + "any(OrderCustomer(orders, buyer) for buyer in customers)\n    let next = customers\n    cross join next\n    select:\n        id = orders.id\n"
    )
    sql = _any_sql(tmp_path, body)
    assert _exists("anti" if negative else "semi") in sql
    assert 'SELECT\n    "orders"."id" AS "id"\nFROM' in sql


def test_repeated_any_binder_names_are_independent_and_do_not_leak(
    tmp_path: Path,
) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    from orders
    where any(OrderCustomer(orders, buyer) for buyer in customers) and not any(OrderCustomer(orders, buyer) for buyer in customers)
    select:
        id = orders.id
""",
    )
    assert "NOT EXISTS (" in sql and sql.count("EXISTS (") == 2
    leaked = _any_check("""query q:
    from orders
    where any(OrderCustomer(orders, buyer) for buyer in customers)
    select:
        id = buyer.id
""")
    assert [(code, message) for code, message, *_ in leaked] == [
        ("PIE-S2102", "Unknown field: buyer.id")
    ]


def test_any_local_binding_shadows_outer_binding_only_inside_body(
    tmp_path: Path,
) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    from orders
    where any(orders.id > 0 for orders in orders)
    select:
        id = orders.id
""",
    )
    assert "EXISTS (" in sql


def test_any_tail_captures_checked_scalar_let_in_its_declared_scope(
    tmp_path: Path,
) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    from orders
    let floor = orders.id
    where any(buyer.id > floor for buyer in customers)
    select:
        id = orders.id
""",
    )
    assert "EXISTS (" in sql


def test_any_between_joins_captures_the_actual_nullable_prefix(tmp_path: Path) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    from orders
    let buyer = customers
    left join buyer on OrderCustomer(orders, buyer)
    where any(other.id == buyer.id for other in customers)
    let last = customers
    right join last on last.id == orders.id
    select:
        id = last.id
""",
    )
    assert "EXISTS (" in sql and "RIGHT JOIN" in sql


def test_any_target_requires_an_existing_relation_and_generates_no_output() -> None:
    diagnostics = _any_check("""query q:
    from orders
    where any(buyer.id > 0 for buyer in missing)
    select:
        id = orders.id
""")
    assert [(code, message) for code, message, *_ in diagnostics] == [
        ("PIE-S2301", "Unknown or unavailable ANY relation: missing")
    ]


def _placed_any(where: str, *, before_join: bool, alias: str = "") -> str:
    """Query `q` with `where` before its JOIN (a hidden input) or at its tail."""
    join = "    let next = customers\n    cross join next\n"
    body = where + join if before_join else join + where
    return (
        f"query q:\n{alias}    from orders\n{body}    select:\n        id = orders.id\n"
    )


@pytest.mark.parametrize("negation", ("", "not "))
@pytest.mark.parametrize(
    ("iterable", "alias"),
    (
        pytest.param("customers", "", id="relation"),
        pytest.param("buyers", "    let buyers = customers\n", id="alias"),
    ),
)
@pytest.mark.parametrize("before_join", (True, False))
def test_any_binder_hides_a_nested_iterable_of_its_name_also_when_lowered(
    before_join: bool, iterable: str, alias: str, negation: str
) -> None:
    where = f"    where {negation}any(any(True for other in {iterable}) for {iterable} in orders)\n"
    line = 14 + bool(alias) + (0 if before_join else 2)
    assert _any_check(_placed_any(where, before_join=before_join, alias=alias)) == [
        (
            "PIE-S2301",
            f"Unknown or unavailable ANY relation: {iterable}",
            line,
            37 + len(negation),
        )
    ]


@pytest.mark.parametrize("before_join", (True, False))
def test_any_binder_does_not_hide_a_nested_alias_of_a_relation_of_its_name(
    tmp_path: Path, before_join: bool
) -> None:
    where = "    where any(any(other.id == customers.id for other in buyers) for customers in orders)\n"
    sql = _any_sql(
        tmp_path,
        _placed_any(
            where, before_join=before_join, alias="    let buyers = customers\n"
        ),
    )
    # The nested ANY iterates the alias's relation, bound under its own name.
    assert re.search(
        r'EXISTS \(SELECT 1 FROM "shop"\."customers" AS "(\w+)" WHERE "\1"\."id" = ',
        sql,
    )


def test_any_tail_let_capture_keeps_existing_inline_expansion_limit() -> None:
    # Each let doubles its expansion: the last one passes the 100,000-node limit.
    lets = "    let floor0 = orders.id + 1\n" + "".join(
        f"    let floor{n} = floor{n - 1} + floor{n - 1}\n" for n in range(1, 18)
    )
    diagnostics = _any_check(
        "query q:\n    from orders\n"
        + lets
        + "    where any(buyer.id > floor17 for buyer in customers)\n"
        "    select:\n        id = orders.id\n"
    )
    assert [code for code, *_ in diagnostics] == ["PIE-S2328"]


def test_any_iterable_name_and_repeated_local_binders_do_not_reserve_outer_scalar_lets(
    tmp_path: Path,
) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    from orders
    let customers = orders.id
    let buyer = orders.id + 1
    where any(buyer.id > customers for buyer in customers) and not any(buyer.id < customers for buyer in customers)
    select:
        captured = customers
        outer_buyer = buyer
""",
    )
    assert "NOT EXISTS (" in sql and sql.count("EXISTS (") == 2


def test_any_internal_binding_cannot_capture_an_authored_alias(tmp_path: Path) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    let _pietto_any_1 = orders
    from _pietto_any_1
    where any(OrderCustomer(_pietto_any_1, buyer) for buyer in customers)
    select:
        id = _pietto_any_1.id
""",
    )
    assert "EXISTS (" in sql


def test_any_between_joins_cannot_read_a_future_binding() -> None:
    diagnostics = _any_check("""query q:
    from orders
    where any(candidate.id == later.id for candidate in customers)
    let later = customers
    left join later on later.id == orders.id
    select:
        id = orders.id
""")
    assert [(code, message) for code, message, *_ in diagnostics] == [
        ("PIE-S2335", "JOIN ON reference is forward: later.id")
    ]


@pytest.mark.parametrize(
    ("condition", "code", "message", "column"),
    (
        (
            "not any(buyer for buyer in customers)",
            "PIE-S2335",
            "JOIN ON reference is unknown: buyer",
            19,
        ),
        (
            "any(buyer.missing == 1 for buyer in customers)",
            "PIE-S2335",
            "JOIN ON reference is unknown: buyer.missing",
            15,
        ),
        (
            "any(id == 1 for buyer in customers)",
            "PIE-S2335",
            "JOIN ON reference is ambiguous: id; write orders.id or buyer.id",
            15,
        ),
        # The binder hides the FROM input's name, so no spelling picks either.
        (
            "any(id == 1 for orders in customers)",
            "PIE-S2335",
            "JOIN ON reference is ambiguous: id",
            15,
        ),
        (
            "any(any(o.id == buyer.missing for o in orders) for buyer in customers)",
            "PIE-S2102",
            "Unknown or unavailable field in ANY predicate: buyer.missing",
            27,
        ),
    ),
)
def test_any_before_a_later_join_names_its_binder_as_written(
    condition: str, code: str, message: str, column: int
) -> None:
    # The hidden JOIN binds the rows under a generated name, never shown.
    assert _any_check(
        f"query q:\n    from orders\n    where {condition}\n"
        "    let next = customers\n    cross join next\n"
        "    select:\n        id = orders.id\n"
    ) == [(code, message, 14, column)]


# Before: an `any(...)` that read a field of a FROM row of unknown type passed
# check, and lowering it failed (PIE-I1000); one whose generator row is of
# unknown type keeps its one PIE-S2334.
@pytest.mark.parametrize(
    ("orders", "expected"),
    (
        (
            "orders: Ord",
            (
                "PIE-S2102",
                "Unknown or unavailable field in ANY predicate: items.id",
                28,
            ),
        ),
        ("orders", ("PIE-S2334", "ANY over orders requires known input fields.", 46)),
    ),
)
def test_any_never_reads_a_field_of_a_from_row_of_unknown_type(
    orders: str, expected: tuple[str, str, int]
) -> None:
    diagnostics = check(
        "shape Ord:\n    id: Int\n    item_id: Int\n"
        'source items = postgres.table("items")\n'
        f'source {orders} = postgres.table("orders")\n'
        "table w:\n    from items\n"
        "    where any(o.item_id == items.id for o in orders)\n"
        "    select:\n        id\n",
        "any.pietto",
    ).diagnostics
    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in diagnostics
        if item.severity == "error"
    ] == [(expected[0], expected[1], 8, expected[2])]


# Before: an `any(...)` that read an output of no type, such as `x = None`,
# passed check, and lowering it failed (PIE-I1000); one that reads only typed
# outputs of that relation is lowered.
@pytest.mark.parametrize(
    ("predicate", "column"),
    (
        ("o.x == items.id", 15),
        ("o.id == items.id and o.x is None", 36),
        ("o.id == items.id", None),
    ),
    ids=("compared", "null-test", "typed"),
)
def test_any_never_reads_an_output_of_no_type(
    tmp_path: Path, predicate: str, column: int | None
) -> None:
    source = (
        "shape Row:\n    id: Int\n"
        'source items: Row = postgres.table("items")\n'
        "table t:\n    from items\n    select:\n        id\n        x = None\n"
        f"table q:\n    from items\n    where any({predicate} for o in t)\n"
        "    select:\n        id\n"
    )
    assert located(check(source, "any.pietto").diagnostics) == (
        []
        if column is None
        else [
            (
                "PIE-S2102",
                "Unknown or unavailable field in ANY predicate: o.x",
                11,
                column,
            )
        ]
    )
    if column is None:
        assert "EXISTS (" in _sql(tmp_path, source)


@pytest.mark.parametrize(
    ("relations", "expected"),
    (
        (
            "table t:\n    from items\n    select:\n        id\n"
            "        x = nosuch + 1\n",
            [("PIE-S2102", "Unknown field: nosuch", 9)],
        ),
        (
            "table t:\n    from items\n    select:\n        id\n        x = cat * 2\n",
            [
                (
                    "PIE-S2105",
                    "Invalid operands for operator *: expected numeric operands; write `concat(cat, cat)`",
                    9,
                )
            ],
        ),
        (
            "table t:\n    from t\n    select:\n        id\n        x = id\n",
            [("PIE-S2302", "Relation cycle detected: t -> t", 6)],
        ),
    ),
    ids=("unknown-field", "invalid-operands", "cycle"),
)
def test_any_adds_no_error_for_an_output_whose_own_error_is_reported(
    relations: str, expected: list[tuple[str, str, int]]
) -> None:
    diagnostics = check(
        "shape Row:\n    id: Int\n    cat: Text\n"
        'source items: Row = postgres.table("items")\n'
        + relations
        + "table q:\n    from items\n    where any(o.x == items.id for o in t)\n"
        "    select:\n        id\n",
        "any.pietto",
    ).diagnostics
    assert [
        (item.code, item.message, item.location.line)
        for item in diagnostics
        if item.severity == "error"
    ] == expected


@pytest.mark.parametrize("relationship", (False, True))
def test_any_local_binder_does_not_rename_same_named_callable(
    tmp_path: Path, relationship: bool
) -> None:
    declaration = (
        "relationship buyer(order: Order, customer: Customer):\n    order.customer_id == customer.id\n"
        if relationship
        else "def buyer(x: Int) -> Bool | None: return x > 0\n"
    )
    call = "buyer(orders, buyer)" if relationship else "buyer(buyer.id)"
    sql = _any_sql(
        tmp_path,
        declaration
        + "query q:\n    from orders\n    where any("
        + call
        + " for buyer in customers)\n    select:\n        id = orders.id\n",
    )
    assert "EXISTS (" in sql


def test_any_value_select_keeps_outer_row_and_exact_capture_occurrences(
    tmp_path: Path,
) -> None:
    body = """query q:
    from orders
    select:
        matched = any(OrderCustomer(orders, buyer) for buyer in customers)
"""
    assert "EXISTS (" in _any_sql(tmp_path, body)
    (matched,) = projections(_ANY_SOURCE + body, "any.pietto")["q"].values()
    assert (matched.name, matched.type.name, matched.type.nullability) == (
        "matched",
        "Bool",
        "non_null",
    )


def test_any_value_on_uses_target_and_exact_pre_match_nullability(
    tmp_path: Path,
) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    from orders
    let first = customers
    left join first on orders.customer_id == first.id
    let second = customers
    left join second on any(candidate.id == first.id and candidate.id == second.id for candidate in customers)
    select:
        id = orders.id
""",
    )
    assert "EXISTS (" in sql


def test_any_value_nested_binders_shadow_independently_and_capture_parent_identity(
    tmp_path: Path,
) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    from orders
    select:
        matched = any(any(other.id == buyer.id and other.id == orders.id for other in customers) for buyer in customers)
        shadowed = any(any(buyer.id > 0 for buyer in orders) for buyer in customers)
""",
    )
    assert sql.count("EXISTS (") == 4


_SHADOW_HEAD = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
query result:
"""
_NESTED = "any(any(True for nested_row in {inner}) for {outer} in rows)"
_ALIAS = "    let candidates = rows\n    from rows\n"
_UNKNOWN = "Unknown relation: {}"
_UNAVAILABLE = "Unknown or unavailable ANY relation: {}"
# A WHERE before a later JOIN: its ANY is lowered to a hidden SEMI/ANTI input.
_JOIN_AFTER_WHERE = "\n    let next = rows\n    cross join next\n    select rows.id"


def _lowered_unknown(name: str, line: int, inner: tuple[int, int]) -> list[Span]:
    """A project's refusal of an unknown nested ANY relation in a lowered WHERE
    ANY (inner is the nested ANY's column span on `line`), as in any other
    WHERE: neither the nested ANY's unavailable input, nor the hidden SEMI/ANTI
    input, nor the later JOIN that its failure blocks adds a diagnostic."""

    read = (line, inner[0], line, inner[1])
    return [("PIE-S2301", _UNKNOWN.format(name), *read)]


@pytest.mark.parametrize(
    ("body", "project", "single_file"),
    (
        pytest.param(
            _ALIAS
            + "    select found = "
            + _NESTED.format(inner="candidates", outer="candidates"),
            [
                ("PIE-S2301", _UNKNOWN.format("candidates"), 7, 24, 7, 62),
            ],
            [("PIE-S2301", _UNAVAILABLE.format("candidates"), 7, 51, 7, 61)],
            id="let_alias",
        ),
        pytest.param(
            _ALIAS
            + "    where "
            + _NESTED.format(inner="candidates", outer="candidates")
            + "\n    select rows.id",
            [
                ("PIE-S2301", _UNKNOWN.format("candidates"), 7, 15, 7, 53),
            ],
            [("PIE-S2301", _UNAVAILABLE.format("candidates"), 7, 42, 7, 52)],
            id="where_let_alias",
        ),
        pytest.param(
            "    from rows\n    select found = "
            + _NESTED.format(inner="rows", outer="rows"),
            [
                ("PIE-S2301", _UNKNOWN.format("rows"), 6, 24, 6, 56),
            ],
            [("PIE-S2301", _UNAVAILABLE.format("rows"), 6, 51, 6, 55)],
            id="module_relation",
        ),
        pytest.param(
            _ALIAS
            + "    select found = "
            + _NESTED.format(inner="candidates", outer="other"),
            [],
            [],
            id="unshadowed_let_alias",
        ),
        pytest.param(
            _ALIAS
            + "    select found = "
            + _NESTED.format(inner="candidates", outer="rows"),
            [],
            [],
            id="let_alias_of_the_binder_name",
        ),
        pytest.param(
            _ALIAS
            + "    where "
            + _NESTED.format(inner="candidates", outer="candidates")
            + _JOIN_AFTER_WHERE,
            _lowered_unknown("candidates", 7, (15, 53)),
            [("PIE-S2301", _UNAVAILABLE.format("candidates"), 7, 42, 7, 52)],
            id="prefix_let_alias",
        ),
        pytest.param(
            "    from rows\n    where "
            + _NESTED.format(inner="rows", outer="rows")
            + _JOIN_AFTER_WHERE,
            _lowered_unknown("rows", 6, (15, 47)),
            [("PIE-S2301", _UNAVAILABLE.format("rows"), 6, 42, 6, 46)],
            id="prefix_module_relation",
        ),
        pytest.param(
            "    from rows\n    where not "
            + _NESTED.format(inner="rows", outer="rows")
            + _JOIN_AFTER_WHERE,
            _lowered_unknown("rows", 6, (19, 51)),
            [("PIE-S2301", _UNAVAILABLE.format("rows"), 6, 46, 6, 50)],
            id="prefix_not_module_relation",
        ),
        pytest.param(
            _ALIAS
            + "    where "
            + _NESTED.format(inner="candidates", outer="rows")
            + _JOIN_AFTER_WHERE,
            [],
            [],
            id="prefix_let_alias_of_the_binder_name",
        ),
    ),
)
def test_any_binder_hides_its_name_from_nested_iterables_in_both_modes(
    tmp_path: Path, body: str, project: list[Span], single_file: list[Span]
) -> None:
    """An enclosing binder hides the relations of its name, let aliases included,
    also from a WHERE ANY lowered to a hidden input; it compares the iterable's
    name as written, so an alias of the relation it names is not hidden."""

    source = _SHADOW_HEAD + body + "\n"
    assert (_project_spans(tmp_path, source), _spans(source)) == (
        project,
        single_file,
    )


def test_every_any_body_is_checked_even_when_let_value_is_unused() -> None:
    assert any(
        code == "PIE-S2102" and "missing" in message
        for code, message, *_ in _any_check("""query q:
    from orders
    let unused = any(candidate.missing > 0 for candidate in customers)
    select:
        id = orders.id
""")
    )


def test_def_cannot_discard_an_any_argument() -> None:
    diagnostics = _any_check("""def Ignore(value: Bool) -> Bool:
    return True
query q:
    from orders
    select:
        ok = Ignore(any(OrderCustomer(orders, candidate) for candidate in customers))
""")
    assert [code for code, *_ in diagnostics] == ["PIE-S2397"]


def test_scalar_wrapper_duplicates_any_occurrences_without_losing_authored_origin(
    tmp_path: Path,
) -> None:
    sql = _any_sql(
        tmp_path,
        """def Twice(value: Bool) -> Bool | None:
    return value and value
query q:
    from orders
    select:
        ok = Twice(any(OrderCustomer(orders, candidate) for candidate in customers))
""",
    )
    assert sql.count("EXISTS (") == 2


def test_any_iterable_dependencies_include_cycles_and_unused_let_reads() -> None:
    assert any(
        code == "PIE-S2302"
        for code, *_ in _any_check("""table first:
    from orders
    let unused = any(candidate.id > 0 for candidate in second)
    select:
        id = orders.id
table second:
    from orders
    select:
        ok = any(candidate.id > 0 for candidate in first)
""")
    )


def test_any_on_cannot_capture_future_or_hidden_inputs() -> None:
    for hidden in (False, True):
        body = (
            "query q:\n    from orders\n    let first = customers\n    where any(orders.id == first.id for first in first)\n    select:\n        ok = any(candidate.id == first.id for candidate in customers)\n"
            if hidden
            else "query q:\n    from orders\n    let first = customers\n    inner join first on any(candidate.id == later.id for candidate in customers)\n    let later = customers\n    cross join later\n    select:\n        id = orders.id\n"
        )
        assert any(code == "PIE-S2102" for code, *_ in _any_check(body))


def test_any_scalar_let_capture_retains_declared_scope_under_local_shadow(
    tmp_path: Path,
) -> None:
    sql = _any_sql(
        tmp_path,
        """query q:
    from orders
    let floor = orders.id + 1
    select:
        ok = any(orders.floor > floor for orders in customers)
""",
    )
    assert "EXISTS (" in sql


@pytest.mark.parametrize("reference", ("accepted", "later"))
@pytest.mark.parametrize("wrapped", (False, True))
def test_any_in_let_preserves_previous_binding_only_scope(
    reference: str, wrapped: bool
) -> None:
    prefix = "def Identity(value: Bool) -> Bool:\n    return value\n" if wrapped else ""
    expression = f"any({reference} for candidate in customers)"
    if wrapped:
        expression = f"Identity({expression})"
    assert any(
        code == "PIE-S2330" and reference in message
        for code, message, *_ in _any_check(
            prefix
            + "query q:\n    from orders\n    let accepted = "
            + expression
            + "\n    let later = True\n    select:\n        id = orders.id\n"
        )
    )


_AGGREGATE_ANY_SOURCE = """shape Row:
    id: Int

source rows: Row = postgres.table("rows")

query result:
    from rows
"""
_JOINED = "    let other = rows\n    inner join other on rows.id == other.id\n"


@pytest.mark.parametrize(
    ("bindings", "predicate", "columns"),
    (
        ("    let ticket = rows.id\n", "ticket", [(15, 21), (49, 55)]),
        (
            _JOINED + "    let amount = rows.id + 1\n    let ticket = amount\n",
            "ticket",
            [(15, 21), (49, 55)],
        ),
        ("", "rows.id", [(15, 22), (50, 57)]),
        ("    let ticket = rows.id != 0\n", "ticket", []),
    ),
)
def test_project_window_keeps_each_any_predicate_span(
    tmp_path: Path, bindings: str, predicate: str, columns: list[tuple[int, int]]
) -> None:
    prefix = _AGGREGATE_ANY_SOURCE + bindings
    line = prefix.count("\n") + 1
    source = (
        prefix
        + f"    where any({predicate} for a in rows) and not any({predicate} for b in rows)\n"
        "    select rows.id, n = sum(rows.id * 2) window()\n"
    )
    message = f"Expected Bool expression in ANY; a condition is a test: write `{predicate} != 0`"
    assert _project_spans(tmp_path, source) == [
        ("PIE-S2202", message, line, start, line, end) for start, end in columns
    ]


def test_window_any_tests_share_the_row_of_a_valid_join(tmp_path: Path) -> None:
    tail = (
        "    where not any(other.id for a in rows) and any(rows.id for b in rows)\n"
        "    select rows.id, n = sum(rows.id * 2) window()\n"
    )
    source = _AGGREGATE_ANY_SOURCE + _JOINED + tail
    message = "Expected Bool expression in ANY; a condition is a test: write"
    assert _project_spans(tmp_path, source) == [
        ("PIE-S2202", f"{message} `other.id != 0`", 10, 19, 10, 27),
        ("PIE-S2202", f"{message} `rows.id != 0`", 10, 51, 10, 58),
    ]
    # A failed JOIN leaves neither test an outer row to read.
    failed = source.replace("on rows.id == other.id", "on rows.id")
    assert _project_spans(tmp_path, failed) == [
        (
            "PIE-S2202",
            "Expected Bool expression in JOIN ON; a condition is a test: write `rows.id != 0`",
            9,
            25,
            9,
            32,
        )
    ]


def test_project_any_tests_before_a_join_are_independent(tmp_path: Path) -> None:
    source = (
        _AGGREGATE_ANY_SOURCE
        + "    where any(rows.id for a in rows) and not any(rows.id for b in rows)\n"
        + _JOINED
        + "    select rows.id\n"
    )
    message = (
        "Expected Bool expression in ANY; a condition is a test: write `rows.id != 0`"
    )
    expected = [
        ("PIE-S2202", message, 8, 15, 8, 22),
        ("PIE-S2202", message, 8, 50, 8, 57),
    ]
    assert _project_spans(tmp_path, source) == expected
    # The JOIN cannot type its own read of the failed filter's row.
    failed = source.replace("on rows.id == other.id", "on rows.id")
    assert _project_spans(tmp_path, failed) == expected


@pytest.mark.parametrize(
    ("body", "span"),
    (
        pytest.param(
            "    select found = any(count() is None for candidate in rows)\n",
            (8, 24, 8, 39),
            id="select_is_none",
        ),
        pytest.param(
            "    select found = any(count() > 0 for candidate in rows)\n",
            (8, 24, 8, 35),
            id="select_comparison",
        ),
        pytest.param(
            "    where not any(min(candidate.id) is None for candidate in rows)\n"
            "    select:\n        id = rows.id\n",
            (8, 19, 8, 44),
            id="where",
        ),
        pytest.param(
            "    where any(count() > 0 for candidate in rows)\n"
            + _JOINED
            + "    select rows.id\n",
            (8, 15, 8, 26),
            id="before_join",
        ),
        pytest.param(
            "    let flag = any(count() > 0 for candidate in rows)\n"
            "    select:\n        id = rows.id\n        ok = flag\n",
            (8, 20, 8, 31),
            id="let",
        ),
        pytest.param(
            "    select found = any(candidate.id > 0 and any("
            "count_distinct(inner.id) > 1 for inner in rows) for candidate in rows)\n",
            (8, 49, 8, 77),
            id="nested",
        ),
        # The rejected ON reports its own error alone, without a temporary
        # admission text.
        pytest.param(
            "    let other = rows\n"
            "    inner join other on any(count() > 0 for candidate in rows)\n"
            "    select:\n        id = rows.id\n",
            (9, 29, 9, 40),
            id="on",
        ),
        pytest.param(
            _JOINED + "    where any(count() > 0 for candidate in rows)\n"
            "    select:\n        id = rows.id\n",
            (10, 15, 10, 26),
            id="joined_where",
        ),
        pytest.param(
            _JOINED + "    select:\n        id = rows.id\n"
            "        found = any(count() > 0 for candidate in rows)\n",
            (12, 21, 12, 32),
            id="joined_select",
        ),
        pytest.param(
            "    select found = any(candidate.id > 0 for candidate in rows)\n",
            None,
            id="control",
        ),
    ),
)
def test_project_any_predicate_refuses_an_aggregate_as_a_single_file_does(
    tmp_path: Path, body: str, span: tuple[int, int, int, int] | None
) -> None:
    source = _AGGREGATE_ANY_SOURCE + body
    expected = (
        []
        if span is None
        else [
            (
                "PIE-S2335",
                "Aggregate expressions are unavailable in ANY predicates.",
                *span,
            )
        ]
    )
    assert _spans(source) == expected
    assert _project_spans(tmp_path, source) == expected


_ANY_READ_SOURCE = """shape Row:
    id: Int
    price: Int
shape Ord:
    id: Int
    price: Int
    qty: Int
source items: Row = postgres.table("items")
source orders: Ord = postgres.table("orders")
query q:
    from items
"""
_PRICE = "Ambiguous field in ANY predicate: price; write items.price or o.price"


@pytest.mark.parametrize(
    ("tail", "expected"),
    (
        pytest.param(
            "    where any(o.price == price for o in orders)\n    select:\n        id\n",
            [("PIE-S2102", _PRICE, 12, 26)],
            id="ambiguous_where",
        ),
        pytest.param(
            "    select:\n        id\n"
            "        f = any(o.price == price for o in orders)\n",
            [("PIE-S2102", _PRICE, 14, 28)],
            id="ambiguous_select",
        ),
        pytest.param(
            "    let f = any(o.price == price for o in orders)\n"
            "    select:\n        id\n        f\n",
            [("PIE-S2102", _PRICE, 12, 28)],
            id="ambiguous_let",
        ),
        pytest.param(
            "    where any(o.nosuch == items.id for o in orders)\n"
            "    select:\n        id\n",
            [
                (
                    "PIE-S2102",
                    "Unknown or unavailable field in ANY predicate: o.nosuch",
                    12,
                    15,
                )
            ],
            id="unknown_field",
        ),
        pytest.param(
            "    where any(qty == 1 for o in orders)\n    select:\n        id\n",
            [],
            id="generator_only_bare_name",
        ),
        pytest.param(
            "    let d = orders\n    inner join d on items.id == d.id\n"
            "    where any(qty == 1 for o in orders)\n    select a = items.id\n",
            [
                (
                    "PIE-S2102",
                    "Ambiguous field in ANY predicate: qty; write d.qty or o.qty",
                    14,
                    15,
                )
            ],
            id="joined_and_generator",
        ),
    ),
)
def test_a_project_any_read_resolves_bare_names_as_a_single_file_does(
    tmp_path: Path,
    tail: str,
    expected: list[tuple[str, str, int, int]],
) -> None:
    # A bare name means the one visible row that has it, the generator's too; one that
    # two rows have is ambiguous, and no row wins.
    source = _ANY_READ_SOURCE + tail
    assert located(check(source).diagnostics) == expected
    assert _project(tmp_path, source) == expected


@pytest.mark.parametrize(
    ("negation", "binder"), (("", "x"), ("not ", "rows"), ("", "_pietto_any_1"))
)
def test_any_before_a_join_suggests_a_test_of_the_written_field(
    tmp_path: Path, negation: str, binder: str
) -> None:
    field = f"{binder}.id"
    source = (
        _SHADOW_HEAD
        + "    from rows\n"
        + f"    where {negation}any({field} for {binder} in rows)"
        + _JOIN_AFTER_WHERE
    )
    root = cli_public.project(tmp_path, {"main.pietto": source})
    suggestion = f"a condition is a test: write `{field} != 0`"
    column = 15 + len(negation)
    for target in (("main.pietto",), ("--project", ".")):
        result = run("check", *target, "--format", "json", cwd=root)
        assert result.code == 1 and result.err == b"", result
        (error,) = result.json["diagnostics"]
        assert error["code"] == "PIE-S2202"
        assert error["message"] == f"Expected Bool expression in ANY; {suggestion}"
        assert error["suggestion"] == suggestion
        assert error["location"] == {
            "path": "main.pietto",
            "line": 6,
            "column": column,
            "end_line": 6,
            "end_column": column + len(field),
        }


@pytest.mark.parametrize(
    ("condition", "code", "message", "start", "end"),
    (
        (
            "not any(x for x in rows)",
            "PIE-S2335",
            "JOIN ON reference is unknown: x",
            19,
            20,
        ),
        (
            "any(x.missing == 1 for x in rows)",
            "PIE-S2335",
            "JOIN ON reference is unknown: x.missing",
            15,
            24,
        ),
        (
            "any(id == 1 for x in rows)",
            "PIE-S2335",
            "JOIN ON reference is ambiguous: id; write rows.id or x.id",
            15,
            17,
        ),
        (
            "any(id == 1 for rows in rows)",
            "PIE-S2335",
            "JOIN ON reference is ambiguous: id",
            15,
            17,
        ),
        (
            "any(any(x.missing == 1 for y in rows) for x in rows)",
            "PIE-S2102",
            "Unknown or unavailable field in ANY predicate: x.missing",
            19,
            28,
        ),
        (
            "any(any(id == 1 for y in rows) for x in rows)",
            "PIE-S2102",
            "Ambiguous field in ANY predicate: id; write rows.id, x.id or y.id",
            19,
            21,
        ),
    ),
)
def test_project_any_before_a_join_names_the_written_candidates(
    tmp_path: Path, condition: str, code: str, message: str, start: int, end: int
) -> None:
    source = _SHADOW_HEAD + f"    from rows\n    where {condition}" + _JOIN_AFTER_WHERE
    assert _project_spans(tmp_path, source) == [(code, message, 6, start, 6, end)]


@pytest.mark.parametrize("before_join", (True, False))
@pytest.mark.parametrize(
    ("outer", "inner", "read", "choices"),
    (
        ("x", "x in orders", "floor", None),
        ("x", "x in orders", "x.floor", None),
        ("x", "x in orders", "id", "orders.id or x.id"),
        ("orders", "y in customers", "customer_id", None),
        ("orders", "y in customers", "orders.customer_id", None),
        ("orders", "y in customers", "id", "orders.id or y.id"),
    ),
)
def test_nested_any_sees_only_unshadowed_rows(
    tmp_path: Path,
    before_join: bool,
    outer: str,
    inner: str,
    read: str,
    choices: str | None,
) -> None:
    where = f"    where any(any({read} > 0 for {inner}) for {outer} in customers)\n"
    join = (
        "    inner join customers on orders.id == customers.id\n" if before_join else ""
    )
    source = (
        _ANY_SOURCE
        + "query q:\n    from orders\n"
        + where
        + join
        + "    select orders.id\n"
    )
    message = (
        f"Unknown or unavailable field in ANY predicate: {read}"
        if choices is None
        else f"Ambiguous field in ANY predicate: {read}; write {choices}"
    )
    expected = [("PIE-S2102", message, 14, 19, 14, 19 + len(read))]
    assert _spans(source) == expected
    assert _project_spans(tmp_path, source) == expected


def test_nested_any_keeps_an_unshadowed_input_and_sibling_scope(tmp_path: Path) -> None:
    source = (
        _ANY_SOURCE
        + """query q:
    from orders
    where any(any(customer_id == x.id for x in customers) for x in orders) and not any(any(x.floor == y.id for y in orders) for x in customers)
    inner join customers on orders.id == customers.id
    select orders.id
"""
    )
    assert _project_spans(tmp_path, source) == []
    sql = _sql(tmp_path, source)
    assert '"orders"."customer_id" =' in sql
    assert '"_pietto_any_2"."floor" =' in sql


@pytest.mark.parametrize(
    ("read", "reason", "tail"),
    (
        ("x.missing", "unknown: x.missing", ""),
        ("id", "ambiguous: id; write items.id or x.id", ""),
        (
            "x.missing",
            "unknown: x.missing",
            "    where any(z.id == items.id for z in orders)\n",
        ),
    ),
)
def test_window_split_keeps_the_binder_before_a_join(
    tmp_path: Path, read: str, reason: str, tail: str
) -> None:
    source = (
        _ANY_READ_SOURCE + f"    where any({read} > 0 for x in orders)\n"
        "    inner join orders on items.id == orders.id\n"
        + tail
        + "    select items.id, total = sum(items.id * 2) window()\n"
    )
    assert _project_spans(tmp_path, source) == [
        ("PIE-S2335", f"JOIN ON reference is {reason}", 12, 15, 12, 15 + len(read))
    ]


@pytest.mark.parametrize(
    ("read", "reason"),
    (
        ("floor", "unknown: floor"),
        ("customers.floor", "unknown: customers.floor"),
        ("later.floor", "forward: later.floor"),
        ("id", "ambiguous: id"),
    ),
)
def test_any_before_a_join_cannot_read_through_its_binder(
    tmp_path: Path, read: str, reason: str
) -> None:
    source = (
        _ANY_SOURCE + "query q:\n    from customers\n"
        f"    where any({read} > 0 for customers in orders)\n"
        "    let later = customers\n    cross join later\n    select customers.id\n"
    )
    expected = [
        ("PIE-S2335", f"JOIN ON reference is {reason}", 14, 15, 14, 15 + len(read))
    ]
    assert _spans(source) == expected
    assert _project_spans(tmp_path, source) == expected


def test_any_before_a_join_reads_the_only_other_visible_field(tmp_path: Path) -> None:
    source = (
        _ANY_SOURCE
        + """query q:
    from customers
    let other = customers
    cross join other
    where not any(floor > 0 for customers in orders)
    cross join orders
    select customers.id
"""
    )
    assert _project_spans(tmp_path, source) == []
    sql = _sql(tmp_path, source)
    assert '"other"."floor" > 0' in sql
    assert sql == _sql(tmp_path, source.replace("any(floor", "any(other.floor"))
