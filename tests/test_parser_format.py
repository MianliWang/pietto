from __future__ import annotations

import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

import pytest

import _pietto_cli_public as cli_public
from _pietto_sql_emission import CONFIG, fixture as emission_fixture
import pietto.cli as cli


def _fmt(source: str) -> cli_public.Run:
    """`pietto fmt` on the source, written byte for byte."""

    with TemporaryDirectory() as folder:
        path = Path(folder, "main.pietto")
        path.write_bytes(source.encode("utf-8"))
        return cli_public.run("fmt", path)


def _formatted(source: str) -> str:
    run = _fmt(source)
    assert run.code == 0, run.err
    return run.text


def _messy(source: str) -> str:
    """The same tokens with doubled indentation, trailing blanks and blank runs."""

    lines = re.split(r"\r\n|\r|\n", source)
    return "\n".join(
        " " * (len(line) - len(line.lstrip(" "))) + line + "  " + ("\n\n" * (not line))
        for line in lines
    )


def _single_quoted(text: str) -> str:
    """A string literal with single quotes and the same value."""

    body, index = text[1:-1], 0
    written: list[str] = []
    while index < len(body):
        item = body[index : index + 2] if body[index] == "\\" else body[index]
        written.append({'\\"': '"', "'": "\\'"}.get(item, item))
        index += len(item)
    return "'" + "".join(written) + "'"


def _other_spellings(source: str) -> str:
    """The same program with each string in single quotes, a spelling fmt
    rewrites."""

    return re.sub(r'"(?:[^"\\\n]|\\.)*"', lambda m: _single_quoted(m[0]), source)


def _observed(
    path: Path, capsys: pytest.CaptureFixture[str]
) -> tuple[int, list[str], list[tuple[int, str]]]:
    """The check exit code and codes and each dialect's exit code and SQL."""

    checked = cli.main(["check", "--format", "json", str(path)])
    document = json.loads(capsys.readouterr().out)
    emitted = [
        (
            cli.main(["emit-sql", str(path), "--dialect", dialect]),
            capsys.readouterr().out,
        )
        for dialect in ("postgres", "mysql")
    ]
    return checked, [item["code"] for item in document["diagnostics"]], emitted


def _without_source_positions(output: str) -> list[Any]:
    """A project emission batch without what follows the source text: each
    module's size and digest, and the source ranges of the SQL."""

    items = json.loads(output)["items"]
    for item in items:
        del item["document"]["ranges"]
        for source in item["document"]["request"]["sources"]:
            del source["byte_count"], source["sha256"]
    return items


def test_project_fmt_lays_out_each_module_as_fmt_lays_out_one_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    item = emission_fixture("postgres", "N_imported_chain", "bag")
    (tmp_path / "pietto.toml").write_text(CONFIG, encoding="utf-8")
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    sources = {**item["source"]}
    sources["main.pietto"] += "    order by id2\n"
    # Each import and export list in parentheses with a trailing comma, each
    # string in single quotes and the order item with `asc`: fmt writes them
    # back.
    lists = r"^(export|from \S+ import) (.*)$"
    modules = {
        name: _messy(
            _other_spellings(re.sub(lists, r"\1 (\2,)", text, flags=re.M)).replace(
                "order by id2\n", "order by id2 asc\n"
            )
        )
        for name, text in sources.items()
    }
    assert "id2 asc" in modules["main.pietto"]
    for name, text in modules.items():
        (tmp_path / name).write_bytes(text.encode("utf-8"))
    emit = ["emit-sql", "--project", str(tmp_path), "--all", "--dialect", "postgres"]
    emit += ["--emission-contract", "contract.json"]

    def observed() -> tuple[int, str, int, list[Any]]:
        checked = cli.main(["check", "--project", str(tmp_path)])
        check_output = capsys.readouterr().out
        emitted = cli.main(emit)
        return (
            checked,
            check_output,
            emitted,
            _without_source_positions(capsys.readouterr().out),
        )

    expected = observed()
    assert expected[0] == expected[2] == 0 and len(expected[3]) == 3

    assert cli.main(["fmt", "--write", "--project", str(tmp_path)]) == 0

    assert sorted(modules) == ["a.pietto", "b.pietto", "main.pietto"]
    for name, text in modules.items():
        written = (tmp_path / name).read_bytes().decode("utf-8")
        assert written == _formatted(text) == _formatted(sources[name])
        assert "'" in text and ",)" in text
    assert observed() == expected


