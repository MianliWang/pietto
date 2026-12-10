"""Real authored pre-match conditions, through the public `pietto check`,
`pietto check --project` and `pietto emit-sql`."""

from pathlib import Path
import json

import pytest

from _pietto_cli_public import emit_sql, run
from _pietto_project_check import _check
from _pietto_project_join import BASE, _source
from _pietto_semantic_check import check
from _pietto_semantic_join_facts import located
from _pietto_semantic_joins import JOIN_PREFIX
from pietto import cli
from pietto.parser_api import parse_source
from dataclasses import replace
from _pietto_project_join import _completed
from pietto._project import project_join_conditions as conditions

_MODES = ("loose", "checked", "strict")


def _project(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str
) -> list[tuple[str, str, int, int]]:
    """`check --project` of a one-file project: (code, message, line, column)."""

    tmp_path.mkdir(parents=True, exist_ok=True)
    return [
        (code, message, line, column)
        for code, _path, line, column, message in _check(
            tmp_path, capsys, {"main.pietto": source}
        )
    ]


def _unknown(name: str, line: int = 12, column: int = 21) -> tuple[str, str, int, int]:
    return ("PIE-S2335", f"JOIN ON reference is unknown: {name}", line, column)


_AGGREGATE = ("PIE-S2335", "Aggregate expressions are unavailable in JOIN ON.", 12, 21)


@pytest.mark.parametrize(
    "predicate",
    (
        "lhs.id == r.id",
        "lhs.allow_any",
        "lhs.id + 1 > 0",
        "Link(lhs, r) and r.key > 0 and r.key > 0",
        "lhs.key == r.key or lhs.allow_any",
    ),
)
def test_a_bool_condition_completes_the_project_relation(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], predicate: str
) -> None:
    """A Bool `on`, a relationship call beside repeated filters, or a
    disjunction that proves no key, is a complete JOIN condition."""

    assert _project(tmp_path, capsys, _source(predicate)) == []


@pytest.mark.parametrize(
    ("predicate", "expected"),
    (
        ("1", ("PIE-S2202", "Expected Bool expression in JOIN ON", 12, 21)),
        ("missing.id == r.id", _unknown("missing.id")),
        ("sum(r.id) > 0", _AGGREGATE),
    ),
)
def test_invalid_conditions_retain_exact_additive_diagnostics(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    predicate: str,
    expected: tuple[str, str, int, int],
) -> None:
    assert _project(tmp_path, capsys, _source(predicate)) == [expected]


_NO_ON = (
    "PIE-S2333",
    "Project relation semantic completion is unavailable: result "
    "(JOIN r: write `on` with the condition that matches lhs to rhs)",
    12,
    5,
)
_UNKNOWN_BINDING = ("PIE-S2335", "JOIN source binding is unknown.", 12, 5)


# SEMI and ANTI have no JOIN spelling: only an `any` filter before a later JOIN
# makes one.
@pytest.mark.parametrize("kind", ("inner", "left", "cross", "right", "full"))
@pytest.mark.parametrize(
    "predicate", (None, "Link(lhs, r)", "Link(lhs, r) and r.key > 0")
)
def test_explicit_condition_kind_dispatch(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str, predicate: str | None
) -> None:
    """Only a CROSS JOIN goes without `on`, and it takes none."""

    found = _project(tmp_path, capsys, _source(predicate, kind=kind))
    if (predicate is None) is (kind == "cross"):
        assert found == []
    elif kind == "cross":
        assert found == [("PIE-S2336", "CROSS JOIN cannot have ON or VIA.", 12, 5)]
    else:
        assert found == ([_UNKNOWN_BINDING] if kind in ("right", "full") else []) + [
            _NO_ON
        ]


@pytest.mark.parametrize(
    "predicate",
    (
        "r.key is None",
        "r.key is not None",
        "r.key > 0",
        "lhs.id == r.id and lhs.id == r.id",
        "lhs.allow_any",
        "lhs.id + r.id > 0",
        "lhs.allow_any or r.allow_any",
        "lhs.id == r.id and (lhs.key == r.key or lhs.allow_any)",
    ),
)
def test_null_tests_comparisons_and_bool_fields_are_ready_conditions(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], predicate: str
) -> None:
    assert _project(tmp_path, capsys, _source(predicate)) == []


