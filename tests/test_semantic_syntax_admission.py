"""Admission and scope of parsed relation-block forms."""

from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli


REPO_ROOT = Path(__file__).resolve().parents[1]
GATE_CODES = {f"PIE-S{number}" for number in range(2345, 2353)} | {"PIE-S2801"}
FAMILIES = {
    "let_relation": (
        "PIE-S2345",
        "Relation let declarations are available only in "
        "EXPLICIT_MODULES projects (schema version 2).",
        "query q:\n    let l:\n        from rows\n        select:\n"
        "            id\n    from l\n    select:\n        id\n",
        (2, 5, 5, 15),
    ),
    "query_parameter": (
        "PIE-S2346",
        "Query header parameters are available only in EXPLICIT_MODULES "
        "projects (schema version 2), on a query that reads a relation "
        "with FROM and has no relation let reading a table function. In a single "
        "file, write the value as a top-level constant, such as "
        '`cutoff: Date = "2024-01-31"`, and change it with `--set cutoff=2024-02-29`.',
        "query q(a: Int):\n    from rows\n    select:\n        id\n",
        (1, 9, 1, 15),
    ),
    "values_body": (
        "PIE-S2347",
        "Typed VALUES bodies are available only in EXPLICIT_MODULES "
        "projects (schema version 2).",
        "query q:\n    values(id: Int)\n",
        (2, 5, 2, 20),
    ),
    "collect_relation": (
        "PIE-S2801",
        "Collect relation reads are available only in EXPLICIT_MODULES "
        "projects (schema version 2). Put this file in a project whose "
        "pietto.toml sets `schema_version = 2` and check it with `pietto check "
        "--project`, or join the rows and read them flat; `collect(relation)` is still an ordinary function call.",
        "query q:\n    from rows\n    select:\n        nested = collect children\n",
        (4, 18, 4, 34),
    ),
    "scalar_read": (
        "PIE-S2348",
        "Scalar relation reads are available only inside a FROM-based "
        "relation body in EXPLICIT_MODULES projects (schema version 2).",
        "query q:\n    from rows\n    where id == scalar t.c\n    select:\n        id\n",
        (3, 17, 3, 27),
    ),
    "exists_reference": (
        "PIE-S2349",
        "EXISTS relation reads are available only inside a FROM-based "
        "relation body in EXPLICIT_MODULES projects (schema version 2).",
        "query q:\n    from rows\n    where exists t\n    select:\n        id\n",
        (3, 11, 3, 19),
    ),
    "in_reference": (
        "PIE-S2350",
        "IN relation reads are available only inside a FROM-based "
        "relation body in EXPLICIT_MODULES projects (schema version 2).",
        "query q:\n    from rows\n    where id not in t\n    select:\n        id\n",
        (3, 11, 3, 22),
    ),
    "table_function_from": (
        "PIE-S2352",
        "Table-function FROM inputs are available only in "
        "EXPLICIT_MODULES projects (schema version 2).",
        "query q:\n    from generate_series(1, 31, 1) as n\n    select:\n        n\n",
        (2, 5, 2, 40),
    ),
    "scalar_read_in_window_frame_bound": (
        "PIE-S2348",
        "Scalar relation reads are available only inside a FROM-based "
        "relation body in EXPLICIT_MODULES projects (schema version 2).",
        "query q:\n    from rows\n    select:\n"
        "        total = sum(id) window(order by id rows between "
        "scalar t.c preceding and current row)\n",
        (4, 57, 4, 67),
    ),
}
# Every retired relationship-JOIN spelling: the parser refuses it before the gate.
RETIRED_JOINS = {
    "on_join_without_from": "query q:\n    from rows\n"
    "    inner join others as o: on o.id == rows.id\n    select:\n        id\n",
    "cross_join_without_from": "query q:\n    from rows\n"
    "    cross join others as o\n    select:\n        id\n",
    "relationship_join_without_on": "query q:\n    from rows\n"
    "    left join others as o\n    select:\n        id\n",
    "join_with_from_and_via": "query q:\n    from rows\n    inner join others as o:\n"
    "        from rows\n        via link\n        on o.id == rows.id\n"
    "    select:\n        id\n",
}
NESTED = (
    "query q(a: Int):\n"
    "    let l:\n"
    "        capture rows\n"
    "        from generate_series(1, 2, 1) as n\n"
    "        select:\n"
    "            n\n"
    "    let inner:\n"
    "        values(id: Int)\n"
    "    from rows\n"
    "    where scalar l.n in l and exists inner\n"
    "    select:\n"
    "        id\n"
    "    qualify:\n"
    "        id not in l\n"
)
NESTED_EXPECTED = [
    ("PIE-S2346", 1, 9),
    ("PIE-S2345", 2, 5),
    ("PIE-S2351", 3, 9),
    ("PIE-S2352", 4, 9),
    ("PIE-S2345", 7, 5),
    ("PIE-S2347", 8, 9),
    ("PIE-S2348", 10, 11),
    ("PIE-S2350", 10, 11),
    ("PIE-S2349", 10, 31),
    ("PIE-S2350", 14, 9),
]