def test_the_asof_join_example_is_a_fixed_point_and_only_reindents() -> None:
    from _pietto_semantic_join_asof import CANONICAL

    assert _formatted(CANONICAL) == CANONICAL
    narrow = CANONICAL.replace("\n    ", "\n  ")
    assert narrow != CANONICAL and _formatted(narrow) == CANONICAL


_ORDERED_VALUES = """shape Sale:
    id: Int
    shop_id: Int
    plant: Text
    pot_size: Text | None
    price_cents: Int
    weight_kg: Float | None
    sold_at: Timestamp
    sale_key = unique(id)

source sales: Sale = postgres.table("nursery.sales")

query shop_plants:
    from sales
    where weight_kg is not None
    group by shop_id
    select:
        shop_id
        first_plant = first(plant, order by sold_at, id)
        latest_plant = last(plant, order by sold_at, id)
        priciest_plant = first(plant, order by price_cents desc, id)
        cheapest_plant = first(plant, order by price_cents, id)
        lightest_pot = first(pot_size, order by weight_kg, id)
"""


def test_an_order_loses_its_default_words_and_keeps_nulls_first(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """`nulls last` is the default place of `None`, as `asc` is the default
    direction; `nulls first` and `desc` stay in every order, and the SQL of
    both dialects is the same before and after."""

    explicit = """shape Sale:
    id: Int
    shop_id: Int | None
    plant: Text | None

source sales: Sale = postgres.table("nursery.sales")

query plants:
    from sales
    group by shop_id
    select:
        shop_id
        plants = string_agg(plant, ",", order by plant asc nulls last, id desc nulls last)
        place = rank() window(order by shop_id asc nulls first)
    order by shop_id desc nulls first, place nulls last
"""
    canonical = (
        explicit.replace(" asc nulls last", "")
        .replace("id desc nulls last", "id desc")
        .replace(" asc nulls first", " nulls first")
        .replace("place nulls last", "place")
    )
    assert _formatted(explicit) == canonical == _formatted(canonical)
    path = tmp_path / "sales.pietto"
    observed = []
    for text in (explicit, canonical):
        path.write_text(text, encoding="utf-8")
        observed.append(_observed(path, capsys))
    assert observed[0] == observed[1]
    checked, codes, ((postgres, sql), _) = observed[0]
    assert (checked, codes, postgres) == (0, [], 0)
    assert 'ORDER BY\n    "shop_id" DESC,' in sql


def test_grouping_sets_take_one_spelling() -> None:
    messy = """query q:
    from sales
    group by year,rollup (region,nation), grouping  sets (channel,(channel,year), ( ))
    select n = count()
"""
    formatted = """query q:
    from sales
    group by year, rollup(region, nation), grouping sets((channel), (channel, year), ())
    select n = count()
"""
    assert _formatted(messy) == formatted == _formatted(formatted)


def test_a_window_inside_an_expression_keeps_its_layout() -> None:
    messy = """query q:
    from rows
    select:
        slot = 1 if id<=2 else dense_rank()  window(order by id asc)
        share = x/sum(x)   window by_group  *100
        part = x - sum(x) window(
            partition by g
            order by id
            rows between unbounded preceding and current row   # the running total
        )*2
    qualify x>avg(x) window()*1.5
"""
    assert (
        _formatted(messy)
        == """query q:
    from rows
    select:
        slot = 1 if id <= 2 else dense_rank() window(order by id)
        share = x / sum(x) window by_group * 100
        part = x - sum(x) window(
            partition by g
            order by id
            rows between unbounded preceding and current row  # the running total
        ) * 2
    qualify x > avg(x) window() * 1.5
"""
    )


def test_first_and_last_lose_their_asc_and_keep_check_and_sql(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The `asc` rule reads the shared order item, so the internal `order by`
    of `first` and `last` (D74.11) loses its `asc` too; `last` reverses an
    omitted direction as it reverses a written `asc`, so check and both
    dialects see one program."""

    explicit = (
        _ORDERED_VALUES.replace("order by sold_at, id)", "order by sold_at asc, id)")
        .replace("order by price_cents, id)", "order by price_cents asc, id asc)")
        .replace("order by weight_kg, id)", "order by weight_kg, id asc)")
    )
    assert explicit.count(" asc") == 5
    assert _formatted(explicit) == _ORDERED_VALUES
    path = tmp_path / "sales.pietto"
    path.write_text(explicit, encoding="utf-8")
    observed = _observed(path, capsys)
    path.write_text(_ORDERED_VALUES, encoding="utf-8")
    assert _observed(path, capsys) == observed
    checked, codes, ((postgres, sql), (mysql, _)) = observed
    assert (checked, codes, postgres, mysql) == (0, [], 0, 1)
    assert "ORDER BY" in sql and " DESC" in sql
