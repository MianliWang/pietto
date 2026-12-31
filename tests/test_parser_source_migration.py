"""`pietto migrate` turns legacy existence joins into `any(...)` filters that
`pietto check` accepts. The migration's outputs and diagnostics for every source
the 0.2.3 tests used are pinned by pietto-syntax's
`the_fmt_and_migrate_test_sources_match_the_frozen_oracle`."""

from __future__ import annotations

from pathlib import Path
from tempfile import TemporaryDirectory

import pytest

import _pietto_cli_public as cli_public


def _migrate(source: str) -> str:
    """`pietto migrate` on the source: the migrated text, with no diagnostics."""

    with TemporaryDirectory() as folder:
        path = Path(folder, "main.pietto")
        path.write_bytes(source.encode("utf-8"))
        run = cli_public.run("migrate", path)
    assert (run.code, run.err) == (0, b"")
    return run.text


def _check_errors(source: str) -> list[tuple[str, int, int, str]]:
    """The errors `check` reports for a migrated single file."""

    with TemporaryDirectory() as folder:
        document = cli_public.check(Path(folder), source).json
    return [
        (
            item["code"],
            item["location"]["line"],
            item["location"]["column"],
            item["message"],
        )
        for item in document["diagnostics"]
        if item["severity"] == "error"
    ]


_EXISTENCE = (
    "shape Order:\n    id: Int not null\n    customer_id: Int\n"
    "shape Customer:\n    id: Int not null\n"
    'source orders: Order is postgres.table("orders")\n'
    'source customers: Customer is postgres.table("customers")\n'
    "query q:\n"
    "    from customers\n"
)


_EXISTENCE_MIGRATED = (
    "shape Order:\n    id: Int\n    customer_id: Int | None\n"
    "shape Customer:\n    id: Int\n"
    'source orders: Order = postgres.table("orders")\n'
    'source customers: Customer = postgres.table("customers")\n'
    "query q:\n"
    "    from customers\n"
)


@pytest.mark.parametrize(("kind", "negation"), [("semi", ""), ("anti", "not ")])
def test_existence_joins_become_any_filters_in_place(kind: str, negation: str) -> None:
    joined = (
        f"    {kind} join orders on orders.customer_id == customers.id # kept\n"
        "    let o = orders\n"
        "    left join o on o.id == customers.id\n"
        "    select: customers.id\n"
    )
    last = f"    {kind} join orders on orders.customer_id == customers.id\n"

    before_join = _migrate(_EXISTENCE + joined)
    as_where = _migrate(_EXISTENCE + last + "    select: customers.id\n")

    test = f"{negation}any(orders.customer_id == customers.id for orders in orders)"
    head = _EXISTENCE_MIGRATED
    assert before_join == head + (
        f"    where {test} # kept\n"
        "    let o = orders\n"
        "    left join o on o.id == customers.id\n"
        "    select customers.id\n"
    )
    assert as_where == head + f"    where {test}\n    select customers.id\n"
    assert (_check_errors(before_join), _check_errors(as_where)) == (
        [],
        [],
    )


def test_existence_join_binds_a_named_input_by_its_name_in_modern_source() -> None:
    source = (
        "shape Order:\n    id: Int | None\n    customer_id: Int | None\n"
        "shape Customer:\n    id: Int | None\n"
        'source orders: Order = postgres.table("orders")\n'
        'source customers: Customer = postgres.table("customers")\n'
        "query q:\n"
        "    from customers\n"
        "    let o = orders\n"
        "    anti join o on o.customer_id == customers.id and o.id is not None\n"
        "    select customers.id\n"
    )

    result = _migrate(source)

    assert result == source.replace(
        "    anti join o on o.customer_id == customers.id and o.id is not None\n",
        "    where not any(o.customer_id == customers.id and o.id is not None"
        " for o in o)\n",
    )
    assert _check_errors(result) == []