def _diagnostics(tmp_path: Path, source: str, *options: str) -> list[dict]:
    return cli.check(tmp_path, source, *options).json["diagnostics"]


def _project_diagnostics(tmp_path: Path, source: str) -> list[dict]:
    root = cli.project(tmp_path, {"main.pietto": source})
    return cli.run("check", "--project", root, "--format", "json").json["diagnostics"]


def _located(diagnostics: list[dict]) -> list[tuple[str, int, int]]:
    return [
        (d["code"], d["location"]["line"], d["location"]["column"]) for d in diagnostics
    ]


def _described(diagnostics: list[dict]) -> list[tuple[str, str, int, int]]:
    return [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in diagnostics
    ]


def _gated(diagnostics: list[dict]) -> list[dict]:
    return [d for d in diagnostics if d["code"] in GATE_CODES]


@pytest.mark.parametrize(
    ("code", "message", "source", "span"), FAMILIES.values(), ids=FAMILIES
)
def test_each_family_reports_its_own_code_at_its_authored_span(
    tmp_path: Path, code: str, message: str, source: str, span: tuple[int, ...]
) -> None:
    if code in ("PIE-S2345", "PIE-S2347"):
        # The metadata artifact has no representation of these bodies.
        path = cli.source(tmp_path, source)
        run = cli.run("explain", path.name, "--format", "json", cwd=tmp_path)
        (diagnostic,) = run.json["diagnostics"]
    else:
        (diagnostic,) = _diagnostics(tmp_path, source)

    assert (diagnostic["code"], diagnostic["message"]) == (code, message)
    assert diagnostic["severity"] == "error"
    location = diagnostic["location"]
    assert location["path"] == "main.pietto"
    assert (
        location["line"],
        location["column"],
        location["end_line"],
        location["end_column"],
    ) == span


@pytest.mark.parametrize("source", RETIRED_JOINS.values(), ids=RETIRED_JOINS)
def test_retired_relationship_joins_are_refused_by_the_parser(
    tmp_path: Path, source: str
) -> None:
    assert [d["code"] for d in _diagnostics(tmp_path, source)] == ["PIE-P1000"]


@pytest.mark.parametrize("mode", [None, "loose", "checked", "strict"])
def test_every_nested_occurrence_is_an_error_in_source_order(
    tmp_path: Path, mode: str | None
) -> None:
    options = () if mode is None else ("--check-mode", mode)
    diagnostics = _diagnostics(tmp_path, NESTED, *options)

    assert _located(diagnostics) == NESTED_EXPECTED
    capture = diagnostics[2]["location"]
    assert (capture["end_line"], capture["end_column"]) == (3, 21)
    assert {d["severity"] for d in diagnostics} == {"error"}


_TO_EXPLICIT_MODULES = (
    "Put this file in a project whose pietto.toml sets `schema_version = 2` and "
    "check it with `pietto check --project`"
)


