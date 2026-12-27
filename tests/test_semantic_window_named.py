from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace

import pytest

from _pietto_cli_public import check


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice8-query-local-named-windows-v1.md"
PREFIX = (
    "shape Row:\n"
    "    id: Int\n"
    "    account_id: Int\n"
    "    value: Int\n"
    "    id_key = unique(id)\n"
    'source rows: Row = postgres.table("rows")\n'
)


def _checked(directory: Path, source: str) -> list[SimpleNamespace]:
    """`pietto check --format json` diagnostics of PREFIX + source, read as the
    analyzer's were: code, severity, message and location (line, column)."""
    return [
        SimpleNamespace(
            code=item["code"],
            severity=item["severity"],
            message=item["message"],
            location=SimpleNamespace(**item["location"]),
        )
        for item in check(directory, PREFIX + source).json["diagnostics"]
    ]


@pytest.mark.parametrize(
    "tail",
    (
        "    let broken = window\n",
        "    let multiple = window first = second\n",
        ("    order by:\n        id\n    let late = window()\n"),
    ),
)
def test_malformed_or_misplaced_named_declarations_remain_parser_negative(
    tmp_path: Path, tail: str
) -> None:
    result = check(
        tmp_path,
        PREFIX + "query invalid:\n    from rows\n    select:\n        id\n" + tail,
    )
    assert result.code == 1
    assert result.codes and all(code.startswith("PIE-P") for code in result.codes)


@pytest.mark.parametrize(
    "source",
    (
        "query q:\n    from rows\n    select:\n        result = row_number() over (id)\n",
        "query outer:\n    from rows\n    select:\n        query inner:\n            from rows\n            select:\n                id\n",
    ),
)
def test_sql_over_and_nested_query_syntax_remain_negative(
    tmp_path: Path, source: str
) -> None:
    result = check(tmp_path, PREFIX + source)
    assert result.code == 1
    assert result.codes and all(code.startswith("PIE-P") for code in result.codes)


def test_duplicate_declarations_retain_every_occurrence_and_publish_no_namespace(
    tmp_path: Path,
) -> None:
    script = (
        "query duplicate:\n"
        "    from rows\n"
        "    let repeated = window()\n"
        "    let repeated = window(\n"
        "        order by\n"
        "            id)\n"
        "    select:\n"
        "        id\n"
    )
    assert [item.code for item in _checked(tmp_path, script)] == ["PIE-S2110"]


def test_declaration_and_use_dangling_references_fail_without_cross_block_capture(
    tmp_path: Path,
) -> None:
    declaration_script = (
        "query dangling:\n"
        "    from rows\n"
        "    let child = window missing\n"
        "    select:\n"
        "        id\n"
    )
    assert [item.code for item in _checked(tmp_path, declaration_script)] == [
        "PIE-S2111"
    ]

    script = (
        "query outer:\n"
        "    from rows\n"
        "    let shared = window(\n"
        "        order by\n"
        "            id)\n"
        "    select:\n"
        "        id\n"
        "query inner:\n"
        "    from outer\n"
        "    select:\n"
        "        result = row_number() window shared\n"
    )
    assert [item.code for item in _checked(tmp_path, script)] == ["PIE-S2111"]


@pytest.mark.parametrize(
    ("declarations", "witness"),
    (
        (("let a = window a",), "a -> a"),
        (("let a = window b", "let b = window a"), "a -> b -> a"),
        (
            ("let a = window b", "let b = window c", "let c = window a"),
            "a -> b -> c -> a",
        ),
    ),
)
def test_self_two_node_and_long_cycles_reject_with_canonical_witness(
    tmp_path: Path,
    declarations: tuple[str, ...],
    witness: str,
) -> None:
    declaration_source = "".join(f"    {item}\n" for item in declarations)
    script = (
        "query cyclic:\n    from rows\n"
        + declaration_source
        + "    select:\n        id\n"
    )
    assert [
        (item.code, witness in item.message) for item in _checked(tmp_path, script)
    ] == [("PIE-S2112", True)]


