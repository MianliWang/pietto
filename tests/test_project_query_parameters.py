"""Entry-query header parameters: admission per project mode and their diagnostics."""

from __future__ import annotations

import io
import json
from contextlib import redirect_stdout
from pathlib import Path

import pytest

from pietto import cli

HEADER = """shape Row:
    id: Int
    plain: Int
    label: Text
    id_key = unique(id)
source rows: Row = postgres.table("rows")
"""
FIRST = HEADER.count("\n") + 1
POSITION = "PIE-S2355"
POSITION_MESSAGE = "Query parameters are not available in this position."
COLLISION = "PIE-S2354"
DECLARATION = "PIE-S2353"
KIND_MESSAGE = (
    "Query parameter type must be Bool, Int, Float, Text, Decimal(p, s), Date, "
    "Timestamp or UUID."
)
DECIMAL_MESSAGE = (
    "A Decimal query parameter is declared Decimal(p, s) with integer literals "
    "1 <= p <= 65 and 0 <= s <= p."
)
INPUT = "PIE-S2356"
INPUT_MESSAGE = "A query with parameters cannot be the input of another relation."
COUNT = "PIE-S2358"


def _project(root: Path, body: str, *, schema: int = 2) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema}\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (root / "main.pietto").write_text(HEADER + body, encoding="utf-8")
    return root


def _check(root: Path, *, messages: bool = False) -> tuple[int, list[tuple]]:
    out = io.StringIO()
    with redirect_stdout(out):
        code = cli.main(["check", "--project", str(root), "--format", "json"])
    document = json.loads(out.getvalue())
    return code, [
        (
            item["code"],
            *((item["message"],) if messages else ()),
            item["location"]["line"] - FIRST + 1,
            item["location"]["column"],
        )
        for item in document["diagnostics"]
    ]


VALID = (
    "query q(cutoff: Int, label2: Text | None):\n"
    "    from rows\n"
    "    let next = cutoff + 1\n"
    "    where id > cutoff and label == label2\n"
    "    select:\n"
    "        id\n"
    "        bumped = next\n"
)


def test_only_an_explicit_module_project_admits_a_header(tmp_path: Path) -> None:
    assert _check(_project(tmp_path / "explicit", VALID)) == (0, [])
    assert _check(_project(tmp_path / "flat", VALID, schema=1)) == (
        1,
        [("PIE-S2346", 1, 9), ("PIE-S2346", 1, 22)],
    )


SERIES_LET_READS = (
    "        where n > cutoff\n"
    "        select:\n"
    "            n\n"
    "            cutoff\n"
    "        limit cutoff\n"
)


@pytest.mark.parametrize(
    "series",
    (SERIES_LET_READS, "        select:\n            n\n"),
    ids=("reads_the_header", "reads_no_parameter"),
)
def test_a_let_reading_a_table_function_keeps_the_header_unadmitted(
    tmp_path: Path, series: str
) -> None:
    """Like a table-function body of its own, a let that reads one keeps every
    parameter PIE-S2346, whether or not the let reads it, and no other
    parameter diagnostic is reported beside it."""
    body = (
        "query q(cutoff: Int, label2: Text | None):\n"
        "    let s:\n        from generate_series(1, 5, 1) as n\n"
        + series
        + "    let a:\n        from rows\n        where label == label2\n"
        "        select:\n            id\n"
        "    from a\n    where id in s\n    select:\n        id\n"
    )
    unadmitted = (
        "Query header parameters are available only in EXPLICIT_MODULES "
        "projects (schema version 2), on a query that reads a relation "
        "with FROM and has no relation let reading a table function."
    )
    assert _check(_project(tmp_path, body), messages=True) == (
        1,
        [("PIE-S2346", unadmitted, 1, 9), ("PIE-S2346", unadmitted, 1, 22)],
    )


@pytest.mark.parametrize(
    ("declaration", "expected"),
    (
        ("a: Int", []),
        ("a: Text(3)", [(DECLARATION, KIND_MESSAGE, 1, 9)]),
        ("a: Json | None", [(DECLARATION, KIND_MESSAGE, 1, 9)]),
        (
            "a: Int, a: Bool | None",
            [("PIE-S2001", "Duplicate parameter name in query q: a", 1, 17)],
        ),
        (
            "a: Decimal(3, 1), b: Date, c: Timestamp | None, d: UUID | None",
            [],
        ),
        ("a: Decimal(65, 30) | None, b: Decimal(1, 0), c: Decimal(30, 30)", []),
        ("a: Decimal", [(DECLARATION, DECIMAL_MESSAGE, 1, 9)]),
        ("a: Decimal(3) | None", [(DECLARATION, DECIMAL_MESSAGE, 1, 9)]),
        ("a: Decimal(2, 3)", [(DECLARATION, DECIMAL_MESSAGE, 1, 9)]),
        ("a: Decimal(40, 35), b: Decimal(65, 65) | None", []),
        ("a: Decimal(66, 0)", [(DECLARATION, DECIMAL_MESSAGE, 1, 9)]),
        ("a: Decimal(0, 0)", [(DECLARATION, DECIMAL_MESSAGE, 1, 9)]),
        ("a: Decimal(p=3, s=1)", [(DECLARATION, DECIMAL_MESSAGE, 1, 9)]),
        ("a: Date(1)", [(DECLARATION, KIND_MESSAGE, 1, 9)]),
    ),
    ids=(
        "bare_type_is_not_null",
        "type_arguments",
        "other_builtin",
        "duplicate",
        "decimal_date_timestamp_uuid",
        "decimal_bounds",
        "decimal_without_arguments",
        "decimal_one_argument",
        "decimal_scale_above_precision",
        "decimal_scale_above_30",
        "decimal_precision_above_65",
        "decimal_zero_precision",
        "decimal_named_arguments",
        "date_arguments",
    ),
)
def test_header_declarations_are_checked_before_semantics(
    tmp_path: Path, declaration: str, expected: list[tuple]
) -> None:
    """Bool, Int, Float, Text, Date, Timestamp and UUID are bare types and a
    Decimal is Decimal(p, s) under the shared type-argument rule with 0 <= s <= p.
    Each target checks its physical limits at emission. A malformed declaration is PIE-S2353 at its parameter."""
    body = f"query q({declaration}):\n    from rows\n    select:\n        id\n"
    assert _check(_project(tmp_path, body), messages=True) == (
        int(bool(expected)),
        expected,
    )