def test_collect_and_unnest_gate_in_source_order_and_explain_their_context(
    tmp_path: Path,
) -> None:
    source = (
        "query q:\n"
        "    from rows\n"
        "    let expanded = unnest(rows.children)\n"
        "    cross join expanded\n"
        "    select:\n"
        "        nested = collect children\n"
    )
    gated = _gated(_diagnostics(tmp_path, source))

    assert _located(gated) == [("PIE-S2801", 3, 5), ("PIE-S2801", 6, 18)]
    unnest = (
        f"{_TO_EXPLICIT_MODULES}, or join the rows and read them flat; a module that defines its own `unnest` keeps "
        "an ordinary function call."
    )
    collect = f"{_TO_EXPLICIT_MODULES}, or join the rows and read them flat; `collect(relation)` is still an ordinary function call."
    # Text output prints only the message, so it ends with the suggestion.
    assert [(d["message"], d["suggestion"]) for d in gated] == [
        (
            "Unnest is available only in EXPLICIT_MODULES projects (schema version "
            f"2). {unnest}",
            unnest,
        ),
        (
            "Collect relation reads are available only in EXPLICIT_MODULES projects "
            f"(schema version 2). {collect}",
            collect,
        ),
    ]
    assert _gated(_project_diagnostics(tmp_path, source)) == []
    # A version 1 project has no JOIN to read the rows flat with.
    root = cli.project(
        tmp_path / "flat",
        {"main.pietto": source},
        'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n',
    )
    flat = cli.run("check", "--project", root, "--format", "json").json["diagnostics"]
    way = ", or join the rows and read them flat"
    assert [(d["message"], d["suggestion"]) for d in _gated(flat)] == [
        (d["message"].replace(way, ""), d["suggestion"].replace(way, "")) for d in gated
    ]


@pytest.mark.parametrize(
    "lines",
    [
        # D71.02: only a let that a later JOIN of its body reads is Unnest.
        ("    let expanded = unnest(rows.children)\n",),
        ("    cross join expanded\n", "    let expanded = unnest(rows.children)\n"),
        # A module that defines `unnest` keeps the ordinary call.
        (
            "    let expanded = unnest(rows.children)\n",
            "    cross join expanded\n",
            "def unnest(value: Int) -> Int: return value\n",
        ),
        # A name the body declares twice is no Unnest let: no candidate wins.
        (
            "    let expanded = unnest(rows.children)\n",
            "    let expanded = unnest(rows.children)\n",
            "    cross join expanded\n",
        ),
        (
            "    let expanded = unnest(rows.children)\n",
            "    cross join expanded\n",
            "    let expanded = window(order by id)\n",
        ),
    ],
    ids=["no-join", "join-before-let", "local-def", "let-twice", "window-of-the-name"],
)
def test_an_ordinary_unnest_call_is_not_gated(
    tmp_path: Path, lines: tuple[str, ...]
) -> None:
    body = "".join(line for line in lines if line.startswith("    "))
    definitions = "".join(line for line in lines if not line.startswith("    "))
    source = f"{definitions}query q:\n    from rows\n{body}    select:\n        id\n"

    assert _gated(_diagnostics(tmp_path, source)) == []


def test_existing_sources_and_lookalike_forms_pass_the_gate(tmp_path: Path) -> None:
    fixtures = sorted(
        path
        for directory in ("examples", "tests/fixtures")
        for path in (REPO_ROOT / directory).rglob("*.pietto")
    )
    assert fixtures
    for path in fixtures:
        run = cli.run("check", path, "--format", "json")
        assert _gated(run.json["diagnostics"]) == [], path
    lookalikes = _diagnostics(
        tmp_path,
        "query q:\n"
        "    from rows\n"
        "    where id in (vip) and exists(recent)\n"
        "    select:\n"
        "        values = scalar(total)\n",
    )
    assert _gated(lookalikes) == []


def test_deep_expressions_are_walked_without_recursion(tmp_path: Path) -> None:
    deep = " + ".join(["1"] * 1200)
    plain = _diagnostics(tmp_path, f"derive total() -> Int:\n    return {deep}\n")
    assert _gated(plain) == []

    gated = _diagnostics(
        tmp_path,
        f"query q:\n    from rows\n    where {deep} + scalar t.c > 0\n"
        "    select:\n        id\n",
    )
    assert [d["code"] for d in gated] == ["PIE-S2348"]