@pytest.mark.parametrize(
    ("base_body", "child_body", "component"),
    (
        (
            "        partition by\n            id)\n",
            "        partition by\n            account_id)\n",
            "partition",
        ),
        (
            "        order by\n            id)\n",
            "        order by\n            account_id)\n",
            "order",
        ),
        (
            "        rows current row)\n",
            "        range current row)\n",
            "frame",
        ),
    ),
)
def test_declaration_component_repetition_rejects_without_override(
    tmp_path: Path,
    base_body: str,
    child_body: str,
    component: str,
) -> None:
    script = (
        "query conflict:\n"
        "    from rows\n"
        "    let base = window(\n"
        + base_body
        + "    let child = window base(\n"
        + child_body
        + "    select:\n"
        "        id\n"
    )
    assert [item.code for item in _checked(tmp_path, script)] == ["PIE-S2113"]


def test_extended_use_component_repetition_precedes_function_policy(
    tmp_path: Path,
) -> None:
    script = (
        "query conflict:\n"
        "    from rows\n"
        "    let base = window(\n"
        "        order by\n"
        "            id)\n"
        "    select:\n"
        "        result = row_number() window base(\n"
        "            order by\n"
        "                account_id)\n"
    )
    assert [item.code for item in _checked(tmp_path, script)] == ["PIE-S2113"]


def test_named_resolution_failure_precedes_inherited_frame_policy(
    tmp_path: Path,
) -> None:
    script = (
        "query duplicate:\n"
        "    from rows\n"
        "    let framed = window(\n"
        "        order by\n"
        "            id\n"
        "        rows current row)\n"
        "    let framed = window()\n"
        "    select:\n"
        "        result = row_number() window framed\n"
    )
    assert [item.code for item in _checked(tmp_path, script)] == ["PIE-S2110"]


def test_slice8_spec_locks_semantic_only_and_later_owner_boundaries() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "window whole",
        "window recent:",
        "window alias = recent",
        "window rolling = recent:",
        "call(...) window recent",
        "call(...) window recent:",
        "Slice 8 is semantic-only",
        "Slice 9 owns frame-value functions, modifiers, and first legal inline explicit-frame SQL activation",
        "Slice 10 owns named-window target-lowerability strategy and capability",
        "Slice 11 owns real authored advanced-window SQL E2E",
        "Add Phase 60 query-local named windows",
    ):
        assert evidence in document


def test_named_windows_share_the_let_namespace_without_a_winner(
    tmp_path: Path,
) -> None:
    script = (
        "query value_first:\n"
        "    from rows\n"
        "    let ordered = value * 2\n"
        "    let ordered = window(order by id)\n"
        "    select:\n"
        "        id\n"
        "        position = row_number() window ordered\n"
        "query window_first:\n"
        "    from rows\n"
        "    let ordered = window(order by id)\n"
        "    let ordered = value * 2\n"
        "    select:\n"
        "        id\n"
        "        position = row_number() window ordered\n"
        "query aliased:\n"
        "    let ordered = rows\n"
        "    from ordered\n"
        "    let ordered = window(order by id)\n"
        "    select:\n"
        "        id\n"
        "        position = row_number() window ordered\n"
    )
    assert [
        (
            item.code,
            item.severity,
            item.message,
            item.location.line,
            item.location.column,
        )
        for item in _checked(tmp_path, script)
    ] == [
        ("PIE-S2604", "error", "Duplicate query local name: ordered", line, 5)
        for line in (10, 17, 24)
    ]