def test_at_most_sixty_four_parameters(tmp_path: Path) -> None:
    allowed = ", ".join(f"p{i}: Int" for i in range(64))
    body = f"query q({allowed}, extra: Int):\n    from rows\n"
    body += "    select:\n        id\n"
    column = len("query q(") + len(allowed) + len(", ") + 1
    assert _check(_project(tmp_path, body)) == (1, [(DECLARATION, 1, column)])
    exact = f"query q({allowed}):\n    from rows\n    select:\n        id\n"
    assert _check(_project(tmp_path / "exact", exact)) == (0, [])
    # Each fault of one parameter is its own diagnostic at that parameter,
    # sorted by code: a repeated name, the limit and the type.
    extra = "p0: Json, t: Text(3) | None"
    stacked = f"query q({allowed}, {extra}):\n    from rows\n    select:\n        id\n"
    second = column + len("p0: Json, ")
    limit = "A query declares at most 64 parameters."
    kind = KIND_MESSAGE
    assert _check(_project(tmp_path / "stacked", stacked), messages=True) == (
        1,
        [
            ("PIE-S2001", "Duplicate parameter name in query q: p0", 1, column),
            (DECLARATION, limit, 1, column),
            (DECLARATION, kind, 1, column),
            (DECLARATION, limit, 1, second),
            (DECLARATION, kind, 1, second),
        ],
    )


HEADER_QUERY = "query q(cutoff: Int, word: Text | None):\n    from rows\n"
ADMITTED = {
    "satisfying": (
        "    group by:\n        id\n    select:\n        id\n        n = count()\n"
        "    having:\n        n > cutoff\n"
    ),
    "qualify": (
        "    select:\n        id\n        r = row_number() window(order by id)\n    qualify:\n        r <= cutoff + 1\n"
    ),
    "order_key_through_let": (
        "    let s = id * cutoff\n    select:\n        id\n    order by:\n        s desc\n        id\n    limit 2\n"
    ),
    "order_key_matching_output": (
        "    select:\n        id\n        k = id + cutoff\n"
        "    order by:\n        id + cutoff\n"
    ),
    "let_aggregates": (
        "    let s = id + cutoff\n"
        "    group by:\n"
        "        plain\n"
        "    select:\n"
        "        plain\n"
        "        n = count(s)\n"
        "        a = avg(s)\n"
        "        m = max(s)\n"
        "        lo = min(s)\n"
        "    order by:\n"
        "        n\n"
    ),
    "computed_group_key": (
        "    let k = id * cutoff\n    group by:\n        k\n    select:\n        k\n        n = count()\n    having:\n        n > cutoff\n"
    ),
    "joined_satisfying": (
        "    let r = rows\n"
        "    inner join r on rows.id == r.id\n"
        "    group by:\n"
        "        rows.id\n"
        "    select:\n"
        "        k = rows.id\n"
        "        n = count()\n"
        "    having:\n"
        "        n > cutoff\n"
    ),
    "builtin_value_arguments": (
        "    where contains(label, word) and starts_with(word, label)\n"
        "    select:\n        id\n        a = lower(word)\n"
        "        b = coalesce(word, label)\n        c = nullif(cutoff, id)\n"
        "        d = sign(cutoff - id)\n        e = trim(word)\n"
    ),
    "matches_argument": "    where matches(label, word)\n    select:\n        id\n",
}


@pytest.mark.parametrize("clauses", ADMITTED.values(), ids=tuple(ADMITTED))
def test_result_and_post_aggregate_positions_are_admitted(
    tmp_path: Path, clauses: str
) -> None:
    body = HEADER_QUERY + clauses
    assert _check(_project(tmp_path, body)) == (0, [])