def test_explicit_modules_admit_relation_reads_only_inside_a_relation_body(
    tmp_path: Path,
) -> None:
    """A type rule, a shape check or a type argument keeps the gate diagnostic;
    single files keep every occurrence gated."""
    source = (
        "type Age = Int:\n"
        "    ensure self > scalar t.c and exists t\n"
        "shape S:\n"
        "    id: Int\n"
        "    extra: Decimal(exists t, scalar t.c)\n"
        "    c = check(id > scalar t.c and exists t)\n"
        "query q:\n"
        "    let l:\n"
        "        from rows\n"
        "        where exists t and id == scalar t.c\n"
        "        select:\n"
        "            id\n"
        "    from l\n"
        "    where exists t and id == scalar t.c\n"
        "    select:\n"
        "        id\n"
    )
    exists = FAMILIES["exists_reference"][1]
    scalar = FAMILIES["scalar_read"][1]
    gated = [
        ("PIE-S2348", scalar, 2, 19),
        ("PIE-S2349", exists, 2, 34),
        ("PIE-S2349", exists, 5, 20),
        ("PIE-S2348", scalar, 5, 30),
        ("PIE-S2348", scalar, 6, 20),
        ("PIE-S2349", exists, 6, 35),
    ]

    assert _described(_project_diagnostics(tmp_path, source)) == gated
    assert _described(_diagnostics(tmp_path, source)) == [
        *gated,
        ("PIE-S2345", FAMILIES["let_relation"][1], 8, 5),
        ("PIE-S2349", exists, 10, 15),
        ("PIE-S2348", scalar, 10, 34),
        ("PIE-S2349", exists, 14, 11),
        ("PIE-S2348", scalar, 14, 30),
    ]


def test_an_admitted_query_header_still_gates_a_read_in_a_parameter_type(
    tmp_path: Path,
) -> None:
    """EXPLICIT_MODULES admits an entry-query header, not a form in its types."""
    source = (
        "query q(a: Int(exists t), b: Text | None):\n"
        "    from rows\n    select:\n        id\n"
    )
    exists = FAMILIES["exists_reference"][1]
    header = FAMILIES["query_parameter"][1]

    assert _described(_gated(_project_diagnostics(tmp_path, source))) == [
        ("PIE-S2349", exists, 1, 16)
    ]
    assert _described(_gated(_diagnostics(tmp_path, source))) == [
        ("PIE-S2346", header, 1, 9),
        ("PIE-S2349", exists, 1, 16),
        ("PIE-S2346", header, 1, 27),
    ]


def test_explicit_modules_admit_capture_lines(tmp_path: Path) -> None:
    """Capture lines pass the gate only in EXPLICIT_MODULES; their structure is
    checked by the project capture rules, not by the gate."""
    source = (
        "query q:\n    let l:\n        capture rows\n        from tags\n"
        "        where tags.id == rows.id\n        select:\n            id\n"
        "    from rows\n    select:\n        id\n"
    )

    assert _gated(_project_diagnostics(tmp_path, source)) == []
    assert _located(_gated(_diagnostics(tmp_path, source))) == [
        ("PIE-S2345", 2, 5),
        ("PIE-S2351", 3, 9),
    ]