@pytest.mark.parametrize(("kind", "negation"), [("semi", ""), ("anti", "not ")])
def test_last_existence_join_stays_the_where_after_moved_named_windows(
    kind: str, negation: str
) -> None:
    # The last semi/anti JOIN becomes the relation's WHERE, so the named window
    # moved from after select is a let before it, not after it.
    result = _migrate(
        _EXISTENCE + f"    {kind} join orders on orders.customer_id == customers.id\n"
        "    select:\n"
        "        customers.id\n"
        "        n = row_number() window w\n"
        "    window w:\n"
        "        order by: customers.id\n"
    )

    assert result == _EXISTENCE_MIGRATED + (
        "    let w = window(\n"
        "        order by customers.id)\n"
        f"    where {negation}any(orders.customer_id == customers.id for orders in orders)\n"
        "    select:\n"
        "        customers.id\n"
        "        n = row_number() window w\n"
    )
    assert _migrate(result) == result
    assert _check_errors(result) == []


_CANDIDATES = (
    "shape Row:\n    id: Int | None\n"
    'source rows: Row = postgres.table("rows")\n'
    'source candidates: Row = postgres.table("candidates")\n'
    'source others: Row = postgres.table("others")\n'
    "relationship Matches(row: Row, candidate: Row):\n"
    "    row.id == candidate.id\n"
    "query q:\n"
    "    from rows\n"
)


_LATER_JOIN = "    inner join others on others.id == rows.id\n"


@pytest.mark.parametrize(
    ("before", "after"),
    [
        pytest.param(
            "    semi join candidates on candidates.id == rows.id\n",
            "    where any(candidates.id == rows.id for candidates in candidates)\n",
            id="plain",
        ),
        pytest.param(
            "    anti join candidates on any(o.id == candidates.id for o in others)\n"
            + _LATER_JOIN,
            "    where not any(any(o.id == candidates.id for o in others)"
            " for candidates in candidates)\n" + _LATER_JOIN,
            id="inner_any_over_another_relation",
        ),
        pytest.param(
            "    semi join candidates on"
            " any(candidates.id == rows.id for candidates in others)\n",
            "    where any(any(candidates.id == rows.id for candidates in others)"
            " for candidates in candidates)\n",
            id="inner_binder_of_the_name",
        ),
        pytest.param(
            "    let c = candidates\n"
            "    semi join candidates on any(item.id == candidates.id for item in c)\n",
            "    let c = candidates\n"
            "    where any(any(item.id == candidates.id for item in c)"
            " for candidates in candidates)\n",
            id="inner_any_over_a_let_alias",
        ),
        pytest.param(
            "    anti join candidates on Matches(rows, candidates)\n",
            "    where not any(Matches(rows, candidates) for candidates in candidates)\n",
            id="relationship_row_argument",
        ),
    ],
)
def test_existence_join_reading_its_name_as_the_row_migrates_byte_for_byte(
    before: str, after: str
) -> None:
    # The binder takes the JOIN binding's place: `candidates.id`, an inner
    # binder of that name and a relationship row argument keep their meaning.
    result = _migrate(_CANDIDATES + before + "    select rows.id\n")

    assert result == _CANDIDATES + after + "    select rows.id\n"
    assert _check_errors(result) == []


_UNREADABLE = (
    "shape Row:\n    id: Int\n    {field}\n"
    'source rows: Row = postgres.table("rows")\n'
    "query q:\n    from rows\n    where {test}\n    select id\n"
)


@pytest.mark.parametrize(
    ("field", "test", "column"),
    [
        # The reader of old source takes `None` and `for` for names, and the other one takes
        # neither for a field: only the error of the condition is one.
        pytest.param("label: Text | None", "id = 1", 14, id="modern"),
        pytest.param(
            "label: Text | None",
            "any(r.id == 1 for r in rows) and id = 1",
            47,
            id="any",
        ),
        pytest.param("None: Int not null", "id = 1", 14, id="old"),
    ],
)
def test_a_source_that_does_not_parse_has_the_errors_of_the_syntax_it_is_written_in(
    tmp_path: Path, field: str, test: str, column: int
) -> None:
    path = cli_public.source(tmp_path, _UNREADABLE.format(field=field, test=test))

    run = cli_public.run("migrate", path)

    assert (run.code, run.text) == (1, "")
    (line,) = run.err.decode("utf-8").splitlines()
    assert line.startswith(f"{path}:7:{column} PIE-P1000 error: Unexpected '='; ")