GROUPED = "    group by:\n        plain\n    select:\n        plain\n"
REFUSED = {
    "group_key": (
        "    group by:\n        cutoff\n    select:\n        n = count()\n",
        [(POSITION, 4, 9)],
    ),
    "grouped_order_key": (
        GROUPED + "        n = count()\n    order by:\n        cutoff\n",
        [(POSITION, 9, 9)],
    ),
    "constant_order_key": (
        "    select:\n        id\n    order by:\n        cutoff\n",
        [(POSITION, 6, 9)],
    ),
    # A comparison chain reads its inner operand once per comparison; each
    # refused read there is reported once.
    "chain_order_key": (
        "    select:\n        id\n    order by 0 < cutoff < 3\n",
        [(POSITION, 5, 18)],
    ),
    "chain_order_key_block": (
        "    select:\n        id\n    order by:\n        0 < cutoff < 3\n",
        [(POSITION, 6, 13)],
    ),
}
# Positions where a literal of the parameter's type stands, or where it is refused as here.
FILLED = {
    "limit": ("    select:\n        id\n    order by id\n    limit cutoff\n", []),
    "call_argument": ("    where id > abs(cutoff)\n    select:\n        id\n", []),
    "fixed_value_argument": (
        "    select:\n        id\n        s = substr(label, 1, cutoff)\n",
        [],
    ),
    "length_argument": ("    where len(word) > 1\n    select:\n        id\n", []),
    "needle_rendered_twice": (
        "    where starts_with(label, word)\n    select:\n        id\n",
        [],
    ),
    "suffix_rendered_twice": (
        "    where ends_with(label, word)\n    select:\n        id\n",
        [],
    ),
    "replace_argument": (
        "    select:\n        id\n        r = replace(label, word, label)\n",
        [],
    ),
    "concat_argument": (
        "    select:\n        id\n        c = concat(label, word)\n",
        [],
    ),
    "group_key_let_alias": (
        "    let j = id + cutoff\n    let k = j\n    group by:\n        k\n    select:\n        k\n        n = count()\n",
        [("PIE-S2102", 6, 9)],
    ),
    "group_key_with_join": (
        (
            "    let r = rows\n"
            "    inner join r on rows.id == r.id\n"
            "    let g = rows.id * cutoff\n"
            "    group by:\n"
            "        g\n"
            "    select:\n"
            "        g\n"
            "        n = count()\n"
        ),
        [],
    ),
    "grouped_select": (
        (
            "    group by:\n        id\n    select:\n        id\n"
            "        n = count()\n        c = cutoff\n"
        ),
        [],
    ),
    "unknown_field_beside_a_dependent_key": (
        (
            "    let big = id > cutoff\n    group by big\n    select:\n"
            "        n = count()\n        c = sum(nope)\n"
        ),
        [("PIE-S2102", 7, 17)],
    ),
    "sum_of_dependent_let": (
        "    let s = id + cutoff\n" + GROUPED + "        t = sum(s)\n",
        [],
    ),
    "count_distinct_of_dependent_let": (
        "    let s = id + cutoff\n" + GROUPED + "        t = count_distinct(s)\n",
        [("PIE-S2315", 8, 13)],
    ),
    "arithmetic_over_let_aggregate": (
        "    let s = id + cutoff\n" + GROUPED + "        n = count(s) + 1\n",
        [],
    ),
    "aggregate_of_parameter": (
        GROUPED + "        n = count(cutoff)\n",
        [("PIE-S2315", 7, 13)],
    ),
    "stddev_of_parameter": (
        GROUPED + "        s = stddev(cutoff)\n",
        [("PIE-S2315", 7, 13)],
    ),
    "aggregate_of_expression": (GROUPED + "        n = count(id + cutoff)\n", []),
    "window_argument_operand": (
        "    select:\n        id\n        w = lag(id, cutoff + 1) window(order by id)\n",
        [("PIE-S2104", 5, 13)],
    ),
    "window_partition": (
        "    select:\n        id\n        r = row_number() window(partition by cutoff order by id)\n",
        [("PIE-S2103", 5, 13)],
    ),
    "grouped_window": (
        "    group by:\n        id\n    select:\n        id\n        w = lag(id, cutoff) window(order by id)\n",
        [("PIE-S2320", 3, 5)],
    ),
    "window_order": (
        "    let s = cutoff * 2\n    select:\n        id\n        r = row_number() window(order by s)\n",
        [("PIE-S2103", 6, 13)],
    ),
    "aggregate_without_group_by": (
        "    select:\n        n = count()\n        v = cutoff\n",
        [],
    ),
    "named_window": (
        "    let w = window(order by cutoff)\n    select:\n        id\n        r = row_number() window w\n",
        [("PIE-S2103", 6, 13)],
    ),
    "frame_offset": (
        "    select:\n        id\n        f = first_value(id) window(order by id rows between cutoff preceding and current row)\n",
        [],
    ),
    "named_window_frame_offset": (
        "    let w = window(order by id range between current row and cutoff following)\n    select:\n        id\n        f = first_value(id) window w\n",
        [],
    ),
    "frame_offset_through_let": (
        "    let k = cutoff\n    select:\n        id\n        f = first_value(id) window(order by id groups between k preceding and current row)\n",
        [],
    ),
    "named_window_through_let": (
        "    let s = id + cutoff\n    let ordered = window(order by s)\n    select:\n        id\n        r = rank() window ordered\n",
        [],
    ),
}


@pytest.mark.parametrize(("clauses", "expected"), REFUSED.values(), ids=tuple(REFUSED))
def test_a_parameter_is_no_key_of_its_own(
    tmp_path: Path, clauses: str, expected: list[tuple[str, int, int]]
) -> None:
    body = HEADER_QUERY + clauses
    assert _check(_project(tmp_path, body), messages=True) == (
        1,
        [(code, POSITION_MESSAGE, line, column) for code, line, column in expected],
    )