def test_def_is_gated_only_outside_single_files_and_explicit_modules(
    tmp_path: Path,
) -> None:
    """Single files and EXPLICIT_MODULES projects inline def calls; LEGACY_FLAT
    projects keep every def gated."""
    source = (
        "def f(x: Int) -> Int:\n    return x\n"
        "query q:\n    from rows\n    select:\n        id\n"
    )
    root = cli.project(
        tmp_path / "flat",
        {"main.pietto": source},
        'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n',
    )
    flat = cli.run("check", "--project", root, "--format", "json").json
    (gated,) = [d for d in flat["diagnostics"] if d["code"] == "PIE-S2379"]

    assert gated["message"] == (
        "Inline `def` functions are available only in single files and "
        "EXPLICIT_MODULES projects (schema version 2)."
    )
    location = gated["location"]
    assert (location["line"], location["column"]) == (1, 1)
    assert (location["end_line"], location["end_column"]) == (2, 13)
    for diagnostics in (
        _diagnostics(tmp_path, source),
        _project_diagnostics(tmp_path, source),
    ):
        assert "PIE-S2379" not in [d["code"] for d in diagnostics]


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        ("values(id: Int)", []),
        ("values(id: Int):\n        1\n        1", []),
        ("values(id: Int, id: Int)", [("PIE-S2001", 2, 21)]),
        ("values(id: Date)", [("PIE-S2361", 2, 16)]),
        ("values(id: Int):\n        1, 2", [("PIE-S2362", 3, 9)]),
        ("values(id: Int):\n        1 + 1", [("PIE-S2363", 3, 9)]),
        ("values(id: Int):\n        None", [("PIE-S2364", 3, 9)]),
        ("values(id: Int):\n        9223372036854775808", [("PIE-S2364", 3, 9)]),
        ("values(id: Int):" + "\n        1" * 1001, [("PIE-S2365", 2, 5)]),
    ],
)
def test_file_values_obey_the_project_literal_rules(
    tmp_path: Path, body: str, expected: list[tuple[str, int, int]]
) -> None:
    text = f"query q:\n    {body}\n"
    assert _located(_diagnostics(tmp_path, text)) == expected
    assert _located(_project_diagnostics(tmp_path, text)) == expected


def test_values_column_conflict_reports_only_the_authored_constant(
    tmp_path: Path,
) -> None:
    text = "id: Int = 2\nquery q:\n    values(id: Int)\n"
    assert _described(_diagnostics(tmp_path, text)) == [
        (
            "PIE-S2391",
            "Constant `id` is also declared as another name in this file; "
            "give the constant a name of its own.",
            1,
            1,
        )
    ]
    read = "n: Int = 2\nquery q:\n    values(id: Int):\n        n\n"
    assert _located(_diagnostics(tmp_path, read)) == [("PIE-S2363", 4, 9)]


def test_file_relation_let_scope_and_cycles(tmp_path: Path) -> None:
    prefix = "query q:\n    let local:\n        values(id: Int)\n"
    valid = prefix + "    from local\n    select local.id\n"
    assert not _diagnostics(tmp_path, valid)
    cases = [
        (valid + "query r:\n    from local\n    select id\n", "PIE-S2301"),
        (valid.replace("local", "q"), "PIE-S2001"),
        (prefix + "    values(id: Int)\n", "PIE-S2359"),
        (valid.replace("values(id: Int)", "from q\n        select id"), "PIE-S2302"),
        (
            valid.replace("values(id: Int)", "from local\n        select id"),
            "PIE-S2302",
        ),
        (valid.replace("local.id", "local.missing"), "PIE-S2102"),
    ]
    for text, code in cases:
        errors = _diagnostics(tmp_path, text)
        assert code in [error["code"] for error in errors]
        assert "$" not in str(errors)


def test_file_local_errors_use_the_authored_names_and_spans(tmp_path: Path) -> None:
    source = (
        "query q:\n    let seed:\n        values(id: Int)\n"
        "    let unused:\n        from seed\n        select seed.missing\n"
        "    from seed\n    select id\n"
    )
    assert _described(_diagnostics(tmp_path, source)) == [
        ("PIE-S2359", "Let relation unused is never read.", 4, 5),
        ("PIE-S2102", "Unknown field: seed.missing", 6, 16),
    ]
    cycle = source.replace("values(id: Int)", "from q\n        select id").replace(
        "    let unused:\n        from seed\n        select seed.missing\n", ""
    )
    assert _described(_diagnostics(tmp_path, cycle)) == [
        ("PIE-S2302", "Relation cycle detected: seed -> q -> seed", 5, 5)
    ]
    bad = "    values(id: Int):\n        None\n"
    assert _located(_diagnostics(tmp_path, f"query a:\n{bad}query b:\n{bad}")) == [
        ("PIE-S2364", 3, 9),
        ("PIE-S2364", 6, 9),
    ]