def test_a_named_window_reads_only_the_value_lets_before_it(
    tmp_path: Path,
) -> None:
    forward = (
        "query forward:\n"
        "    from rows\n"
        "    let by_key = window(partition by key order by id)\n"
        "    let key = account_id\n"
        "    select:\n"
        "        id\n"
        "        position = row_number() window by_key\n"
    )
    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in _checked(tmp_path, forward)
    ] == [("PIE-S2330", "Let binding cannot reference a later binding: key", 9, 38)]
    # Windows still read each other in either direction, and a SELECT output
    # names a column, not a let, so it may repeat a window's name.
    backward = (
        "query backward:\n"
        "    from rows\n"
        "    let key = account_id\n"
        "    let later = window by_key\n"
        "    let by_key = window(partition by key order by id)\n"
        "    select:\n"
        "        id\n"
        "        position = row_number() window later\n"
        "        by_key = row_number() window by_key\n"
    )
    assert _checked(tmp_path, backward) == []


SHADOWED_INPUTS = (
    "shape Account:\n"
    "    id: Int\n"
    "    region: Text\n"
    "shape Flag:\n"
    "    flag: Bool\n"
    "    id: Int\n"
    'source accounts: Account = postgres.table("accounts")\n'
    'source flags: Flag = postgres.table("flags")\n'
    "table ranked:\n"
    "    from rows\n"
    "    select:\n"
    "        id\n"
    "        score = account_id * 2\n"
)
JOINED = "    from rows\n    inner join accounts on rows.account_id == accounts.id\n"
# The relation an `any` reads (a semi JOIN target before S6) is bound only
# inside the `any`, so it is no input name a let or a window cannot take.
ANY_READ = "    from rows\n    let seen = any(rows.id == flags.id for flags in flags)\n"
FIELD = "Let binding cannot shadow input field: "
RELATION = "Let binding cannot shadow input relation: "


@pytest.mark.parametrize(
    ("inputs", "name", "key", "message"),
    [
        pytest.param("    from rows\n", "rows", "id", RELATION, id="from_relation"),
        pytest.param("    from rows\n", "account_id", "id", FIELD, id="field"),
        pytest.param(JOINED, "accounts", "rows.id", RELATION, id="join_binding"),
        pytest.param(JOINED, "rows", "rows.id", RELATION, id="joined_from"),
        pytest.param(JOINED, "region", "rows.id", FIELD, id="joined_field"),
        pytest.param(JOINED, "id", "rows.id", FIELD, id="field_of_both_inputs"),
        pytest.param(ANY_READ, "flags", "id", None, id="semi_join_relation"),
        pytest.param("    from ranked\n", "score", "id", FIELD, id="table_output"),
        pytest.param("    from ranked\n", "ranked", "id", RELATION, id="table"),
        pytest.param(
            "    from rows\n"
            "    let seller = accounts\n"
            "    inner join seller on rows.account_id == seller.id\n",
            "accounts",
            "rows.id",
            RELATION,
            id="aliased_join_relation",
        ),
        # The relation an alias names for a FROM without JOINs is not an
        # input name a let cannot take.
        pytest.param(
            "    let buyer = rows\n    from buyer\n",
            "rows",
            "id",
            None,
            id="aliased_from_relation",
        ),
    ],
)
def test_a_named_window_cannot_shadow_an_input_as_a_value_let_cannot(
    tmp_path: Path, inputs: str, name: str, key: str, message: str | None
) -> None:
    head = SHADOWED_INPUTS + "query q:\n" + inputs
    line = (PREFIX + head).count("\n") + 1

    def diagnostics(value: str, use: str) -> list[tuple[str, str, int, int]]:
        source = (
            f"{head}    let {name} = {value}\n    select:\n        k = {key}\n{use}"
        )
        return [
            (item.code, item.message, item.location.line, item.location.column)
            for item in _checked(tmp_path, source)
        ]

    expected = [] if message is None else [("PIE-S2329", message + name, line, 5)]
    assert diagnostics("2", "") == expected
    assert (
        diagnostics(
            f"window(order by {key})",
            f"        position = row_number() window {name}\n",
        )
        == expected
    )