@pytest.mark.parametrize(("clauses", "expected"), FILLED.values(), ids=tuple(FILLED))
def test_a_parameter_gets_what_a_literal_gets_in_its_place(
    tmp_path: Path, clauses: str, expected: list[tuple[str, int, int]]
) -> None:
    written = clauses.replace("cutoff", "3").replace("word", '"x"')
    for name, text in (("parameter", clauses), ("literal", written)):
        body = HEADER_QUERY + text
        assert _check(_project(tmp_path / name, body)) == (
            int(bool(expected)),
            expected,
        )


def test_a_refused_count_in_a_def_argument_used_twice_is_reported_once(
    tmp_path: Path,
) -> None:
    """The expansion writes the argument once per use of its parameter; the
    refused count written there is one PIE-S2358."""
    body = (
        "query q(cutoff: Int | None):\n    from rows\n"
        "    select:\n        id\n        x = dbl(len(substr(label, cutoff, 1)))\n"
        "def dbl(v: Int) -> Int | None: return v + v\n"
    )
    assert _check(_project(tmp_path, body)) == (1, [(COUNT, 5, 35)])


@pytest.mark.parametrize(
    "clauses",
    [
        "    from rows\n    select x = quantile(plain, cut)\n",
        "    from rows\n    let w = plain\n    group by label\n"
        "    select label, x = quantile(w, cut)\n",
        "    from rows\n    select x = Float(quantile(plain, cut)) * 2.0\n",
        "    from rows\n    inner join more on more.id == rows.id\n"
        "    select x = quantile(rows.plain, cut)\n",
    ],
    ids=["whole", "grouped", "inside", "join"],
)
def test_no_parameter_gives_the_fraction_of_a_decimal_quantile(
    tmp_path: Path, clauses: str
) -> None:
    """The result has the decimal places of the fraction, which only the program tells."""

    def check(name: str, body: str) -> tuple[int, list[tuple]]:
        root = _project(tmp_path / name, body)
        source = root / "main.pietto"
        text = source.read_text().replace("plain: Int", "plain: Decimal(9, 2)")
        more = 'source more: Row = postgres.table("more")\n'
        source.write_text(text.replace("source rows", more + "source rows"))
        return _check(root, messages=True)

    body = "query q(cut: Float):\n" + clauses
    _, [(code, message, line, _)] = check("parameter", body)
    assert (code, line) == ("PIE-S2104", body.count("\n") + 1)
    assert "no parameter gives q for a Decimal" in message
    # No other way: SQL that computes the place takes no parameter for a Float either.
    assert message.endswith("; write a literal")
    written = body.replace("(cut: Float)", "").replace(", cut", ", 0.25")
    assert check("written", written) == (0, [])


@pytest.mark.parametrize(
    ("header", "clauses", "expected"),
    (
        ("id: Int", "    select:\n        a = plain\n", [(COLLISION, 1, 9)]),
        ("rows: Int", "    select:\n        id\n", [(COLLISION, 1, 9)]),
        (
            "s: Int",
            "    let s = 1\n    select:\n        id\n",
            [(COLLISION, 1, 9)],
        ),
        ("a: Int", "    select:\n        a = plain\n", [(COLLISION, 1, 9)]),
        (
            "w: Int",
            "    let w = window(order by id)\n    select:\n        id\n",
            [(COLLISION, 1, 9)],
        ),
        (
            "c: Int",
            "    select:\n        id\n        c\n",
            [(COLLISION, 5, 9)],
        ),
    ),
    ids=("field", "relation", "let", "output", "named_window", "unaliased_read"),
)
def test_a_header_name_never_shadows_another_name(
    tmp_path: Path, header: str, clauses: str, expected: list[tuple[str, int, int]]
) -> None:
    body = f"query q({header}):\n    from rows\n" + clauses
    assert _check(_project(tmp_path, body)) == (1, expected)


@pytest.mark.parametrize("name", ("start", "edge_key", "distance"))
def test_a_header_name_meets_only_the_columns_that_a_walk_shows(
    tmp_path: Path, name: str
) -> None:
    body = (
        f"query q({name}: Int):\n    let walk:\n"
        "        recursive union distinct as distances:\n"
        "            anchor rows.id\n            step rows.id, rows.plain\n"
        f"    from walk\n    where vertex > {name}\n    select vertex\n"
    )
    shown = (1, [(COLLISION, 1, 9)]) if name == "distance" else (0, [])
    assert _check(_project(tmp_path, body)) == shown