def test_file_local_relation_aliases_preserve_scope_and_any_refusal(
    tmp_path: Path,
) -> None:
    prefix = (
        "shape Row:\n    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    let local:\n        from rows\n        select id\n"
    )
    alias = "    let ref = local\n    from ref\n    select ref.id\n"
    assert not _diagnostics(tmp_path, prefix + alias)
    conflict = prefix + alias.replace("ref", "local")
    assert _described(_diagnostics(tmp_path, conflict)) == [
        ("PIE-S2604", "Duplicate query local name: local", 8, 5),
        ("PIE-S2604", "Ambiguous FROM input: local", 9, 5),
    ]
    for relation in ("local", "rows"):
        source = (
            prefix + "    from local\n"
            f"    where any(s.id == local.id for s in {relation})\n"
            "    select local.id\n"
        )
        assert _located(_diagnostics(tmp_path, source)) == [("PIE-S2334", 9, 11)]


def test_file_relation_lets_bound_the_longest_forward_path(tmp_path: Path) -> None:
    def chain(count: int) -> str:
        lets = "".join(
            f"    let x{i}:\n        from x{i + 1}\n        select id\n"
            for i in range(1, count)
        )
        return (
            f"query q:\n{lets}    let x{count}:\n        values(id: Int)\n"
            "    from x1\n    select id\n"
        )

    assert not _diagnostics(tmp_path, chain(16))
    assert _located(_diagnostics(tmp_path, chain(17))) == [("PIE-S2360", 50, 5)]
    assert _located(_diagnostics(tmp_path, chain(65))) == [("PIE-S2357", 194, 5)]


def test_file_walk_explains_only_the_authored_let(tmp_path: Path) -> None:
    source = """shape Edge:
    src: Int
    dst: Int
source edges: Edge = postgres.table("app.edges")
query result:
    let walk:
        recursive union all limit 3:
            anchor edges.src
            step edges.src, edges.dst
    from walk
    select vertex, depth
"""
    distinct = source.replace("all limit 3", "distinct").replace(", depth", "")
    empty = source.replace(" edges.src, edges.dst", "").replace(" edges.src", "")
    for walk in (source, distinct, empty):
        assert not _diagnostics(tmp_path, walk)
        path = cli.source(tmp_path, walk)
        run = cli.run("explain", path.name, "--format", "json", cwd=tmp_path)
        assert run.json["ok"] and not run.json["diagnostics"]
        (item,) = run.json["metadata"]["walks"]
        assert (item["owner"], item["name"]) == ("result", "walk")
        assert (item["location"]["line"], item["location"]["column"]) == (6, 5)
        assert item["limit"] == (None if walk == distinct else 3)
        assert item["anchor"] == ([] if walk == empty else ["edges.src"])