def test_nullable_bool_and_current_outer_join_inputs(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert _project(tmp_path, capsys, _source("lhs.allow_any", kind="left")) == []


@pytest.mark.parametrize("kind", ("left", "inner"))
def test_previous_join_nullability_is_retained_without_prefix_ir(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str
) -> None:
    source = _source("Link(lhs, r)", kind=kind).replace(
        "    select:\n",
        "    let last = rhs\n    left join last on r.id == last.id\n    select:\n",
    )
    assert _project(tmp_path, capsys, source) == []


def test_extra_filter_preserves_matched_key_upper_bound_without_coverage(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    from _pietto_project_join_full import _unique_source

    source = _unique_source("left", "Link(lhs, r) and r.key > 0")
    assert _project(tmp_path, capsys, source) == []


@pytest.mark.parametrize(
    ("predicate", "expected"),
    (
        (
            "id == 1",
            (
                "PIE-S2335",
                "JOIN ON reference is ambiguous: id; write lhs.id or r.id",
                12,
                21,
            ),
        ),
        ("r.missing == 1", _unknown("r.missing")),
        ("outer.id == 1", _unknown("outer.id")),
    ),
)
def test_reference_buckets_never_choose_winners(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    predicate: str,
    expected: tuple[str, str, int, int],
) -> None:
    assert _project(tmp_path, capsys, _source(predicate)) == [expected]


def test_self_use_keeps_exact_input_field_and_distinct_bindings(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _source("lhs.id == r.id").replace(
        "let r = rhs\n    inner join r", "let r = lhs\n    inner join r"
    )
    assert _project(tmp_path, capsys, source) == []


def _duplicate_alias_source() -> str:
    return (
        _source("lhs.id == lhs.id")
        .replace("let r = rhs", "let lhs = rhs")
        .replace("join r on", "join lhs on")
    )


def _ambiguous_joins(source: str) -> list[tuple[str, str, int, int]]:
    return [
        ("PIE-S2604", "Ambiguous JOIN input: lhs", number, 5)
        for number, line in enumerate(source.split("\n"), 1)
        if line == "    inner join lhs on lhs.id == lhs.id"
    ]


def test_duplicate_alias_is_not_resolved_by_field_or_type(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _duplicate_alias_source()
    assert parse_source(source, path="main.pietto").diagnostics == ()
    assert _project(tmp_path, capsys, source) == _ambiguous_joins(source)
    assert len(_ambiguous_joins(source)) == 1


def test_later_binding_reference_is_forward(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _source("later.id == r.id").replace(
        "    select:\n",
        "    let later = rhs\n    inner join later on lhs.id == later.id\n    select:\n",
    )
    assert _project(tmp_path, capsys, source) == [
        ("PIE-S2335", "JOIN ON reference is forward: later.id", 12, 21)
    ]


@pytest.mark.parametrize(
    ("predicate", "expected"),
    (
        ("local > 0", _unknown("local")),
        ("projected > 0", _unknown("projected")),
        ("sum(r.id) > 0", _AGGREGATE),
    ),
)
def test_current_block_later_stage_values_do_not_leak(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    predicate: str,
    expected: tuple[str, str, int, int],
) -> None:
    source = _source(predicate).replace(
        "    select:\n",
        "    let local = lhs.id\n    select:\n        projected = lhs.id\n",
    )
    assert _project(tmp_path, capsys, source) == [expected]


def test_available_exported_projection_is_an_input(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _source("view.renamed == r.id")
    source = source.replace(
        "query result:\n",
        "table view:\n    from lhs\n    select:\n        renamed = id\nquery result:\n",
    )
    source = source.replace(
        "query result:\n    from lhs", "query result:\n    from view"
    )
    # The `on` reads view.renamed; only the SELECT's `lhs.id` names no input.
    assert _project(tmp_path, capsys, source) == [
        ("PIE-S2102", "Unknown field: lhs.id", 18, 14)
    ]


@pytest.mark.parametrize("mode", _MODES)
def test_single_file_condition_keeps_its_exact_join_in_sql(
    tmp_path: Path, mode: str
) -> None:
    source = _source("lhs.id == r.id")
    assert check(source, "main.pietto", "--check-mode", mode).diagnostics == ()
    emitted = emit_sql(tmp_path, source, "postgres", "--check-mode", mode)
    assert (emitted.code, emitted.err) == (0, b"")
    assert emitted.text.endswith(
        'FROM "lhs" AS "lhs"\nINNER JOIN "rhs" AS "r" ON "lhs"."id" = "r"."id";\n'
    )


def test_duplicate_alias_reports_every_ambiguous_join_occurrence(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _duplicate_alias_source()
    source += "query repeated:" + source.split("query result:", 1)[1]
    assert parse_source(source, path="main.pietto").diagnostics == ()
    assert len(_ambiguous_joins(source)) == 2
    assert _project(tmp_path, capsys, source) == _ambiguous_joins(source)


@pytest.mark.parametrize("predicate", ("row_number() window ordered", "rn < 2"))
def test_window_and_current_window_alias_are_unavailable(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], predicate: str
) -> None:
    source = (
        _source(predicate).replace(
            "    select:\n", "    let ordered = window(order by lhs.id)\n    select:\n"
        )
        + "        rn = row_number() window ordered\n"
    )
    if predicate == "row_number() window ordered":
        parsed = parse_source(source)
        assert parsed.ast is None
        assert parsed.diagnostics[0].code == "PIE-P1000"
        return
    assert _project(tmp_path, capsys, source) == [_unknown("rn")]


def test_unknown_project_field_type_is_unavailable(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = "shape Identifier:\n    code: Text\n" + _source(
        "lhs.key == r.key"
    ).replace("key: Int | None", "key: Identifier | None")
    unavailable = ("PIE-S2335", "JOIN ON reference is unavailable.")
    assert _project(tmp_path, capsys, source) == [
        (*unavailable, 14, 21),
        (*unavailable, 14, 32),
    ]


def test_an_enum_project_field_type_is_available(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A field of an enum is typed as that enum, as in a single file, so an
    `on` that compares two such fields is ready. Before, the enum was of
    unknown type and the condition unavailable."""
    source = "enum Identifier:\n    first\n    second\n" + _source(
        "lhs.key == r.key"
    ).replace("key: Int | None", "key: Identifier | None")
    assert _project(tmp_path, capsys, source) == []


def test_set_input_and_independent_valid_branches_survive(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _source("lhs.id == r.id")
    source = source.replace(
        "query result:\n",
        "table combined:\n    union all lhs, rhs\nquery result:\n",
    ).replace("let r = rhs\n    inner join r", "let r = combined\n    inner join r")
    source += "query valid:\n    from lhs\n    select:\n        id\n"
    assert _project(tmp_path, capsys, source) == []


def test_join_effective_input_uses_current_slice4_authority(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _source("lhs.id == r.id").replace("query result:", "table joined:")
    source += "query downstream:\n    from joined\n    let last = rhs\n    inner join last on joined.id == last.id\n    select:\n        id = joined.id\n"
    assert _project(tmp_path, capsys, source) == []


@pytest.mark.parametrize("kind", ("inner", "left"))
def test_distinct_producer_uses_current_condition_authority(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str
) -> None:
    source = (
        BASE
        + f"""query d:
    from lhs
    select distinct:
        id
query result:
    from d
    let r = rhs
    {kind} join r on d.id == r.id
    select:
        id = d.id
"""
    )
    assert _project(tmp_path, capsys, source) == []


@pytest.mark.parametrize("schema", (1, 2))
def test_project_check_admits_only_completed_explicit_module_conditions(
    tmp_path: Path, schema: int
) -> None:
    (tmp_path / "pietto.toml").write_text(
        f'schema_version = {schema}\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(_source("lhs.id == r.id"))
    result = run("check", "--project", str(tmp_path), "--format", "json")
    assert (result.code, result.err) == (int(schema == 1), b"")
    assert result.codes == (["PIE-S2334"] if schema == 1 else [])


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize("mode", _MODES)
@pytest.mark.parametrize("valid", (False, True))
def test_public_sql_condition_admission_and_no_partial_artifact(
    tmp_path: Path, capsys, dialect: str, mode: str, valid: bool
) -> None:
    path = tmp_path / "main.pietto"
    path.write_text(
        _source("lhs.id == r.id" if valid else "1").replace(
            "postgres.table", f"{dialect}.table"
        )
    )
    for command in (
        ["check", str(path), "--format", "json"],
        ["emit-sql", str(path), "--dialect", dialect, "--format", "json"],
    ):
        assert cli.main([*command, "--check-mode", mode]) == (0 if valid else 1)
        captured = capsys.readouterr()
        assert not captured.err
        document = json.loads(captured.out)
        assert document["ok"] is valid
        if valid:
            assert document["diagnostics"] == []
            if command[0] == "emit-sql":
                assert document["artifacts"]
        else:
            assert not document.get("artifacts", [])
            assert [d["code"] for d in document["diagnostics"]] == ["PIE-S2202"]


def test_package_root_boundary_precedes_condition_analysis(tmp_path: Path) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 3\n[package]\npath = "pkg"\nnamespace = "test"\nname = "example"\nversion = "1.0.0"\nsha256 = "'
        + "a" * 64
        + '"\n'
    )
    (tmp_path / "main.pietto").write_text(_source("lhs.id == r.id"))
    result = run("check", "--project", str(tmp_path), "--format", "json")
    assert result.code != 0
    assert (
        "package-root project is read by explain --project"
        in (result.out + result.err).decode()
    )
    assert "PIE-S23" not in result.text


# The `on` of JOIN c is at line 23, column 21: the binder of an `any` before a
# later JOIN (a hidden SEMI JOIN), a later binding, a `let` name and an unused
# def around it.
_ON_TEMPLATE = (
    JOIN_PREFIX + "query q:\n    from orders\n    let gone = regions\n"
    "    where any(gone.id == orders.amount for gone in gone)\n"
    "    let c = customers\n    inner join c on {}\n"
    "    let later = regions\n    cross join later\n"
    "    let big = 1\n    select:\n        x = orders.id\n"
    "def inc(x: Int) -> Int | None: return x + 1\n"
)


def _located(source: str) -> list[tuple[str, str, int, int]]:
    return located(check(source).diagnostics)


@pytest.mark.parametrize(
    ("condition", "expected"),
    (
        ("gone.id == 1", "JOIN ON reference is unknown: gone.id"),
        ("customers.id == 1", "JOIN ON reference is unknown: customers.id"),
        ("c.nope == 1", "JOIN ON reference is unknown: c.nope"),
        ("c.name.x == 1", "JOIN ON reference is unknown: c.name.x"),
        ("big == 1", "JOIN ON reference is unknown: big"),
        ("label == 1", "JOIN ON reference is unknown: label"),
        ("later.id == 1", "JOIN ON reference is forward: later.id"),
        ("id == 1", "JOIN ON reference is ambiguous: id; write orders.id or c.id"),
    ),
)
def test_single_file_join_on_references_resolve_against_the_on_row(
    condition: str, expected: str
) -> None:
    # The failed reference explains the condition's unknown type: no further error.
    assert _located(_ON_TEMPLATE.format(condition)) == [("PIE-S2335", expected, 23, 21)]


def test_single_file_join_on_reads_are_typed_from_their_own_row() -> None:
    assert _located(
        _ON_TEMPLATE.format("c.id == orders.customer_id and later.id == 1")
    ) == [("PIE-S2335", "JOIN ON reference is forward: later.id", 23, 52)]
    assert _located(_ON_TEMPLATE.format("c.id == orders.customer_id")) == []


@pytest.mark.parametrize(
    ("condition", "expected"),
    (
        pytest.param(
            "count() > 1",
            ("PIE-S2335", "Aggregate expressions are unavailable in JOIN ON."),
            id="aggregate",
        ),
        pytest.param(
            "orders.amount + 1",
            ("PIE-S2202", "Expected Bool expression in JOIN ON"),
            id="not_bool",
        ),
        pytest.param(
            'orders.id == "x"',
            (
                "PIE-S2105",
                "Invalid operands for operator ==: expected comparable operands",
            ),
            id="operands_once",
        ),
        pytest.param(
            "inc(orders.customer_id) == c.id",
            (
                "PIE-S2395",
                "Invalid argument for def inc at position 1 (x): expected Int, "
                "got Int | None",
            ),
            id="def_argument_reads_the_on_row",
        ),
    ),
)
def test_single_file_join_on_typing_reports_each_error_once(
    condition: str, expected: tuple[str, str]
) -> None:
    assert _located(_ON_TEMPLATE.format(condition)) == [(*expected, 23, 21)]
    assert _located(_ON_TEMPLATE.format("inc(c.id) == orders.id")) == []


_UNAVAILABLE = (
    "PIE-S2202",
    "JOIN ON expression type is unavailable; the fields it reads need known types.",
    21,
    21,
)


@pytest.mark.parametrize(
    ("condition", "expected"),
    (
        pytest.param("o.v", [_UNAVAILABLE], id="unknown_condition"),
        pytest.param("o.v == orders.id", [_UNAVAILABLE], id="comparison"),
        pytest.param("o.v is not None", [_UNAVAILABLE], id="null_test"),
        pytest.param("inc(o.v) == orders.id", [_UNAVAILABLE], id="def_argument"),
        pytest.param(
            "upper(o.v)",
            [("PIE-S2202", "Expected Bool expression in JOIN ON", 21, 21)],
            id="known_not_bool",
        ),
        pytest.param(
            'o.v == orders.id and orders.id == "x"',
            [
                (
                    "PIE-S2105",
                    "Invalid operands for operator ==: expected comparable operands",
                    21,
                    42,
                )
            ],
            id="operand_error",
        ),
        pytest.param("o.w == orders.id", [], id="known_field"),
    ),
)
def test_single_file_join_on_that_reads_a_field_of_unknown_type_is_refused(
    condition: str, expected: list[tuple[str, str, int, int]]
) -> None:
    """`odd.v` calls an unknown function, so its type is unknown."""

    # One diagnostic per `on`: a known non-Bool type or an operand error
    # inside it is reported instead of the unknown type.
    assert _located(
        JOIN_PREFIX + "query q:\n    from orders\n    let o = odd\n"
        f"    inner join o on {condition}\n"
        "    select:\n        x = orders.id\n"
        "table odd:\n    from orders\n    select:\n        v = nosuch(orders.id)\n"
        "        w = orders.id\n"
        "def inc(x: Int) -> Int | None: return x + 1\n"
    ) == [*expected, ("PIE-S2103", "Unknown function: nosuch", 27, 13)]


# Each field is the argument of a def that takes a value that is never None,
# at line 23, 24 and 25 in select order.
_NULLABLE_ARGUMENT = {
    "orders.customer_id": ("need", "Int", 23),
    "c.region_id": ("need", "Int", 24),
    "c.active": ("flag", "Bool", 25),
}


@pytest.mark.parametrize(
    ("join", "proven"),
    (
        pytest.param(
            "orders.customer_id == c.id and c.region_id is not None and c.active",
            {"orders.customer_id", "c.region_id", "c.active"},
            id="comparison_null_test_and_bool_field",
        ),
        pytest.param(
            "orders.customer_id == c.id or c.active",
            set(),
            id="disjunction",
        ),
        pytest.param(
            "orders.customer_id > 0",
            {"orders.customer_id"},
            id="earlier_input_against_a_literal",
        ),
        pytest.param(
            "c.region_id is None",
            set(),
            id="null_test",
        ),
        pytest.param(
            "order_customer(orders, c) and c.region_id > 0",
            {"orders.customer_id", "c.region_id"},
            id="relationship_and_on",
        ),
    ),
)
def test_single_file_inner_join_proofs_make_fields_non_null(
    join: str, proven: set[str]
) -> None:
    source = (
        JOIN_PREFIX
        + "query q:\n    from orders\n    let c = customers\n"
        + f"    inner join c on {join}\n"
        + "    select:\n        a = need(orders.customer_id)\n"
        + "        b = need(c.region_id)\n        d = flag(c.active)\n"
        + "def need(x: Int) -> Int: return x\n"
        + "def flag(x: Bool) -> Bool: return x\n"
    )
    assert _located(source) == [
        (
            "PIE-S2395",
            f"Invalid argument for def {name} at position 1 (x): expected {kind}, "
            f"got {kind} | None",
            line,
            13,
        )
        for field, (name, kind, line) in _NULLABLE_ARGUMENT.items()
        if field not in proven
    ]


def test_single_file_join_proof_needs_one_binding_for_its_field() -> None:
    assert _located(
        JOIN_PREFIX + "query q:\n    from customers\n"
        "    let peer = customers\n"
        "    inner join peer on region_id is not None\n"
        "    select:\n        x = customers.id\n"
    ) == [
        (
            "PIE-S2335",
            "JOIN ON reference is ambiguous: region_id; write customers.region_id "
            "or peer.region_id",
            21,
            24,
        )
    ]


@pytest.mark.parametrize(
    "source",
    (
        pytest.param(
            "shape Row:\n"
            "    id: Int\n"
            'source lhs: Row = postgres.table("lhs")\n'
            'source rhs: Row = postgres.table("rhs")\n'
            "relationship Same(a: Row, b: Row):\n"
            "    a.id == b.id\n"
            "query result:\n"
            "    from lhs\n"
            "    inner join rhs on Same(lhs, rhs) and Same(lhs, rhs)\n"
            "    where Same(lhs, rhs) or not Same(lhs, rhs)\n"
            "    select matched = Same(lhs, rhs), id = lhs.id\n",
            id="relationship_calls_in_on_where_and_select",
        ),
        pytest.param(
            "shape Row:\n"
            "    id: Int\n"
            "    active: Bool\n"
            'source lhs: Row = postgres.table("lhs")\n'
            'source rhs: Row = postgres.table("rhs")\n'
            'source last: Row = postgres.table("last")\n'
            "relationship Active(row: Row):\n"
            "    row.active\n"
            "query result:\n"
            "    from lhs\n"
            "    left join rhs on lhs.id == rhs.id\n"
            "    inner join last on Active(rhs)\n"
            "    select id = lhs.id\n",
            id="predicate_over_an_outer_join_input",
        ),
        pytest.param(
            "shape Order:\n    id: Int\n    threshold: Int | None\n"
            "shape Customer:\n    id: Int\n    customers: Int\n"
            'source orders: Order = postgres.table("orders")\n'
            'source customers: Customer = postgres.table("customers")\n'
            "query result:\n    from orders\n"
            "    let customers = orders.threshold\n"
            "    where any(buyer.id > customers for buyer in customers)\n"
            "    select id = orders.id\n",
            id="tail_any_reads_a_let_before_an_inner_field",
        ),
        pytest.param(
            "shape Row:\n    id: Int\n"
            'source lhs: Row = postgres.table("lhs")\n'
            'source rhs: Row = postgres.table("rhs")\n'
            'source last: Row = postgres.table("last")\n'
            'source candidates: Row = postgres.table("candidates")\n'
            "relationship Same(a: Row, b: Row):\n    a.id == b.id\n"
            "query result:\n    from lhs\n"
            "    left join rhs on lhs.id == rhs.id\n"
            "    inner join last on any(Same(rhs, candidate) for candidate in candidates) or last.id == lhs.id\n"
            "    select id = lhs.id\n",
            id="any_in_on_reads_a_nullable_prefix",
        ),
        pytest.param(
            "shape Row:\n    id: Int\n"
            'source lhs: Row = postgres.table("lhs")\n'
            'source rhs: Row = postgres.table("rhs")\n'
            'source candidates: Row = postgres.table("candidates")\n'
            "query result:\n    from lhs\n"
            "    left join rhs on lhs.id == rhs.id\n"
            "    where any(candidate.id == rhs.id for candidate in candidates) or lhs.id > 0\n"
            "    select matched = any(candidate.id == rhs.id for candidate in candidates) or any(candidate.id == lhs.id for candidate in candidates)\n",
            id="any_binders_in_where_and_select",
        ),
    ),
)
def test_project_predicates_and_any_values_complete(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str
) -> None:
    """Relationship calls in `on`, WHERE and SELECT, a predicate over an outer
    JOIN's input, and `any(...)` binders that shadow a `let` or read a
    NULL-extended input complete the project relation."""

    assert _project(tmp_path, capsys, source) == []


_UNKNOWN_ON_CALL = """shape Order:
    id: Int
    customer_id: Int | None
shape Customer:
    id: Int
    name: Text
source orders: Order = postgres.table("orders")
source customers: Customer = postgres.table("customers")
query q:
    from orders
    let c = customers
    inner join c on {on}
    select:
        x = orders.id
"""


def _project_located(root: Path, files: dict[str, str], capsys) -> list:
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    for name, text in files.items():
        (root / name).write_text(text, encoding="utf-8")
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    return [
        (
            d["code"],
            d["message"],
            d["location"]["path"],
            d["location"]["line"],
            d["location"]["column"],
        )
        for d in json.loads(capsys.readouterr().out)["diagnostics"]
    ]


@pytest.mark.parametrize(
    ("on", "name"),
    (
        ("order_customer(orders, c)", "order_customer"),
        ("lowr(orders) == c.name", "lowr"),
        ("nosuch(orders, c, 1)", "nosuch"),
    ),
)
def test_an_unknown_call_in_on_reports_the_call_not_its_rows(
    tmp_path: Path, capsys, on: str, name: str
) -> None:
    """A bare JOIN input passed to an unknown function, as to a relationship
    the file does not declare, is a row, not an unknown ON reference: the
    call alone is reported (PIE-S2103), in a single file and in a project."""

    source = _UNKNOWN_ON_CALL.format(on=on)
    assert parse_source(source).diagnostics == ()
    message = f"Unknown function: {name}"
    assert _located(source) == [("PIE-S2103", message, 12, 21)]
    assert _project_located(tmp_path / "p", {"main.pietto": source}, capsys) == [
        ("PIE-S2103", message, "main.pietto", 12, 21)
    ]


_UNKNOWN_TAIL_CALL = """shape Order:
    id: Int
    customer_id: Int | None
shape Customer:
    id: Int
    name: Text
source orders: Order = postgres.table("orders")
source customers: Customer = postgres.table("customers")
query q_where:
    from orders
    let c = customers
    inner join c on orders.customer_id == c.id
    where order_customer(orders, c)
    select:
        x = orders.id
query q_let:
    from orders
    let c = customers
    inner join c on orders.customer_id == c.id
    let m = order_customer(orders, c)
    select:
        x = orders.id
        m
query q_any:
    from orders
    where any(order_customer(orders, c) for c in customers)
    select:
        x = id
"""


def test_an_unknown_call_in_where_let_or_any_reports_the_call_not_its_rows(
    tmp_path: Path, capsys
) -> None:
    """The callee is resolved before its arguments, in WHERE, a `let` and an
    `any(...)` as in `on`: a call of a relationship the file does not declare
    is PIE-S2103, and its rows are no unknown fields or ANY references, in a
    single file and in a project."""

    assert parse_source(_UNKNOWN_TAIL_CALL).diagnostics == ()
    message = "Unknown function: order_customer"
    expected = [
        ("PIE-S2103", message, 13, 11),
        ("PIE-S2103", message, 20, 13),
        ("PIE-S2103", message, 26, 15),
    ]
    assert _located(_UNKNOWN_TAIL_CALL) == expected
    assert _project_located(
        tmp_path / "p", {"main.pietto": _UNKNOWN_TAIL_CALL}, capsys
    ) == [
        (code, text, "main.pietto", line, column)
        for code, text, line, column in expected
    ]


def test_a_relationship_of_another_module_says_how_to_import_it(
    tmp_path: Path, capsys
) -> None:
    head, query = _UNKNOWN_ON_CALL.split("query q:\n")
    models = (
        head
        + "relationship order_customer(o: Order, c: Customer): o.customer_id == c.id\n"
        + "export (\n    shape Order,\n    shape Customer,\n    source orders,\n"
        + "    source customers)\n"
    )
    main = (
        'from "models.pietto" import (\n    shape Order,\n    shape Customer,\n'
        "    source orders,\n    source customers)\n"
        + "query q:\n"
        + query.format(on="order_customer(orders, c)")
    )
    assert _project_located(
        tmp_path / "p", {"main.pietto": main, "models.pietto": models}, capsys
    ) == [
        (
            "PIE-S2103",
            "Unknown function: order_customer; order_customer is a relationship "
            "declared but not exported by models.pietto: export it there with "
            "export relationship order_customer, then import it with from "
            '"models.pietto" import relationship order_customer',
            "main.pietto",
            9,
            21,
        )
    ]


def test_a_relationship_of_another_module_is_named_in_where_let_and_any(
    tmp_path: Path, capsys
) -> None:
    head, queries = _UNKNOWN_TAIL_CALL.split("query q_where:\n")
    models = (
        head
        + "relationship order_customer(o: Order, c: Customer): o.customer_id == c.id\n"
        + "export (\n    shape Order,\n    shape Customer,\n    source orders,\n"
        + "    source customers)\n"
    )
    main = (
        'from "models.pietto" import (\n    shape Order,\n    shape Customer,\n'
        "    source orders,\n    source customers)\n" + "query q_where:\n" + queries
    )
    message = (
        "Unknown function: order_customer; order_customer is a relationship "
        "declared but not exported by models.pietto: export it there with "
        "export relationship order_customer, then import it with from "
        '"models.pietto" import relationship order_customer'
    )
    assert _project_located(
        tmp_path / "p", {"main.pietto": main, "models.pietto": models}, capsys
    ) == [
        ("PIE-S2103", message, "main.pietto", 10, 11),
        ("PIE-S2103", message, "main.pietto", 17, 13),
        ("PIE-S2103", message, "main.pietto", 23, 15),
    ]


def test_foreign_root_and_forged_positive_are_rejected(tmp_path: Path) -> None:
    local = _completed(tmp_path / "local", _source("lhs.id == r.id"))
    foreign = _completed(tmp_path / "foreign", _source("lhs.id == r.id"))
    fact = local.roots.join_conditions.entries[0]
    with pytest.raises(ValueError, match="exact"):
        replace(fact, use=foreign.roots.join_conditions.entries[0].use)
    with pytest.raises((ValueError, TypeError), match="init=False"):
        replace(fact, ready=True)


@pytest.mark.parametrize(
    "predicate, proofs",
    (
        ("r.key is None", 0),
        ("r.key is not None", 1),
        ("r.key > 0", 1),
        ("lhs.id == r.id and lhs.id == r.id", 4),
        ("lhs.allow_any", 1),
        ("lhs.id + r.id > 0", 0),
        ("lhs.allow_any or r.allow_any", 0),
        ("lhs.id == r.id and (lhs.key == r.key or lhs.allow_any)", 2),
    ),
)
def test_sound_ordered_null_rejection_proofs(
    tmp_path: Path, predicate: str, proofs: int
) -> None:
    fact = _completed(tmp_path, _source(predicate)).roots.join_conditions.entries[0]
    assert fact.ready
    assert len(fact.null_rejections) == proofs
    for proof in fact.null_rejections:
        assert proof.condition is fact
        assert proof.field is proof.reference.target
        assert any(proof.reference is reference for reference in fact.references)
        assert proof.field.environment is fact.environment
    if proofs:
        with pytest.raises(ValueError, match="exact"):
            replace(fact.null_rejections[0], conjunct_position=100)


def test_condition_rejects_equal_looking_foreign_input_root(tmp_path: Path) -> None:
    local = _completed(tmp_path / "local", _source("lhs.id == r.id"))
    foreign = _completed(tmp_path / "foreign", _source("lhs.id == r.id"))
    root = local.roots.join_conditions
    ledger = root.uses.ledgers[0]
    foreign_target = foreign.roots.join_conditions.entries[0].use.target_binding
    graft = replace(
        ledger.bindings[1], target=foreign_target.target, output=foreign_target.output
    )
    use = replace(ledger.uses[0], target_binding=graft)
    grafted_ledger = replace(ledger, bindings=(ledger.bindings[0], graft), uses=(use,))
    grafted_uses = replace(root.uses, ledgers=(grafted_ledger,))
    with pytest.raises(ValueError, match="exact"):
        conditions.build_project_join_conditions(grafted_uses)


def test_field_reference_and_proof_constructors_enforce_membership(
    tmp_path: Path,
) -> None:
    source = _source("lhs.id == r.id and lhs.key == r.key")
    local = _completed(tmp_path / "local", source).roots.join_conditions.entries[0]
    foreign = _completed(tmp_path / "foreign", source).roots.join_conditions.entries[0]
    local_field = local.references[0].target
    foreign_field = foreign.references[0].target
    assert local_field is not None and foreign_field is not None
    for attribute in ("binding", "input_field", "nullability", "value_type"):
        with pytest.raises((ValueError, TypeError), match="init=False"):
            replace(
                local_field,
                **{attribute: getattr(foreign_field, attribute)},
            )
    with pytest.raises(ValueError, match="exact"):
        replace(local.null_rejections[0], reference=foreign.references[0])
    with pytest.raises(ValueError, match="exact"):
        replace(local.references[0], position=1000)
    with pytest.raises(ValueError, match="exact"):
        replace(local_field, position=-1)