def test_an_output_taints_only_the_clauses_that_read_outputs(tmp_path: Path) -> None:
    # Outside ORDER BY, QUALIFY, SATISFYING and LIMIT `label` reads the input
    # field that the output alias shadows.
    body = (
        "query q(p: Text):\n"
        "    from rows\n"
        "    let n = lower(label)\n"
        '    where lower(label) == "x"\n'
        "    select:\n"
        "        label = p\n"
        "        m = lower(label)\n"
    )
    assert _check(_project(tmp_path / "rows", body)) == (0, [])
    # ORDER BY resolves the output: a key named alone that is both the input
    # field and an output of another value is ambiguous (no winner), the
    # qualified key reads the input field, a call argument reads the output,
    # and LIMIT reads no output.
    ordered = body + "    order by:\n        label\n"
    assert _check(_project(tmp_path / "order", ordered), messages=True) == (
        1,
        [
            (
                "PIE-S2102",
                "Ambiguous field: label is both the input field rows.label and a "
                "SELECT output; write rows.label, or give the output another name",
                9,
                9,
            )
        ],
    )
    qualified = body + "    order by:\n        rows.label\n"
    assert _check(_project(tmp_path / "qualified", qualified)) == (0, [])
    structural = body + "    order by:\n        substr(label, 1, 2)\n"
    assert _check(_project(tmp_path / "substr", structural)) == (0, [])
    limited = body + "    limit label\n"
    assert _check(_project(tmp_path / "limit", limited)) == (1, [("PIE-S2307", 8, 11)])
    # A named window key reads the shadowed input field too; a name with no
    # input field is unknown there, as in an inline window.
    for clause in ("partition by", "order by"):
        for name, expected in (
            ("label", []),
            ("k", [("PIE-S2102", 4, 21 + len(clause))]),
        ):
            ordered_by_id = " order by id"
            windowed = (
                body.replace("label = p", f"{name} = p").replace(
                    "    where ",
                    f"    let w = window({clause} {name}"
                    + ordered_by_id * (clause == "partition by")
                    + ")\n    where ",
                )
                + "        r = row_number() window w\n"
            )
            root = tmp_path / f"{clause.split()[0]}-{name}"
            assert _check(_project(root, windowed)) == (int(bool(expected)), expected)


def test_a_join_binding_and_its_fields_are_collisions(tmp_path: Path) -> None:
    body = (
        "query q(r: Int, plain: Int):\n"
        "    from rows\n"
        "    let r = rows\n"
        "    inner join r on rows.id == r.id\n"
        "    select:\n"
        "        a = rows.id\n"
    )
    assert _check(_project(tmp_path, body)) == (
        1,
        [(COLLISION, 1, 9), (COLLISION, 1, 17)],
    )


@pytest.mark.parametrize(
    "body",
    (
        "query q(r: Int):\n    let r = rows\n    from r\n    select:\n        a = r.id\n",
        "query q(r: Int):\n    let a:\n        let r = rows\n        from r\n"
        "        select:\n            id = r.id\n    from a\n    select:\n        id\n",
        "query q(r: Int):\n    let r = rows\n    from rows\n    select:\n        id\n",
    ),
    ids=("body", "relation_let", "unused_relation_alias"),
)
def test_a_from_alias_is_a_collision(tmp_path: Path, body: str) -> None:
    # `let r = rows` then `from r` names the FROM input r, as a JOIN binding does.
    assert _check(_project(tmp_path, body)) == (1, [(COLLISION, 1, 9)])


def test_a_scalar_header_collision_keeps_later_semantic_diagnostics(
    tmp_path: Path,
) -> None:
    body = (
        "query q(p: Int):\n    from rows\n    let p = 1\n"
        "    where missing > 0\n    select:\n        id\n"
    )
    assert _check(_project(tmp_path, body)) == (
        1,
        [("PIE-S2102", 4, 11), (COLLISION, 1, 9)],
    )


def test_a_parameterized_query_is_never_a_relation_input(tmp_path: Path) -> None:
    body = (
        "query q(cutoff: Int):\n"
        "    from rows\n"
        "    where id > cutoff\n"
        "    select:\n"
        "        id\n"
        "table t:\n"
        "    from q\n"
        "    select:\n"
        "        id\n"
        "table u:\n"
        "    from rows\n"
        "    let k = q\n"
        "    inner join k on rows.id == k.id\n"
        "    select:\n"
        "        a = rows.id\n"
        "table v:\n"
        "    union all:\n"
        "        from t\n"
        "        from q\n"
    )
    code, diagnostics = _check(_project(tmp_path, body))
    assert code == 1
    assert [item for item in diagnostics if item[0] == INPUT] == [
        (INPUT, 7, 5),
        (INPUT, 13, 5),
        (INPUT, 19, 9),
    ]


PARAMETERIZED = (
    "query p(c: Int):\n    from rows\n    where id > c\n    select:\n        id\n"
)


@pytest.mark.parametrize(
    ("read", "column"),
    (("where False == exists p == True", 20), ("where 0 < scalar p.id < 3", 15)),
    ids=("exists", "scalar"),
)
def test_a_parameterized_query_read_in_a_chain_operand_is_refused_once(
    tmp_path: Path, read: str, column: int
) -> None:
    """A chain reads its inner operand once per comparison; the read of a
    parameterized query written there is one PIE-S2356."""
    body = (
        PARAMETERIZED
        + f"table t:\n    from rows\n    {read}\n    select:\n        id\n"
    )
    assert _check(_project(tmp_path, body), messages=True) == (
        1,
        [(INPUT, INPUT_MESSAGE, 8, column)],
    )


def test_a_relation_let_or_block_body_never_reads_a_parameterized_query(
    tmp_path: Path,
) -> None:
    body = PARAMETERIZED + (
        "query let_from:\n"
        "    let a:\n"
        "        from p\n"
        "        select:\n"
        "            id\n"
        "    from a\n"
        "    select:\n"
        "        id\n"
        "query let_join:\n"
        "    let a:\n"
        "        from rows\n"
        "        let k = p\n"
        "        inner join k on rows.id == k.id\n"
        "        select:\n"
        "            id = rows.id\n"
        "    from a\n"
        "    select:\n"
        "        id\n"
        "query body_from:\n"
        "    let a:\n"
        "        from rows\n"
        "        select:\n"
        "            id\n"
        "    from p\n"
        "    let b = a\n"
        "    inner join b on p.id == b.id\n"
        "    select:\n"
        "        id = p.id\n"
        "table set_operand:\n"
        "    let a:\n"
        "        from rows\n"
        "        select:\n"
        "            id\n"
        "    union all:\n"
        "        from a\n"
        "        from p\n"
    )
    assert _check(_project(tmp_path / "inputs", body)) == (
        1,
        [(INPUT, 8, 9), (INPUT, 18, 9), (INPUT, 29, 5), (INPUT, 41, 9)],
    )
    # A let named like the query hides nothing: its reads resolve to no relation.
    hiding = PARAMETERIZED + (
        "query r:\n"
        "    let p:\n"
        "        from rows\n"
        "        select:\n"
        "            id\n"
        "    from p\n"
        "    select:\n"
        "        id\n"
    )
    assert _check(_project(tmp_path / "hiding", hiding)) == (1, [("PIE-S2001", 7, 5)])