def test_recursive_layers_keep_the_depth_budget_and_name_the_authored_let(
    tmp_path: Path,
) -> None:
    source = """shape Edge:
    src: Int
    dst: Int
source edges: Edge = postgres.table("app.edges")
query result:
    let walk:
        recursive union all limit 8:
            anchor edges.src
            step edges.src, edges.dst
"""

    def chain(prefix: str, count: int) -> str:
        previous = "walk"
        for i in range(count):
            prefix += f"    let x{i}:\n        from {previous}\n        select vertex, depth\n"
            previous = f"x{i}"
        return f"{prefix}    from {previous}\n    select vertex, depth\n"

    expected = [
        (
            "PIE-S2360",
            "An expanded layer of let relation walk is nested 17 query blocks "
            "deep; the limit is 16.",
            6,
            5,
        )
    ]
    # Each depth consumes a source layer in addition to the authored let.
    for check in (_diagnostics, _project_diagnostics):
        for depth in (8, 12):
            walk = source.replace("limit 8", f"limit {depth}")
            assert not check(tmp_path, chain(walk, 14 - depth))
            assert _described(check(tmp_path, chain(walk, 15 - depth))) == expected
    # The recursive UNION reads its two inputs side by side, then the let
    # reads its vertex. This costs three levels in files and projects.
    distinct = source.replace("all limit 8", "distinct")
    last = chain(distinct, 13).replace(", depth", "")
    too_deep = chain(distinct, 14).replace(", depth", "")
    parallel = [
        (
            "PIE-S2360",
            f"The {part} of let relation walk is nested 17 query blocks deep; the limit is 16.",
            6,
            5,
        )
        for part in ("anchor", "step")
    ]
    for check in (_diagnostics, _project_diagnostics):
        assert not check(tmp_path, last)
        assert _described(check(tmp_path, too_deep)) == parallel
    # Empty literals expand to a filtered placeholder and the authored let.
    empty = source.replace(" edges.src, edges.dst", "").replace(" edges.src", "")
    assert not _diagnostics(tmp_path, chain(empty, 14))
    for check in (_diagnostics, _project_diagnostics):
        assert _described(check(tmp_path, chain(empty, 15))) == expected
    emitted = cli.emit_sql(tmp_path, chain(empty, 15), "postgres", "--format", "json")
    assert _described(emitted.json["diagnostics"]) == expected

    # Both the placeholder and walk cross the cap, at one authored location.
    lets = "".join(f"    let v{i}:\n        values(id: Int)\n" for i in range(64))
    excess = empty.replace("    let walk:", lets + "    let walk:")
    for check in (_diagnostics, _project_diagnostics):
        unread = check(tmp_path, empty + "    from edges\n    select src, dst\n")
        assert _described(unread) == [
            ("PIE-S2359", "Let relation walk is never read.", 6, 5)
        ]
        diagnostics = check(tmp_path, chain(excess, 0))
        assert _located(diagnostics) == [("PIE-S2357", 134, 5)] * 2
        assert "Expanding walk adds relation let 65." in diagnostics[0]["message"]


@pytest.mark.parametrize(
    ("mode", "anchor", "step", "line", "column"),
    [
        ("distinct as paths", "1", "1, 2", 3, 37),
        ("all limit 13 as paths", "1", "1, 2", 3, 41),
        ("distinct as hops", "1", "1, 2", 3, 37),
        ("all limit 13 as distances", "edges.src", "edges.src, edges.dst", 3, 9),
        ("all limit 13", "edges.src", "edges.src, edges.dst", 3, 9),
        ("all limit 0", "edges.src", "edges.src, edges.missing", 5, 29),
        ("distinct", "(1, 2, 3, 4, 5)", "1, 2", 4, 20),
        ("distinct", '(1, "x")', '(1, "x"), 2', 5, 28),
        ("distinct", '(1, "x")', '(2, "x"), (2, 1)', 5, 32),
        ("distinct", "(1, edges.src)", "(1, edges.src), (1, edges.dst)", 4, 21),
        (
            "distinct",
            "(edges.src, extra.dst)",
            "(edges.src, edges.dst), (edges.dst, edges.src)",
            4,
            32,
        ),
    ],
)
def test_invalid_recursive_output_or_key_points_to_the_authored_value(
    tmp_path: Path, mode: str, anchor: str, step: str, line: int, column: int
) -> None:
    source = f"""query q:
    let walk:
        recursive union {mode}:
            anchor {anchor}
            step {step}
    from walk
    select vertex
shape Edge:
    src: Int
    dst: Int
source edges: Edge = postgres.table("edges")
source extra: Edge = postgres.table("extra")
"""
    assert _located(_diagnostics(tmp_path, source)) == [("PIE-P1000", line, column)]


def test_literal_walk_counts_expanded_utf8_bytes(tmp_path: Path) -> None:
    # The loop emits 256 copies of the vertex. Each é occupies two bytes.
    for count in (8192, 8193):
        vertex = "é" * count
        source = f"""query q:
    let walk:
        recursive union all limit 255:
            anchor "{vertex}"
            step "{vertex}", "{vertex}"
    from walk
    select vertex, depth
"""
        found = _diagnostics(tmp_path, source)
        if count == 8192:
            assert not found
        else:
            assert _located(found) == [("PIE-P1000", 5, 8215)]
            assert "4 MiB" in found[0]["message"]