LET_INPUT = (
    "query r:\n"
    "    let a:\n"
    "        from rows\n"
    "        select:\n"
    "            id\n"
    "            extra = plain\n"
    "    from a\n"
    "    select:\n"
    "        id\n"
    "        extra\n"
)


@pytest.mark.parametrize(
    ("inputs", "relation", "line"),
    (
        (LET_INPUT, "r", 11),
        (
            (
                "query r:\n"
                "    let a:\n"
                "        from rows\n"
                "        select:\n"
                "            id\n"
                "            extra = plain\n"
                "    from rows\n"
                "    let b = a\n"
                "    inner join b on rows.id == b.id\n"
                "    select:\n"
                "        id = rows.id\n"
                "        extra = b.extra\n"
            ),
            "r",
            13,
        ),
        (
            "table g:\n"
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        extra = count()\n",
            "g",
            8,
        ),
        (
            "table j:\n    from rows\n    let o = rows\n    inner join o on rows.id == o.id\n    select:\n        id = rows.id\n        extra = o.plain\n",
            "j",
            8,
        ),
    ),
    ids=("let_block", "let_join", "grouped", "join"),
)
def test_a_header_name_never_shadows_a_completed_input_field(
    tmp_path: Path, inputs: str, relation: str, line: int
) -> None:
    entry = (
        "query q(extra: Int):\n"
        f"    from {relation}\n"
        "    where id > extra\n"
        "    select:\n"
        "        id\n"
    )
    assert _check(_project(tmp_path / "field", inputs + entry)) == (
        1,
        [(COLLISION, line, 9)],
    )
    distinct = entry.replace("extra", "other")
    assert _check(_project(tmp_path / "distinct", inputs + distinct)) == (0, [])


VALUES_QUERY = "query v:\n    values(id: Int, extra: Int | None):\n        1, 2\n"
VALUES_FROM = (
    "query q(extra: Int):\n    from v\n    where id > extra\n    select:\n        id\n"
)


@pytest.mark.parametrize(
    ("inputs", "entry", "line"),
    (
        (VALUES_QUERY, VALUES_FROM, 4),
        (VALUES_QUERY.replace("query v", "table v"), VALUES_FROM, 4),
        (
            VALUES_QUERY,
            (
                "query q(extra: Int):\n"
                "    from rows\n"
                "    let w = v\n"
                "    inner join w on rows.id == w.id\n"
                "    where rows.id > extra\n"
                "    select:\n"
                "        id = rows.id\n"
            ),
            4,
        ),
        (
            "table v:\n"
            "    let seed:\n"
            "        values(id: Int, extra: Int | None):\n"
            "            1, 2\n"
            "    from seed\n"
            "    select:\n"
            "        id\n"
            "        extra\n",
            VALUES_FROM,
            9,
        ),
    ),
    ids=("values_query", "values_table", "values_join", "values_let"),
)
def test_a_header_name_never_shadows_a_values_column(
    tmp_path: Path, inputs: str, entry: str, line: int
) -> None:
    """A typed VALUES input names its columns like any completed input."""
    assert _check(_project(tmp_path / "column", inputs + entry)) == (
        1,
        [(COLLISION, line, 9)],
    )
    distinct = entry.replace("extra", "other")
    assert _check(_project(tmp_path / "distinct", inputs + distinct)) == (0, [])


def test_bare_reads_fill_window_values_defaults_and_counts(tmp_path: Path) -> None:
    body = (
        "query q(step: Int, fill: Int | None, seed: Int):\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        a = lag(id, step, fill) window(order by id)\n"
        "        b = ntile(step) window(order by id)\n"
        "        c = nth_value(plain, step) window(order by id rows between unbounded preceding and unbounded following)\n"
        "        d = first_value(seed) window(order by id rows between unbounded preceding and current row)\n"
    )
    assert _check(_project(tmp_path, body)) == (0, [])


def test_a_window_count_parameter_is_int_not_null(tmp_path: Path) -> None:
    body = (
        "query q(n: Int | None, t: Text, r: Float):\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        a = lag(id, n) window(order by id)\n"
        "        b = ntile(t) window(order by id)\n"
        "        c = nth_value(id, r) window(order by id rows between unbounded preceding and unbounded following)\n"
    )
    message = "A window count parameter must be declared Int, not Int | None."
    assert _check(_project(tmp_path, body), messages=True) == (
        1,
        [(COUNT, message, 5, 21), (COUNT, message, 6, 19), (COUNT, message, 7, 27)],
    )


def test_a_window_reads_a_parameter_wherever_it_reads_a_literal(
    tmp_path: Path,
) -> None:
    body = (
        "query q(cutoff: Int):\n"
        "    from rows\n"
        "    let s = id + cutoff\n"
        "    let base = window(order by id groups between current row and cutoff following)\n"
        "    select:\n"
        "        id\n"
        "        f = first_value(id) window(order by id rows between cutoff preceding and current row)\n"
        "        p = row_number() window(partition by id * cutoff order by s, id)\n"
        "        g = first_value(id) window base\n"
    )
    written = body.replace("q(cutoff: Int)", "q").replace("cutoff", "3")
    for name, text in (("parameter", body), ("literal", written)):
        assert _check(_project(tmp_path / name, text)) == (0, [])


@pytest.mark.parametrize("declared", ("Int | None", "Text"))
@pytest.mark.parametrize(
    ("clauses", "line", "column"),
    (
        ("    select:\n        id\n    limit n\n", 5, 11),
        (
            "    select:\n        id\n"
            "        f = sum(id) window(order by id rows between n preceding and current row)\n",
            5,
            53,
        ),
        ("    select:\n        id\n        s = substr(label, n)\n", 5, 27),
        ("    where substr(label, 1, n) is None\n    select:\n        id\n", 3, 28),
    ),
    ids=("limit", "frame_offset", "substr_start", "substr_count"),
)
def test_a_count_parameter_is_int_not_null(
    tmp_path: Path, clauses: str, line: int, column: int, declared: str
) -> None:
    body = f"query q(n: {declared}):\n    from rows\n" + clauses
    message = (
        "A limit, frame offset or substr index parameter must be declared Int, "
        "not Int | None."
    )
    assert _check(_project(tmp_path, body), messages=True) == (
        1,
        [(COUNT, message, line, column)],
    )


@pytest.mark.parametrize(
    ("order", "message"),
    [
        (
            "    order by plain\n",
            "Rows that tie on `order by plain` can change which rows `limit most` "
            "keeps: the order ends in no unique key of its rows; end it with `id`, "
            "keep the rows that tie with `rank() <= most`, or order by every "
            "selected column",
        ),
        (
            "",
            "No `order by` says which rows `limit most` keeps, so two runs may "
            "keep other rows; add an `order by`: end it with `id`, or name "
            "every selected column in it",
        ),
    ],
)
def test_a_limit_parameter_may_keep_only_some_rows(
    tmp_path: Path, order: str, message: str
) -> None:
    body = (
        "query q(most: Int):\n    from rows\n    select id, plain\n"
        f"{order}    limit most\n"
    )
    assert _check(_project(tmp_path, body), messages=True) == (
        1,
        [("PIE-S2389", message, 4, 5)],
    )


LET_VALID = (
    "query q(cutoff: Int, label2: Text | None):\n"
    "    let recent:\n"
    "        from rows\n"
    "        let next = cutoff + 1\n"
    "        where id > next and label == label2\n"
    "        select:\n"
    "            id\n"
    "            bumped = next\n"
    "    from recent\n"
    "    where id > cutoff\n"
    "    select:\n"
    "        id\n"
    "        bumped\n"
)


def test_relation_lets_of_an_entry_query_read_its_header(tmp_path: Path) -> None:
    """Only EXPLICIT_MODULES admits a header beside relation lets; single-file
    analysis and LEGACY_FLAT keep the S01 refusals."""
    assert _check(_project(tmp_path / "explicit", LET_VALID)) == (0, [])
    assert _check(_project(tmp_path / "flat", LET_VALID, schema=1)) == (
        1,
        [("PIE-S2346", 1, 9), ("PIE-S2346", 1, 22), ("PIE-S2345", 2, 5)],
    )
    single = tmp_path / "single.pietto"
    single.write_text(HEADER + LET_VALID, encoding="utf-8")
    out = io.StringIO()
    with redirect_stdout(out):
        code = cli.main(["check", str(single), "--format", "json"])
    document = json.loads(out.getvalue())
    assert code == 1
    assert [
        (d["code"], d["location"]["line"] - FIRST + 1, d["location"]["column"])
        for d in document["diagnostics"]
    ] == [("PIE-S2346", 1, 9), ("PIE-S2346", 1, 22), ("PIE-S2345", 2, 5)]


def _relation_let_body(clauses: str) -> str:
    return (
        HEADER_QUERY.splitlines()[0]
        + "\n    let a:\n        from rows\n"
        + "".join("    " + line + "\n" for line in clauses.splitlines())
        + "    from a\n    select:\n        one = 1\n"
    )


def test_relation_let_accepts_a_header_pattern_in_matches(tmp_path: Path) -> None:
    body = _relation_let_body(ADMITTED["matches_argument"])
    assert _check(_project(tmp_path, body)) == (0, [])


@pytest.mark.parametrize(("clauses", "expected"), REFUSED.values(), ids=tuple(REFUSED))
def test_a_relation_let_reads_the_header_under_the_same_position_rules(
    tmp_path: Path, clauses: str, expected: list[tuple[str, int, int]]
) -> None:
    """Every refused position of the entry body is refused inside its let,
    one line lower and one block deeper."""
    body = _relation_let_body(clauses)
    shifted = [(code, line + 1, column + 4) for code, line, column in expected]
    assert _check(_project(tmp_path, body)) == (1, shifted)


@pytest.mark.parametrize(
    ("header", "let", "expected"),
    (
        ("plain: Int", "        select:\n            id\n", [(1, 9)]),
        ("a: Int", "        select:\n            id\n", [(1, 9)]),
        (
            "z: Int",
            "        select:\n            id\n            z = plain\n",
            [(1, 9)],
        ),
        (
            "s: Int",
            "        let s = 1\n        select:\n            id\n",
            [(1, 9)],
        ),
        (
            "k: Int",
            "        let k = rows\n        inner join k on rows.id == k.id\n        select:\n            id = rows.id\n",
            [(1, 9)],
        ),
        (
            "w: Int",
            "        let w = window(order by id)\n        select:\n            id\n",
            [(1, 9)],
        ),
        (
            "c: Int",
            "        select:\n            id\n            c\n",
            [(6, 13)],
        ),
    ),
    ids=(
        "let_field",
        "let_name",
        "let_output",
        "let_row_let",
        "let_join_binding",
        "let_named_window",
        "let_unaliased_read",
    ),
)
def test_a_header_name_never_shadows_a_name_of_a_relation_let(
    tmp_path: Path, header: str, let: str, expected: list[tuple[int, int]]
) -> None:
    body = (
        f"query q({header}):\n    let a:\n        from rows\n"
        + let
        + "    from a\n    select:\n        one = 1\n"
    )
    assert _check(_project(tmp_path, body)) == (
        1,
        [(COLLISION, line, column) for line, column in expected],
    )


def test_a_header_with_relation_lets_declares_at_most_sixty_four(
    tmp_path: Path,
) -> None:
    allowed = ", ".join(f"p{i}: Int" for i in range(64))
    tail = "    let a:\n        from rows\n        where id > p0\n"
    tail += "        select:\n            id\n    from a\n    select:\n        id\n"
    assert _check(_project(tmp_path / "64", f"query q({allowed}):\n" + tail)) == (
        0,
        [],
    )
    body = f"query q({allowed}, extra: Int):\n" + tail
    column = len("query q(") + len(allowed) + len(", ") + 1
    assert _check(_project(tmp_path / "65", body)) == (1, [(DECLARATION, 1, column)])


def test_a_query_whose_lets_read_its_header_is_never_an_input(
    tmp_path: Path,
) -> None:
    body = (
        "query q(cutoff: Int):\n"
        "    let a:\n"
        "        from rows\n"
        "        where id > cutoff\n"
        "        select:\n"
        "            id\n"
        "    from a\n"
        "    select:\n"
        "        id\n"
        "table t:\n"
        "    let b:\n"
        "        from q\n"
        "        select:\n"
        "            id\n"
        "    from b\n"
        "    select:\n"
        "        id\n"
    )
    assert _check(_project(tmp_path, body)) == (1, [(INPUT, 12, 9)])


def test_a_grouped_window_reads_a_parameter_and_a_computed_key(tmp_path: Path) -> None:
    """Each where it reads a literal, also in the key itself."""
    computed = (
        "    from rows\n"
        "    let k = id * step\n"
        "    group by:\n"
        "        k\n"
        "    select:\n"
        "        k\n"
        "        n = count()\n"
        "        a = lag(n, step) window(order by k)\n"
    )
    for name, body in (
        ("computed", computed),
        ("field", computed.replace("id * step", "id")),
    ):
        for value, text in (
            ("parameter", "query q(step: Int):\n" + body),
            ("literal", "query q:\n" + body.replace("step", "1")),
        ):
            assert _check(_project(tmp_path / name / value, text)) == (0, [])


def test_gate_diagnostics_precede_header_diagnostics_in_each_file(
    tmp_path: Path,
) -> None:
    """Per file the pre-admission gate reports first, in source order, then the
    header checks in theirs; the two lists are not interleaved by location, and
    semantic analysis (the unknown field of `d`) does not run."""
    lets = "".join(
        f"    let l{i}:\n        from {'rows' if i == 0 else f'l{i - 1}'}\n"
        "        select:\n            id\n"
        for i in range(65)
    )
    body = (
        "query a(cutoff: Int):\n    from rows\n    select:\n        id\n"
        f"query b:\n{lets}    from l64\n    select:\n        id\n"
        "query c(n: Int, n: Bool | None):\n    from rows\n"
        "    select:\n        id\n"
        "query d:\n    from rows\n    select:\n        nothere\n"
    )
    assert _check(_project(tmp_path, body), messages=True) == (
        1,
        [
            (
                "PIE-S2357",
                "A table or query declares at most 64 relation lets.",
                6 + 4 * 64,
                5,
            ),
            ("PIE-S2001", "Duplicate parameter name in query c: n", 6 + 4 * 65 + 3, 17),
        ],
    )


@pytest.mark.parametrize(
    ("schema", "messages"),
    [
        (2, []),
        (
            1,
            [
                "A `schema_version = 1` project has no top-level constants. Set "
                "`schema_version = 2` in pietto.toml; its modules declare, export and import "
                "constants."
            ],
        ),
    ],
    ids=["explicit_modules", "legacy_flat"],
)
def test_a_top_level_constant_needs_explicit_modules(
    tmp_path: Path, schema: int, messages: list[str]
) -> None:
    body = (
        "cutoff: Int = 3\n"
        "query q:\n    from rows\n    where id > cutoff\n    select:\n        id\n"
    )
    assert _check(_project(tmp_path, body, schema=schema), messages=True) == (
        len(messages),
        [("PIE-S2392", message, 1, 1) for message in messages],
    )
