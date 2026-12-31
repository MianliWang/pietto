"""Rules K, C and W of rewrite rule set v2 (docs/language.md, Rewrite rules), the default.

A relation that groups, or whose windows part its rows, computes only the groups
and partitions whose key its reader can keep (K), and a LEFT JOIN joins only the
rows that its aggregates count (C): files and projects, PostgreSQL and
MySQL. ``--rewrite-rules off`` writes the statement as authored, and so does
every statement without such a relation. On MySQL a relation that is joined with
its own total, or its own row one key before, is read once. The laws' premises,
one program without each, are tests of the crate
(``pietto-semantic/tests/needed_rows.rs`` and ``read_once.rs``);
that the rows stay is a property of random programs on both servers
(``tests/_pietto_harness_needed_rows.py``).
"""

from __future__ import annotations

import json
from pathlib import Path
import re
from time import process_time
from typing import Any

import pytest

from _pietto_harness_needed_rows import project, single
from _pietto_project_package import _TreePackage, _write_package_tree
from pietto.cli import main
from pietto.compiler import compile_all_sql, compile_sql
from pietto.execution import compile_query, export_bundle

pytestmark = pytest.mark.ci_workload("general-runtime")

GROUPS = """query per_k:
    from f
    group by k
    select k, total = count(v)

"""
FIRST = """query first:
    from f
    select id, k, t, v
    qualify row_number() window(partition by k order by id) == 1

"""
PARTNER = (
    GROUPS
    + """query main:
    from p
    inner join per_k on per_k.k == p.pid
    where p.tag == "a"
    select pid = p.pid, total = per_k.total
"""
)
OWN = (
    FIRST
    + """query main:
    from first
    where t == "a" and v is not None
    select id, k, v
"""
)
JOINED = """query main:
    from p
    left join f on f.k == p.pid
    let near = v if f.v > p.x and t == "a" else None
    group by p.pid
    select p.pid, total = sum(near), n = count(near)
"""
YEARS = """query years:
    from f
    group by t, k
    select t, k, total = sum(v)

"""
TOTAL = (
    YEARS
    + """query of_all:
    from years
    select best = max(total)

query main:
    from years
    inner join of_all on of_all.best == years.total
    select years.t, years.k, best
"""
)
BEFORE = (
    YEARS
    + """query main:
    from years
    let last = years
    left join last on last.t == years.t and last.k == years.k - 1
    select years.t, years.k, change = years.total - last.total
"""
)
EVERY_ROW = "LIMIT 18446744073709551615"


def emit(root: Path, dialect: str, **options: Any) -> dict[str, Any]:
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="main",
        dialect=dialect,
        emission_contract="contract.json",
        **options,
    )
    assert emission.status == "VERIFIED", emission.document
    return json.loads(emission.document)


def file_sql(capsys: pytest.CaptureFixture[str], path: Path, *options: str) -> str:
    dialect = re.findall(r"= (\w+)\.table\(", path.read_text())[0]
    command = ["emit-sql", str(path), "--dialect", dialect, "--format", "json"]
    assert main([*command, *options]) == 0
    document = json.loads(capsys.readouterr().out)
    [found] = [item for item in document["artifacts"] if item["name"] == "main"]
    return found["sql"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize("form", ["partner", "own"])
def test_a_project_reads_the_keys_first(
    tmp_path: Path, dialect: str, form: str
) -> None:
    root = project(tmp_path / "p", PARTNER if form == "partner" else OWN, dialect)
    authored = emit(root, dialect, rewrite_rules="off")
    changed = emit(root, dialect)
    assert changed == emit(root, dialect, rewrite_rules="v2")
    assert " IN (SELECT " not in authored["sql"]
    assert changed["sql"].count(" IN (SELECT ") == 1
    # PostgreSQL computes the groups of a partner's keys once; MySQL does so in any case.
    stored = dialect == "postgres" and form == "partner"
    assert ("MATERIALIZED" in changed["sql"]) == stored
    seen = ("label", "logical_type", "nullable", "representation")
    assert [[c[key] for key in seen] for c in changed["columns"]] == [
        [c[key] for key in seen] for c in authored["columns"]
    ]


def test_a_batch_takes_a_time_that_grows_with_its_queries(tmp_path: Path) -> None:
    """Each changed statement is compiled again with what it reads alone, also where other modules
    can import the rest and a model names all of it. With the whole project in its place, eight
    times as many queries took more than 20 times as long."""

    def spent(queries: int) -> float:
        body = "".join(
            f"export query per_k{n}, query main{n}\n\n"
            + PARTNER.replace("per_k", f"per_k{n}")
            .replace("query main:", f"query main{n}:")
            .replace("group by k", f"where v > {n}\n    group by k")
            .replace("== p.pid", "== p.pj")
            .replace('p.tag == "a"', f"{n} == p.pid")
            for n in range(queries)
        )
        paths = (f"    to{n} = per_k{n} on to{n}.k == pj\n" for n in range(queries))
        body += f"\nmodel p:\n{''.join(paths)}"
        root = project(tmp_path / str(queries), body, "postgres")
        start = process_time()
        batch = compile_all_sql(
            root, dialect="postgres", emission_contract="contract.json"
        )
        took = process_time() - start
        assert batch.status == "VERIFIED"
        assert str(batch.document).count(" IN (SELECT ") == queries
        return took

    spent(1)
    assert spent(64) < 16 * spent(8)


def test_a_model_changes_no_statement(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # The model's relation is one that `main` does not read.
    idle = "query idle:\n    from p\n    select pid, tag\n\n"
    model = "\nmodel idle:\n    rows = count()\n"
    texts = [
        file_sql(capsys, single(tmp_path / f"f{place}", body, "postgres"))
        for place, body in enumerate((idle + PARTNER, idle + PARTNER + model))
    ]
    assert "EXISTS (SELECT 1 FROM " in texts[0]
    assert texts[0] == texts[1]
    root = project(tmp_path / "p", idle + PARTNER + model, "postgres")
    assert " IN (SELECT " in emit(root, "postgres")["sql"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize("form", ["partner", "own"])
def test_a_file_reads_the_keys_first(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str, form: str
) -> None:
    path = single(tmp_path / "f", PARTNER if form == "partner" else OWN, dialect)
    authored = file_sql(capsys, path, "--rewrite-rules", "off")
    changed = file_sql(capsys, path)
    assert changed == file_sql(capsys, path, "--rewrite-rules", "v2")
    assert "EXISTS" not in authored
    assert changed.count("EXISTS (SELECT 1 FROM ") == 1
    stored = dialect == "postgres" and form == "partner"
    assert ("MATERIALIZED" in changed) == stored


FIRST_SALES = """shape Sale:
    id: Int
    cust: Int
    item: Int
    sale_key = unique(id)

shape Item:
    id: Int
    item_key = unique(id)

source sales: Sale = sqlite.table("sales")

source items: Item = sqlite.table("items")

query joined:
    from sales
    inner join items on items.id == sales.item
    select sales.id, sales.cust

query ranked:
    from sales
    select id, cust, item, pos = row_number() window(partition by cust order by id desc)

query main:
    from joined
    inner join ranked on ranked.cust == joined.cust
    where ranked.pos == 1
    select joined.id, ranked.item
"""
FIRST_PRICES = """shape Order:
    id: Int
    item: Int
    at: Timestamp
    order_key = unique(id)

shape Price:
    item: Int
    since: Timestamp
    cents: Int
    price_key = unique(item, since)

source orders: Order = postgres.table("orders")

source prices: Price = postgres.table("prices")

query main:
    from orders
    asof inner join prices on orders.item == prices.item and orders.at >= prices.since
    select orders.id, prices.cents
    order by orders.id
    limit 5
"""


@pytest.mark.parametrize(
    "source, form",
    [
        (FIRST_SALES, "MAX(`sales`.`id`)"),
        (FIRST_PRICES, "__pietto_first"),
        (FIRST_PRICES.replace("postgres.", "mysql."), "__pietto_first"),
    ],
    ids=["sqlite", "postgres", "mysql"],
)
def test_off_turns_off_no_form_outside_the_rule_set(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str, form: str
) -> None:
    """The lookups of a SQLite file and the first rows of an asof JOIN belong to no rule set
    (docs/language.md, Forms that hold under every value)."""
    path = tmp_path / "f.pietto"
    path.write_text(source, encoding="utf-8")
    default = file_sql(capsys, path)
    assert form in default
    assert default == file_sql(capsys, path, "--rewrite-rules", "off")


BEST = """query best:
    from f
    group by k
    select k, v = max(v), n = count()
    qualify row_number() window(partition by max(v) order by k) == 1

query main:
    from best
    inner join p on p.pid == best.v
    where p.tag == "a"
    select best.k, best.v, best.n
"""
LOCAL = """query main:
    let best:
        from f
        group by k
        select k, v = max(v), place = rank() window(partition by max(v) order by k)
    from best
    inner join p on p.pid == best.v
    where p.tag == "a"
    select best.k, best.v, best.place
"""
LET = (
    GROUPS
    + """query main:
    from per_k
    let pj = per_k.total
    where any(p.pid == per_k.k and pj == 2 for p in p)
    select per_k.k, per_k.total
"""
)
EMPTY = (
    FIRST
    + """query main:
    from p
    left join first on first.k == p.pid
    where first.t not in () and coalesce(first.t, "a") == "a"
    select p.pid, first.id
"""
)
UNITED = """select k, place

query more:
    from f
    select k, place = id

query united:
    union {kind} shown, more"""
ONE = PARTNER.replace('p.tag == "a"', 'per_k.k == 1 and p.tag == "a"')


def both(
    root: Path, capsys: pytest.CaptureFixture[str], body: str, dialect: str
) -> dict[str, tuple[str, str]]:
    """The SQL of ``main`` as authored and by default, of a file and of a project."""
    path = single(root / "f", body, dialect)
    place = project(root / "p", body, dialect)
    return {
        "file": (
            file_sql(capsys, path, "--rewrite-rules", "off"),
            file_sql(capsys, path),
        ),
        "project": (
            emit(place, dialect, rewrite_rules="off")["sql"],
            emit(place, dialect)["sql"],
        ),
    }


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "body",
    [BEST, LOCAL, LET, EMPTY, ONE],
    ids=["aggregate", "local-aggregate", "let", "empty-list", "one-key"],
)
def test_a_statement_that_stays_as_authored(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str, body: str
) -> None:
    """A window parted by an output that is named like a field and shows an aggregate; a ``let``
    named like a field of the partner; ``not in ()``, which is true of the row that a LEFT JOIN
    fills; and a reader that asks for one group, which both servers take below the ``group by``."""
    for authored, changed in both(tmp_path, capsys, body, dialect).values():
        assert changed == authored


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "shown,needs",
    [
        ("select k, place", False),
        ("select distinct k, place", True),
        (UNITED.format(kind="all"), False),
        (UNITED.format(kind="distinct"), True),
    ],
    ids=["rows", "distinct", "union-all", "union-distinct"],
)
def test_a_distinct_needs_a_window_that_its_reader_leaves_out(
    tmp_path: Path, dialect: str, shown: str, needs: bool
) -> None:
    """Nothing is to gain at a window that no result needs, as the server leaves it out."""
    body = f"""query numbered:
    from f
    select k, t, place = row_number() window(partition by k order by id)

query shown:
    from numbered
    where t == "a"
    {shown}

query main:
    from {"united" if "union" in shown else "shown"}
    select k
"""
    root = project(tmp_path / "p", body, dialect)
    authored = emit(root, dialect, rewrite_rules="off")["sql"]
    assert (emit(root, dialect)["sql"] != authored) == needs


@pytest.mark.parametrize(
    "groups",
    [
        GROUPS.replace("group by k\n    select k", "group by id\n    select k = id"),
        GROUPS.replace("group by k", "where k <= 1000\n    group by k"),
    ],
    ids=["unique", "bounded"],
)
def test_mysql_avoids_a_second_read_of_the_partner_for_small_groups(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], groups: str
) -> None:
    body = PARTNER.replace(GROUPS, groups)
    for authored, changed in both(tmp_path, capsys, body, "mysql").values():
        assert changed == authored


def test_what_the_reader_asks_of_a_key_stands_beside_the_condition(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """PostgreSQL would not take it below groups that it stores."""
    ranged = PARTNER.replace('p.tag == "a"', 'per_k.k >= 5 and p.tag == "a"')
    for authored, changed in both(tmp_path / "a", capsys, ranged, "postgres").values():
        assert "MATERIALIZED" in changed
        assert (authored.count(">= 5"), changed.count(">= 5")) in ((1, 3), (0, 0))
    # A test that can fail cannot stand there.
    computed = PARTNER.replace('p.tag == "a"', 'per_k.k * 2 >= 5 and p.tag == "a"')
    for authored, changed in both(
        tmp_path / "b", capsys, computed, "postgres"
    ).values():
        assert changed == authored


@pytest.mark.parametrize(
    ("dialect", "key", "equal", "test", "tests"),
    [
        ("postgres", "t", "tag", 'like "%-7"', 1),
        ("mysql", "t", "tag", 'like "%-7"', 3),
        ("postgres", "k", "pid", ">= 7", 3),
        ("mysql", "k", "pid", ">= 7", 2),
    ],
)
def test_a_file_does_not_tell_the_type_of_an_equal_column(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    key: str,
    equal: str,
    test: str,
    tests: int,
) -> None:
    """A MySQL ``YEAR`` that equals an ``INT`` passes other tests with a constant. PostgreSQL groups two
    texts of a ``citext`` that it tells apart beside a ``text``, so the keys of another table pick no
    groups by a text. The contract of a project tells the types."""
    body = f"""query per_key:
    from f
    group by {key}
    select {key}, n = count(v)

query main:
    from p
    inner join per_key on per_key.{key} == p.{equal}
    where per_key.{key} {test} and p.x == 1
    select per_key.{key}, per_key.n
"""
    path = single(tmp_path / "f", body, dialect)
    root = project(tmp_path / "p", body, dialect)
    for shapes in (path, root / "binding.pietto"):
        text = shapes.read_text(encoding="utf-8")
        text = text.replace("unique(pid)", f"unique({equal})")
        shapes.write_text(text.replace("index(k, id)", f"index({key})"), "utf-8")
    # The reader's own test, one beside the condition, and one of the partner's column.
    sign = f" {test.split()[0].upper()} "
    of_project = emit(root, dialect)["sql"]
    assert " IN (SELECT " in of_project and of_project.count(sign) == 3, of_project
    of_file = file_sql(capsys, path)
    assert of_file.count(sign) == tests, of_file
    assert ("EXISTS (SELECT 1 FROM " in of_file) == (tests > 1)
    authored = file_sql(capsys, path, "--rewrite-rules", "off")
    assert (of_file == authored) == (tests == 1)


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_text_key_of_a_postgres_file_can_be_an_enum(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str
) -> None:
    """The own rows are compared by ``COALESCE(t, '')``, and PostgreSQL has no enum ``''``."""
    body = OWN.replace("partition by k", "partition by t").replace('t == "a"', "v == 1")
    for mode, (authored, changed) in both(tmp_path, capsys, body, dialect).items():
        assert "COALESCE" not in authored
        assert (changed == authored) == (mode == "file" and dialect == "postgres")
        assert changed == authored or changed.count("COALESCE(") >= 2


def test_postgres_transfers_a_list_on_the_join_key_without_a_second_read(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = PARTNER.replace('p.tag == "a"', "p.pid in (-3, 11, 11, 19, 23, 40, 41, 55)")
    texts = both(tmp_path, capsys, body, "postgres")
    for authored, changed in texts.values():
        assert authored.count(" IN (") == 1
        assert changed.count(" IN (") == 2
        assert changed.index(" IN (") < changed.index("GROUP BY")
        assert "MATERIALIZED" not in changed and "EXISTS" not in changed
        assert " IN (SELECT " not in changed and "INNER JOIN" in changed
    # A bound list keeps each original slot and use.
    place = tmp_path / "p"
    assert emit(place, "postgres", rewrite_rules="v1")["sql"] == texts["project"][0]
    assert emit(place, "postgres", literal_policy="bind-safe") == emit(
        place, "postgres", literal_policy="bind-safe", rewrite_rules="off"
    )


def test_postgres_keeps_the_partner_read_for_a_broader_selection(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    for i, test in enumerate(
        [
            "p.pid in (11, 19) and p.x > 1",
            "p.pid in (11, None)",
            "p.pid in (1, 2, 3, 4, 5, 6, 7, 8, 9)",
        ]
    ):
        body = PARTNER.replace('p.tag == "a"', test)
        for mode, (_, changed) in both(
            tmp_path / str(i), capsys, body, "postgres"
        ).items():
            assert "MATERIALIZED" in changed
            assert (
                " IN (SELECT " if mode == "project" else "EXISTS (SELECT "
            ) in changed


@pytest.mark.parametrize("test", ["11 == p.pid", "p.pid in (-3, 11)"])
def test_postgres_can_restrict_a_group_by_another_key_of_the_partner(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], test: str
) -> None:
    # pid is the declared key. Many matching rows may have the same pj.
    body = PARTNER.replace("== p.pid", "== p.pj").replace('p.tag == "a"', test)
    texts = both(tmp_path, capsys, body, "postgres")
    for mode, (authored, changed) in texts.items():
        assert "MATERIALIZED" not in authored
        assert "MATERIALIZED" in changed and "INNER JOIN" in changed
        assert (" IN (SELECT " if mode == "project" else "EXISTS (SELECT ") in changed
    # The wider statement would exceed the caller's budget.
    place = tmp_path / "p"
    path = place / "contract.json"
    contract = json.loads(path.read_text(encoding="utf-8"))
    contract["environment"].append(
        {
            "key": "resource_limits",
            "scope": "statement",
            "value": {"sql_bytes": len(texts["project"][0].encode())},
        }
    )
    path.write_text(json.dumps(contract), encoding="utf-8")
    assert emit(place, "postgres") == emit(place, "postgres", rewrite_rules="off")


def test_postgres_keeps_unproven_or_failing_group_reads(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = PARTNER.replace("== p.pid", "== p.pj").replace('p.tag == "a"', "p.pid == 11")
    cases = [
        body.replace("p.pid ==", "p.x =="),
        body.replace("p.pid == 11", "p.pid == 11 or p.x == 23"),
        body.replace("p.pid == 11", "p.pid not in (11, 19)"),
        body.replace("p.pid == 11", "p.pid in (11, None)"),
        body.replace("p.pid == 11", "p.pid in (11, 19, 23)"),
        body.replace("p.pj", "p.tag").replace(
            "group by k\n    select k,", "group by t\n    select k = t,"
        ),
        body.replace("inner join", "left join"),
        body.replace("count(v)", "sum(v)"),
        body.replace("count(v)", "max(v + 1)"),
        PARTNER.replace('p.tag == "a"', "p.pid in (11, 19)").replace(
            "count(v)", "max(v + 1)"
        ),
        body.replace(GROUPS, FIRST)
        .replace("per_k.total", "first.id")
        .replace("per_k", "first"),
    ]
    for i, case in enumerate(cases):
        for authored, changed in both(
            tmp_path / str(i), capsys, case, "postgres"
        ).values():
            assert changed == authored, case


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_statement_in_which_something_else_can_fail(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str
) -> None:
    """Beside fewer groups a server may read rows of another input that the authored plan leaves
    out, and compute its test for them."""
    joined = "    inner join f on f.id == p.pj\n    where p.tag"
    further = (
        "{}\nquery main:\n    from low\n    left join f on f.id == low.pid and {} > 1\n"
        "    select low.pid, low.total, f.t\n"
    )
    for place, value in enumerate(("coalesce(f.v, 1)", "10 / f.v")):
        beside = PARTNER.replace("    where p.tag", joined) + "    order by p.pid\n"
        beside = beside.replace('p.tag == "a"', f'p.tag == "a" and {value} > 1')
        above = further.format(PARTNER.replace("query main", "query low"), value)
        for form, body in (("beside", beside), ("above", above)):
            texts = both(tmp_path / f"{form}{place}", capsys, body, dialect)
            for authored, changed in texts.values():
                assert (changed == authored) == (value == "10 / f.v"), form


def test_groups_that_can_fail_are_not_stored(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """PostgreSQL computes a stored group whole, and of others what its plan asks for. The sum of an
    Int can pass its type, and so can a total of a Decimal of 38 digits, as w."""
    for place, total in enumerate(
        ("sum(d)", "avg(d)", "max(w)", "sum(v)", "sum(w)", "avg(w)")
    ):
        body = PARTNER.replace("count(v)", total)
        for authored, changed in both(
            tmp_path / f"c{place}", capsys, body, "postgres"
        ).values():
            stays = total in ("sum(v)", "sum(w)", "avg(w)")
            assert (changed == authored) == stays, total
            assert ("MATERIALIZED" in changed) != stays, total


@pytest.mark.parametrize(
    ("having", "test", "stays"),
    [
        ("", "per_k.n > 1", False),
        ("", "per_k.k == p.pj", True),
        ("", "not (p.x < 5 or per_k.n < 1)", True),
        ("", "p.x == per_k.least", True),
        ("    having k > 5 and n > 1\n", "p.x > 0", True),
    ],
    ids=["value", "two-columns", "part", "constant", "having"],
)
def test_mysql_asks_the_partner_before_it_groups(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    having: str,
    test: str,
    stays: bool,
) -> None:
    """Where no row of ``p`` passes what MySQL takes from the tests, the authored statement computes no
    group, and no sum that passes its type."""
    more = "total = count(v), n = count(), least = 100\n" + having
    body = PARTNER.replace("total = count(v)\n", more)
    body = body.replace('p.tag == "a"', f'p.tag == "a" and {test}')
    for total, authors in (("count(v)", False), ("sum(v)", stays)):
        program = body.replace("count(v)", total)
        for authored, changed in both(
            tmp_path / total[:3], capsys, program, "mysql"
        ).values():
            assert (changed == authored) == authors, total


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_distinct_reads_the_window_that_it_shows(
    tmp_path: Path, dialect: str
) -> None:
    """It compares all that it shows, whatever is read of it."""
    placed = """query placed:
    from f
    select id, k, t, place = row_number() window(partition by k order by id)

"""
    low = placed + 'query low:\n    from placed\n    where t == "a"\n    select '
    for name, body, stays in (
        ("unread", low + "k, place\n", True),
        ("distinct", low + "distinct k, place\n", False),
        ("union", low + "k, place\n", False),
        ("all", low + "k, place\n", True),
    ):
        if name in ("union", "all"):
            union = "union distinct" if name == "union" else "union all"
            body = body.replace("query low", "query one")
            body += "\nquery rest:\n    from p\n    select k = pid, place = pj\n"
            body += f"\nquery low:\n    {union} one, rest\n"
        body += "\nquery main:\n    from low\n    select k\n"
        root = project(tmp_path / name, body, dialect)
        authored = emit(root, dialect, rewrite_rules="off")["sql"]
        assert (emit(root, dialect)["sql"] == authored) == stays, name


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_list_that_can_fail_keeps_the_statement(tmp_path: Path, dialect: str) -> None:
    """A server makes a JOIN of it, also of one further up."""
    few = "query few:\n    from f\n    where {} > 1\n    select id\n\n"
    beside = PARTNER.replace('p.tag == "a"', 'p.tag == "a" and p.pj in few')
    above = PARTNER.replace("query main", "query low")
    above += "\nquery main:\n    from low\n    where pid in few\n    select {}\n"
    shown = "pid, more = 10 / total"
    for place, (body, test, stays) in enumerate(
        (
            (beside, "v", False),
            (beside, "10 / v", True),
            (above.format("pid, total"), "v", False),
            (above.format("pid, total"), "10 / v", True),
            (above.format(shown), "v", False),
            (
                above.replace(
                    "total = per_k.total", shown[5:].replace("total", "per_k.total")
                ).format("pid, more"),
                "v",
                True,
            ),
        )
    ):
        root = project(tmp_path / f"c{place}", few.format(test) + body, dialect)
        authored = emit(root, dialect, rewrite_rules="off")["sql"]
        assert (emit(root, dialect)["sql"] == authored) == stays, place


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_test_above_a_union_goes_below_the_groups(
    tmp_path: Path, dialect: str
) -> None:
    body = (
        PARTNER.replace("query main", "query low")
        + """
query rest:
    from p
    select pid, total = pj

query all_rows:
    union all low, rest

query main:
    from all_rows
    where {test}
    select pid, total
"""
    )
    for test, stays in (("total >= 2", False), ("pid >= 2", True)):
        root = project(tmp_path / test[:3], body.format(test=test), dialect)
        authored = emit(root, dialect, rewrite_rules="off")["sql"]
        assert (emit(root, dialect)["sql"] == authored) == stays


def test_a_check_of_a_table_that_the_statement_does_not_read(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The changed program leaves that table out, and the check with it."""

    idle = "table idle:\n    from p\n    select pid, tag\n\n"
    check = "\ncheck tagged:\n    from idle\n    ensure pid > 0\n"
    texts = [
        file_sql(capsys, single(tmp_path / f"f{place}", body, "postgres"))
        for place, body in enumerate((idle + PARTNER, idle + PARTNER + check))
    ]
    assert "EXISTS (SELECT 1 FROM " in texts[0]
    assert texts[0] == texts[1]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_query_that_reads_a_path_reads_the_keys_first(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str
) -> None:
    """The path of a model is the JOIN that an author would write, for this rule too."""

    model = "model p:\n    per_k = per_k on per_k.k == pid\n\n"
    path = 'query main:\n    from p\n    where tag == "a"\n    select pid, total = per_k.total\n'
    join = PARTNER.replace("inner join", "left join")
    read, written = (
        file_sql(capsys, single(tmp_path / name, body, dialect))
        for name, body in (("a", GROUPS + model + path), ("b", join))
    )
    assert "EXISTS (SELECT 1 FROM " in read
    assert read == written
    read, written = (
        emit(project(tmp_path / name, body, dialect), dialect)["sql"]
        for name, body in (("c", GROUPS + model + path), ("d", join))
    )
    assert " IN (SELECT " in read
    assert read == written


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize("packaged", [False, True], ids=["modules", "package"])
def test_what_a_statement_does_not_read_changes_nothing_of_it(
    tmp_path: Path, dialect: str, packaged: bool
) -> None:
    """The statement is compiled again without the rest of its project: another model, whose path is
    read first, and a query that one module exports and the next hands on under its own name. The
    grouped query that a path leads to stays private to its module."""

    stats = f"""from "binding.pietto" import source f, source p

export model f, model p, query idle

query idle:
    from p
    select pid, tag

{GROUPS}query private:
    from p
    select pid, tag

model f:
    near = private on near.pid == f.k

model p:
    per_k = per_k on per_k.k == pid
"""
    target = "package:example/stats/stats.pietto" if packaged else "stats.pietto"
    main = f"""from "{target}" import model f, model p, query idle as spare

export query spare

query first:
    from f
    select id, tag = near.tag

query rows:
    from spare
    select n = count()

query main:
    from p
    where tag == "a"
    select pid, total = per_k.total
"""
    root = project(tmp_path / "p", "", dialect)
    binding = root / "binding.pietto"
    if packaged:
        place = "deps/stats"
        assets = (
            ("binding.pietto", binding.read_bytes()),
            ("stats.pietto", stats.encode()),
        )
        own = (("main.pietto", main.encode()),)
        binding.unlink()
        _write_package_tree(
            root,
            _TreePackage(place, "stats", assets),
            _TreePackage(".", "root", own, (place,)),
        )
        contract = root / "contract.json"
        text = contract.read_text(encoding="utf-8")
        text = text.replace("binding.pietto", f"{place}/binding.pietto")
        contract.write_text(text, encoding="utf-8")
    else:
        (root / "stats.pietto").write_text(stats, encoding="utf-8")
        (root / "main.pietto").write_text(main, encoding="utf-8")
    alone = project(tmp_path / "q", PARTNER.replace("inner join", "left join"), dialect)

    changed = emit(root, dialect)["sql"]

    assert " IN (SELECT " in changed
    assert changed == emit(alone, dialect)["sql"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_an_import_that_the_statement_does_not_read_orders_the_modules(
    tmp_path: Path, dialect: str
) -> None:
    """``groups`` waits for ``unread`` by such an import, so the relations of ``lows`` come first.
    The statement that is compiled again has them in this order too."""

    root = project(tmp_path / "p", "", dialect)
    source = 'from "binding.pietto" import source {}\n\n'
    low = "export query {0}\n\nquery {0}:\n    from p\n    select pid, tag\n"
    for name, text in (
        ("lows", source.format("p") + low.format("low")),
        ("unread", source.format("p") + low.format("far")),
        (
            "groups",
            'from "unread.pietto" import query far\n'
            + source.format("f, source p")
            + "export query per_k\n\n"
            + GROUPS
            + "query idle:\n    from far\n    select n = count()\n",
        ),
        (
            "main",
            'from "groups.pietto" import query per_k\nfrom "lows.pietto" import query low\n'
            + source.format("p")
            + PARTNER.removeprefix(GROUPS)
            .replace("    where", "    left join low on low.pid == p.pj\n    where")
            .replace("total = per_k.total", "total = per_k.total, low.tag"),
        ),
    ):
        (root / f"{name}.pietto").write_text(text, encoding="utf-8")

    changed, authored = (
        emit(root, dialect, rewrite_rules=rules)["sql"] for rules in ("v2", "off")
    )

    assert " IN (SELECT " in changed
    names = re.compile(r'[`"](s\d+)[`"]\.[`"]tag[`"] AS ')
    assert names.findall(changed) == names.findall(authored) == ["s0"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize("apart", [False, True], ids=["one", "two"])
def test_a_table_that_only_a_path_names_is_no_partner(
    tmp_path: Path, dialect: str, apart: bool
) -> None:
    """No module here can name ``t`` but the one of the model, so nothing asks for the keys of its
    rows. The other grouped query still asks for those of ``p``."""

    root = project(tmp_path / "p", "", dialect)
    binding = root / "binding.pietto"
    binding.write_text("export shape P\n" + binding.read_text(), encoding="utf-8")
    table = "needed.t" if dialect == "mysql" else "t"
    models = f"""from "binding.pietto" import source p, shape P

export model p

source t: P = {dialect}.table("{table}")

model p:
    near = t on near.pid == p.pj
"""
    (root / "models.pietto").write_text(models, encoding="utf-8")
    contract = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    [own] = [item for item in contract["sources"] if item["selector"]["name"] == "p"]
    selector = {**own["selector"], "module": "models.pietto", "name": "t"}
    relation = {**own["relation"], "name": "t"}
    contract["sources"].append({**own, "selector": selector, "relation": relation})
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    grouped = GROUPS + GROUPS.replace("per_k", "most_k").replace("count", "max")
    main = """query main:
    from p
    inner join per_k on per_k.k == p.pj
    inner join most_k on most_k.k == p.pid
    where p.near.tag == "a" and p.tag == "b"
    select pid = p.pid, n = per_k.total, most = most_k.total
"""
    head = (
        'from "models.pietto" import model p\nfrom "binding.pietto" import source f\n\n'
    )
    if apart:
        # The module of the grouped queries reads the same path.
        read = "query near:\n    from p\n    select pid, tag = near.tag\n"
        (root / "groups.pietto").write_text(
            head + "export query per_k, query most_k\n\n" + grouped + read,
            encoding="utf-8",
        )
        head = (
            head.splitlines()[0]
            + '\nfrom "groups.pietto" import query per_k, query most_k\n\n'
        )
        grouped = ""
    (root / "main.pietto").write_text(head + grouped + main, encoding="utf-8")

    assert emit(root, dialect)["sql"].count(" IN (SELECT ") == 1


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_changed_statement_keeps_the_warnings_of_the_authored_one(
    tmp_path: Path, dialect: str
) -> None:
    """The one in ``share`` speaks of a header parameter that only ``other`` passes, and those beside
    ``years`` stand in a JOIN and in a query that rule W takes away."""

    share = (
        "def share(x: Int | None, y: Int | None) -> Int | None:\n    return x / y\n\n"
    )
    other = "query other(wanted: Int):\n    from p\n    select pid, part = share(pj, wanted)\n\n"
    keys = PARTNER.replace("total = per_k.total", "total = share(p.x, p.pj)")
    bodies = [share + other + keys]
    bodies += [bodies[0] + "\nmodel p:\n    rows = count()\n"]
    if dialect == "mysql":
        bodies += [
            BEFORE.replace(
                "    select years.t", "    where last.total > 3\n    select years.t"
            ),
            TOTAL.replace("k, best", "k, best, low").replace(
                "max(total)",
                "max(total), low = min(total if k not in (1, None) else 0)",
            ),
        ]
    for place, body in enumerate(bodies):
        root = project(tmp_path / str(place), body, dialect)
        changed, authored = (
            emit(root, dialect),
            emit(root, dialect, rewrite_rules="off"),
        )
        assert changed["sql"] != authored["sql"]
        assert authored["diagnostics"]
        assert changed["diagnostics"] == authored["diagnostics"]


def test_a_parameter_picks_the_keys_in_its_own_query(tmp_path: Path) -> None:
    read = """    from p
    inner join per_k on per_k.k == p.pid
    where p.tag == wanted
    select pid = p.pid, total = per_k.total
"""
    inside = GROUPS.replace("query per_k", "let per_k").replace("\n", "\n    ")
    body = f"query main(wanted: Text):\n    {inside.rstrip()}\n{read}"
    root = project(tmp_path / "p", body, "postgres")
    assert "MATERIALIZED" in emit(root, "postgres")["sql"]
    # Another query has no such parameter.
    body = f"{GROUPS}query main(wanted: Text):\n{read}"
    root = project(tmp_path / "q", body, "postgres")
    assert emit(root, "postgres") == emit(root, "postgres", rewrite_rules="off")


def test_a_value_made_of_a_parameter_can_fail(tmp_path: Path) -> None:
    """For each row that a server reads, which another plan may do for the first time: a quotient by
    one, and a Decimal one beside a number, since its read does not tell its digits."""
    choice = "(p.x if p.pid > 1 else few) > 1"
    for place, (kind, test, stays) in enumerate(
        (
            ("Int", "p.x > few", False),
            ("Int", "p.x > 10 / few", True),
            ("Int", choice, False),
            ("Decimal(12, 2)", choice, True),
        )
    ):
        text = PARTNER.replace("query main", f"query main(few: {kind})")
        text = text.replace('p.tag == "a"', f'p.tag == "a" and {test}')
        root = project(tmp_path / f"c{place}", text, "postgres")
        authored = emit(root, "postgres", rewrite_rules="off")["sql"]
        assert (emit(root, "postgres")["sql"] == authored) == stays, (kind, test)


def test_a_bind_safe_statement_has_one_slot_for_a_literal(tmp_path: Path) -> None:
    root = project(tmp_path / "p", PARTNER, "postgres")
    bound = emit(root, "postgres", literal_policy="bind-safe")
    assert [item["value"] for item in bound["fixed_values"]] == ["a"]
    assert bound == emit(
        root, "postgres", literal_policy="bind-safe", rewrite_rules="off"
    )


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_compiled_query_and_its_bundle_hold_the_changed_statement(
    tmp_path: Path, dialect: str
) -> None:
    root = project(tmp_path / "p", PARTNER, dialect)
    arguments: Any = {
        "module": "main.pietto",
        "kind": "query",
        "name": "main",
        "dialect": dialect,
        "emission_contract": "contract.json",
    }
    for rules in ("v2", "off"):
        query = compile_query(root, **arguments, rewrite_rules=rules)
        assert query.emission is not None
        document = emit(root, dialect, rewrite_rules=rules)
        assert json.loads(query.emission)["sql"] == document["sql"]
        # The export compiles its own text and compares the statement.
        payload = json.loads(export_bundle(query).payload)
        assert payload.get("rewrite_rules", "v2") == rules
    assert compile_query(root, **arguments).emission == (
        compile_query(root, **arguments, rewrite_rules="v2").emission
    )


def test_a_set_constant_reaches_both_reads(tmp_path: Path) -> None:
    body = 'wanted: Text = "b"\n\n' + PARTNER.replace('== "a"', "== wanted")
    root = project(tmp_path / "p", body, "postgres")
    for text, constants in (("b", None), ("a", {"wanted": "a"})):
        changed = emit(root, "postgres", constants=constants)["sql"]
        assert changed.count(f"CAST('{text}' AS pg_catalog.text)") == 2, changed
        assert "MATERIALIZED" in changed


def test_only_the_statement_that_drops_rows_changes(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = single(tmp_path / "f", PARTNER, "postgres")
    command = ["emit-sql", str(path), "--dialect", "postgres", "--format", "json"]
    artifacts = []
    for rules in ("off", "v2"):
        assert main([*command, "--rewrite-rules", rules]) == 0
        document = json.loads(capsys.readouterr().out)
        artifacts.append({item["name"]: item["sql"] for item in document["artifacts"]})
    authored, changed = artifacts
    assert [name for name in authored if authored[name] != changed[name]] == ["main"]


def test_a_module_that_does_not_name_the_partner_keeps_the_statement(
    tmp_path: Path,
) -> None:
    root = project(tmp_path / "p", PARTNER, "postgres")
    module = (root / "main.pietto").read_text()
    head, rest = module.split("\n\n", 1)
    groups = rest[: rest.index("query main")]
    (root / "groups.pietto").write_text(
        'from "binding.pietto" import source f\nexport query per_k\n\n' + groups
    )
    (root / "main.pietto").write_text(
        head + '\nfrom "groups.pietto" import query per_k\n\n' + rest[len(groups) :]
    )
    assert emit(root, "postgres") == emit(root, "postgres", rewrite_rules="off")
    text = (root / "groups.pietto").read_text()
    (root / "groups.pietto").write_text(
        text.replace("source f\n", "source f, source p\n")
    )
    assert "MATERIALIZED" in emit(root, "postgres")["sql"]


@pytest.mark.parametrize("form", ["total", "before"])
def test_mysql_reads_a_relation_once_beside_its_total_or_its_row_before(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], form: str
) -> None:
    body = TOTAL if form == "total" else BEFORE
    window = "MAX(" if form == "total" else "LAG("
    root = project(tmp_path / "p", body, "mysql")
    path = single(tmp_path / "f", body, "mysql")
    authored = emit(root, "mysql", rewrite_rules="off")
    changed = emit(root, "mysql")
    texts = [
        (authored["sql"], changed["sql"]),
        (file_sql(capsys, path, "--rewrite-rules", "off"), file_sql(capsys, path)),
    ]
    for before, after in texts:
        assert EVERY_ROW in before and " OVER " not in before
        assert EVERY_ROW not in after
        assert window in after and " OVER " in after
    # The `on` of the total says that `best` is never None, so a project keeps a JOIN.
    assert " JOIN " not in texts[1][1]
    assert (" JOIN " in changed["sql"]) == (form == "total")
    assert form == "before" or changed["columns"][2]["nullable"] is False
    # A row without a number can stand behind the largest one, which has no next.
    for _, after in texts:
        assert form == "total" or after.count(" IS NOT NULL) AND (") == 2
    if form == "before":  # An INNER JOIN takes the next number of such a row neither.
        inner = body.replace("left join", "inner join")
        for _, after in both(tmp_path / "i", capsys, inner, "mysql").values():
            assert window in after and " IS NOT NULL) AND (" in after
    # A window without an order has no frame, which MySQL would compute for each row.
    assert ("OVER ()" in changed["sql"]) == (form == "total")
    assert "RANGE" not in changed["sql"]
    seen = ("label", "logical_type", "nullable", "representation")
    assert [[c[key] for key in seen] for c in changed["columns"]] == [
        [c[key] for key in seen] for c in authored["columns"]
    ]
    # PostgreSQL reads the stored rows again.
    root = project(tmp_path / "g", body, "postgres")
    assert emit(root, "postgres") == emit(root, "postgres", rewrite_rules="off")


@pytest.mark.parametrize("form", ["total", "before"])
def test_a_value_that_can_fail_keeps_the_second_read(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], form: str
) -> None:
    """MySQL drops a row by the reader's ``where`` before it computes a quotient of a relation that
    it merges into the reader. A window stores the relation, with the quotient of each row."""
    body = TOTAL if form == "total" else BEFORE
    body = body.replace(
        "    select years.t", "    where years.k != 0\n    select years.t"
    )
    groups, reader = YEARS, body[len(YEARS) :].replace("years", "rates")
    rates = "query rates:\n    from years\n    select t, k, total, one = {}\n\n"
    for name, value, once in (
        ("quotient", "total / k", False),
        ("comparison", "total == k", True),
    ):
        program = groups + rates.format(value) + reader
        texts = both(tmp_path / name, capsys, program, "mysql")
        for authored, changed in texts.values():
            assert EVERY_ROW in authored
            assert (EVERY_ROW not in changed) == once == (changed != authored), name
    # A file computes with the groups what they show, a project above them.
    program = body.replace("total = sum(v)", "total = sum(v), one = sum(v) / max(j)")
    texts = both(tmp_path / "groups", capsys, program, "mysql")
    assert EVERY_ROW not in texts["file"][1]
    assert texts["project"][0] == texts["project"][1]


PLACED = (
    YEARS
    + """query rates:
    from years
    select t, k, total, one = total / k, place = row_number() window(order by t, k)

"""
    + TOTAL[len(YEARS) :]
    .replace("years", "rates")
    .replace("inner join of_all on of_all.best == rates.total", "cross join of_all")
    .replace("best\n", "best, one\n")
    .replace("    select rates.t", "    where rates.k != 0\n    select rates.t")
)
ABOVE = (
    TOTAL.replace("query main", "query above")
    + """
query main:
    from above
    select t, k
"""
)
TESTED = BEFORE.replace("left join", "inner join").replace(
    "    select years.t", "    where 100 / last.total > 1\n    select years.t"
)


@pytest.mark.parametrize(
    ("body", "fine"),
    [
        (PLACED, PLACED.replace("one = total / k", 'one = coalesce(t, "a")')),
        (ABOVE, ABOVE.replace("select t, k\n", "select t, k, best\n")),
        (TESTED, TESTED.replace("100 / last.total > 1", "last.total > 1")),
    ],
    ids=["window", "unread", "test"],
)
def test_a_project_computes_later_than_a_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], body: str, fine: str
) -> None:
    """It leaves out what nothing reads, a window that kept its relation apart too, and has the
    ``on`` of an INNER JOIN after the ``where``. So there a value would fail anew."""
    texts = both(tmp_path / "a", capsys, body, "mysql")
    assert EVERY_ROW not in texts["file"][1]
    assert texts["project"][0] == texts["project"][1]
    for authored, changed in both(tmp_path / "b", capsys, fine, "mysql").values():
        assert EVERY_ROW in authored and EVERY_ROW not in changed


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize("body", [PARTNER, JOINED, TOTAL], ids=["k", "c", "w"])
def test_the_mean_of_an_int_keeps_its_rows_and_their_order(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], body: str, dialect: str
) -> None:
    """It adds up Floats, whose last digits depend on the order. That of a Decimal is exact."""
    body = body.replace(
        "inner join of_all on of_all.best == years.total", "cross join of_all"
    )
    body = body.replace("count(v)", "sum(v)")
    call, mean = (
        ("max(total)", "avg(total)") if body.startswith(YEARS) else ("sum(", "avg(")
    )
    ints = body.replace(call, mean)
    exact = ints.replace("(v)", "(d)").replace("near = v", "near = d")
    rule = dialect == "mysql" or not body.startswith(YEARS)
    for name, program, changes in (("ints", ints, False), ("exact", exact, rule)):
        for authored, changed in both(
            tmp_path / name, capsys, program, dialect
        ).values():
            assert (changed != authored) == changes, name


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("body", "value", "read"),
    [
        (PARTNER, "total", "total"),
        (JOINED, "total", "total"),
        (TOTAL, "k", "best"),
        (BEFORE, "change", "change"),
    ],
    ids=["k", "c", "total", "before"],
)
def test_a_sum_of_floats_above_keeps_the_order_of_its_rows(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    value: str,
    read: str,
    dialect: str,
) -> None:
    """The server hands on fewer rows, or those of a window, in another order, and the last digits of
    the sum tell it."""
    above = body.replace("query main", "query each") + (
        f"\nquery main:\n    from each\n    select x = CALL, y = max({read})\n"
    )
    rule = dialect == "mysql" or not body.startswith(YEARS)
    for name, call, changes in (
        ("largest", f"max({value})", rule),
        ("sum", f"sum({value})", rule),
        ("test", f"sum(1 if Float({value}) > 1.0 else 0)", rule),
        ("floats", f"sum(Float({value}))", False),
        ("mean", f"avg({value})", False),
    ):
        program = above.replace("CALL", call)
        for authored, changed in both(
            tmp_path / name, capsys, program, dialect
        ).values():
            assert (changed != authored) == changes, name


def test_execute_runs_the_statement_that_reads_once(tmp_path: Path) -> None:
    for form, body in (("total", TOTAL), ("before", BEFORE)):
        root = project(tmp_path / form, body, "mysql")
        query = compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="main",
            dialect="mysql",
            emission_contract="contract.json",
        )
        assert query.emission is not None
        shown = json.loads(query.emission)["sql"]
        assert shown == emit(root, "mysql")["sql"]
        assert EVERY_ROW not in shown
        assert "rewrite_rules" not in json.loads(export_bundle(query).payload)


def test_a_project_reads_once_across_modules_joins_and_lets(tmp_path: Path) -> None:
    # The relation is another module's, whose import names it as before.
    root = project(tmp_path / "p", BEFORE, "mysql")
    module = (root / "main.pietto").read_text()
    head, rest = module.split("\n\n", 1)
    (root / "years.pietto").write_text(
        'from "binding.pietto" import source f\nexport query years\n\n' + YEARS
    )
    (root / "main.pietto").write_text(
        f'{head}\nfrom "years.pietto" import query years\n\n' + rest[len(YEARS) :]
    )
    assert "LAG(" in emit(root, "mysql")["sql"]
    # Its rows come from a JOIN, whose fields a window reads by another way.
    body = BEFORE.replace("    from f\n", "    from joined\n", 1)
    body = f"""query joined:
    from f
    inner join p on p.pid == f.k
    select f.t, f.k, f.v

{body}"""
    root = project(tmp_path / "j", body, "mysql")
    assert "LAG(" in emit(root, "mysql")["sql"]
    # Relation lets of the query, one of which a `scalar` reads.
    body = """query main(least: Int):
    let years:
        from f
        where v > least
        group by t, k
        select t, k, total = sum(v)
    let of_all:
        from years
        select best = max(total)
    from years
    where total == scalar of_all.best
    select t, k, floor = least
"""
    root = project(tmp_path / "l", body, "mysql")
    changed = emit(root, "mysql")["sql"]
    assert "MAX(" in changed and "OVER ()" in changed and EVERY_ROW not in changed
    assert EVERY_ROW in emit(root, "mysql", rewrite_rules="off")["sql"]


def test_the_rules_change_one_statement(tmp_path: Path) -> None:
    body = (
        FIRST
        + YEARS
        + """query of_all:
    from years
    select best = max(total)

query main:
    from years
    cross join of_all
    inner join first on first.id == years.k
    where first.t == "a" and first.v is not None
    select years.t, years.k, best, first.v
"""
    )
    # The sum of an Int can fail, so rule K takes the largest here.
    body = body.replace("sum(v)", "max(v)")
    root = project(tmp_path / "p", body, "mysql")
    changed = emit(root, "mysql")["sql"]
    assert "OVER ()" in changed and changed.count(" IN (SELECT ") == 1
    # Where MySQL has no such window, the other rule stands alone.
    other = body.replace("max(total)", "count_distinct(total)")
    (root / "main.pietto").write_text(
        (root / "main.pietto").read_text().replace(body, other)
    )
    changed = emit(root, "mysql")["sql"]
    assert EVERY_ROW in changed and changed.count(" IN (SELECT ") == 1


def test_a_relation_that_is_read_once_joins_only_what_it_counts(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # A sum of Decimals has room for all rows; one of Ints could fail for a group that the JOIN leaves out.
    joined = JOINED.replace("near = v if", "near = d if")
    groups = joined.replace("query main:", "query sums:").replace(
        ", n = count(near)", ""
    )
    body = f"""{groups}
query of_all:
    from sums
    select best = max(total)

query main:
    from sums
    cross join of_all
    where sums.total == of_all.best
    select sums.pid, best
"""
    texts = [
        emit(project(tmp_path / "p", body, "mysql"), "mysql")["sql"],
        file_sql(capsys, single(tmp_path / "f", body, "mysql")),
    ]
    alone = file_sql(capsys, single(tmp_path / "a", joined, "mysql"))
    for text in (*texts, alone):
        # The test stands in the `on` too.
        assert "'a'" in text[text.index("LEFT JOIN") :].split("GROUP BY")[0]
    for text in texts:
        assert EVERY_ROW not in text and "OVER ()" in text


def test_sqlite_has_no_rule_yet(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = """shape F:
    k: Int
    v: Int

source f: F = sqlite.table("f")

"""
    path = tmp_path / "main.pietto"
    path.write_text(
        text
        + GROUPS
        + """query main:
    from f
    inner join per_k on per_k.k == f.k
    where f.v == 1
    select f.k, per_k.total
"""
    )
    command = ["emit-sql", str(path), "--dialect"]
    texts = []
    for dialect, rules in (("sqlite", "off"), ("sqlite", "v2"), ("postgres", "v1")):
        status = main([*command, dialect, "--rewrite-rules", rules])
        texts.append((status, capsys.readouterr()))
    assert texts[0] == texts[1] and texts[0][0] == 0
    # R1 and R3 are rules of projects.
    assert texts[2][0] == 2 and "invalid choice: 'v1'" in texts[2][1].err


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize("mode", ["file", "project"])
def test_a_left_join_reads_only_what_its_aggregates_count(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str, mode: str
) -> None:
    if mode == "file":
        path = single(tmp_path / "f", JOINED, dialect)
        authored = file_sql(capsys, path, "--rewrite-rules", "off")
        changed = file_sql(capsys, path)
    else:
        root = project(tmp_path / "p", JOINED, dialect)
        before, after = (emit(root, dialect, rewrite_rules=r) for r in ("off", "v2"))
        authored, changed = before["sql"], after["sql"]
        assert after == emit(root, dialect)
        seen = ("label", "logical_type", "nullable", "representation")
        assert [[c[key] for key in seen] for c in after["columns"]] == [
            [c[key] for key in seen] for c in before["columns"]
        ]

    def on(sql: str) -> str:
        [joined] = re.findall(r"LEFT JOIN .*? ON (.*?)(?:\n|\), .p1. AS)", sql)
        return joined

    # The test of `f` alone, which a server can ask before it joins, then the one that reads `p`:
    # neither stands plain, where a server would trust its share or look for an index.
    assert "CASE" not in on(authored) and on(changed).count("CASE WHEN (") == 2
    rest = on(changed)
    for place in [on(authored).strip("()"), "CASE WHEN (", "'a'", "CASE WHEN (", " > "]:
        assert place in rest, on(changed)
        rest = rest.split(place, 1)[1]
    # The aggregates keep their tests. (MySQL takes one more switch beside two equalities.)
    kept = changed.replace(on(changed), on(authored))
    assert kept.replace(",index_merge_intersection=off", "") == authored


def test_a_parameter_of_the_query_stands_in_the_join(tmp_path: Path) -> None:
    body = JOINED.replace("query main", "query main(least: Int)")
    body = body.replace('f.v > p.x and t == "a"', "f.v >= least")
    root = project(tmp_path / "p", body, "postgres")
    authored = emit(root, "postgres", rewrite_rules="off")
    changed = emit(root, "postgres")
    assert changed["sql"] != authored["sql"]
    assert "CASE" in changed["sql"].split(" ON ")[1].split("), ")[0]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_total_by_a_float_parameter_keeps_its_rows(
    tmp_path: Path, dialect: str
) -> None:
    texts = [
        JOINED.replace("query main", "query main(rate: Float)").replace(
            "let near = v if", "let by = rate\n    let near = v * by if"
        )
    ]
    if dialect == "postgres":
        texts.append(
            """query main(rate: Float):
    let totals:
        from f
        select:
            id
            t
            total = sum(v * rate) window(partition by k)
    from totals
    where t == "a"
    select id, total
"""
        )
    for place, body in enumerate(texts):
        for kind in ("Float", "Int"):
            text = body.replace("Float", kind)
            root = project(tmp_path / f"{place}{kind}", text, dialect)
            authored = emit(root, dialect, rewrite_rules="off")
            # The digits of a total of Floats depend on the order of its rows.
            assert (emit(root, dialect) == authored) == (kind == "Float")


def test_a_join_that_other_rows_need_stays(tmp_path: Path) -> None:
    for old, new in (
        ("n = count(near)", "n = count(near), least = min(f.id)"),
        ("    group by", "    where t is None\n    group by"),
        ("else None", "else 0"),
    ):
        root = project(tmp_path / str(len(new)), JOINED.replace(old, new), "postgres")
        assert emit(root, "postgres") == emit(root, "postgres", rewrite_rules="off")


SHARES = """query shares:
    from f
    select id, k, t, share = 100 / v

query main:
    from p
    left join shares on shares.share == p.pid
    group by p.pid
    select p.pid, n = count(shares.id if shares.t == "a" else None)
"""
PICKED = JOINED.replace("group by p.pid", "group by p.pid, p.x")
PICKED = PICKED.replace("query main", "query g").replace(
    "p.pid, total", "p.pid, p.x, total"
)


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_quotient_that_another_plan_computes_for_other_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str
) -> None:
    """PostgreSQL looked the rows up by the other key and divided for them alone, or found the rows of
    the left side by an index, or left out groups that a JOIN did not need. With the test in the
    ``on`` it can choose another plan."""
    counted = PICKED.replace("total = sum(near), ", "")
    assert counted != PICKED
    where = JOINED.replace("group by", "where {} > 1\n    group by")
    having = JOINED + "    having {} > 1\n"
    above = PICKED + "\nquery main:\n    from g\n    where {} > 1\n    select pid, n\n"
    joined = "\nquery main:\n    from p\n    inner join g on g.pid == p.pid\n"
    joined += "    select p.pid, g.n\n"
    tested = above.replace(PICKED, counted)
    any_of = "{}any(o.k == g.pid and {} > 1 for o in f)"
    for name, program, changes in (
        ("key", SHARES, False),
        ("where", where.format("p.x"), True),
        ("where-quotient", where.format("10 / p.x"), False),
        ("having", having.format("p.pid"), True),
        ("having-quotient", having.format("10 / p.pid"), False),
        ("above", above.format("x"), True),
        ("above-quotient", above.format("10 / x"), False),
        ("above-count", above.format("10 / n"), False),
        ("joined", counted + joined, True),
        ("joined-sum", PICKED + joined, False),
        ("any", tested.replace("{} > 1", any_of.format("", "o.v")), True),
        (
            "any-quotient",
            tested.replace("{} > 1", any_of.format("", "10 / o.v")),
            False,
        ),
        (
            "not-any-quotient",
            tested.replace("{} > 1", any_of.format("not ", "10 / o.v")),
            False,
        ),
    ):
        texts = both(tmp_path / name, capsys, program, dialect)
        for authored, changed in texts.values():
            assert (changed != authored) == changes, name
    union = "query both:\n    union all g, g\n\nquery main:\n    from both\n"
    union += "    where {} > 1\n    select pid, n\n"
    ids = "query ids:\n    from f\n    where v > 3\n    select k\n\n"
    top = "query top:\n    from f\n    select least = min(j), most = max(j)\n\n"
    listed = ids.replace("from f", "from g").replace("v > 3", "{} > 1")
    listed = listed.replace("select k", "select pid")
    listed += "query main:\n    from p\n    where p.pid in ids\n    select pid\n"
    beside = ids + "query main:\n    from g\n    where pid in ids and {} > 1\n"
    beside += "    select pid, n\n"
    one = top + "query main:\n    from g\n    where {} > scalar top.least\n"
    one += "    select pid, n\n"
    # For no row, as beside a list without rows, the server divides nothing.
    alone = top + beside.replace("{} > 1", "{}")
    of_top = "x > scalar top.most / scalar top.least"
    keys = PARTNER.replace("query main", top + "query main")
    keys = keys.replace("p.tag ==", "{} and p.tag ==")
    picked = "query q:\n    from p\n    where pid in ids\n    select pid, x\n\n"
    picked = ids + picked + SHARES.replace("from p\n", "from q\n").replace("p.", "q.")
    for name, body, changes in (
        ("union", counted + "\n" + union.format("n"), True),
        ("union-quotient", counted + "\n" + union.format("10 / x"), False),
        ("listed", counted + "\n" + listed.format("n"), True),
        ("listed-quotient", counted + "\n" + listed.format("10 / n"), False),
        ("list", counted + "\n" + beside.format("n"), True),
        ("list-quotient", counted + "\n" + beside.format("10 / n"), False),
        ("scalar", counted + "\n" + one.format("x"), True),
        ("scalar-quotient", counted + "\n" + one.format("10 / x"), False),
        ("scalars", counted + "\n" + alone.format("x > scalar top.most"), True),
        ("scalars-quotient", counted + "\n" + alone.format(of_top), False),
        (
            "scalar-product",
            counted + "\n" + alone.format("x > scalar top.most * 2"),
            False,
        ),
        (
            "list-sum",
            counted
            + "\n"
            + alone.format("x < 9223372036854775806 + (2 if 5 in ids else 1)"),
            False,
        ),
        ("constant", counted + "\n" + alone.format("x > 10 / 0"), False),
        ("day", counted + "\n" + alone.format("x > year(now()) * 2"), True),
        (
            "day-quotient",
            counted + "\n" + alone.format("x > 10 / (year(now()) - 2026)"),
            False,
        ),
        ("K-scalars", keys.format("p.x > scalar top.most"), True),
        ("K-scalars-quotient", keys.format("p." + of_top), False),
        (
            "K-exists-quotient",
            keys.format("p.x > 10 / (1 if exists top else 0)"),
            False,
        ),
        ("list-key", picked.replace("100 / v", "j"), True),
        ("list-key-quotient", picked, False),
    ):
        root = project(tmp_path / name, body, dialect)
        authored = emit(root, dialect, rewrite_rules="off")["sql"]
        assert (emit(root, dialect)["sql"] != authored) == changes, name


OVER_GROUPS = "({0} if {0} is not None else None), many = {0} > 2, three = 3"


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("body", "value"),
    [(PARTNER, "count(v)"), (JOINED, "sum(near)"), (TOTAL, "sum(v)")],
    ids=["K", "C", "W"],
)
def test_the_rules_read_a_condition_a_test_and_a_constant_over_groups(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    body: str,
    value: str,
) -> None:
    """They change such a statement where they change the one with the aggregate alone."""
    # PostgreSQL computes no output that nobody reads, unless it stores the groups.
    forms = body.replace("= per_k.total", "= per_k.total, per_k.many, per_k.three")
    forms = forms.replace(value, OVER_GROUPS.format(value))
    alone = both(tmp_path / "a", capsys, body, dialect)
    for mode, (before, after) in both(tmp_path / "b", capsys, forms, dialect).items():
        assert (before == after) == (alone[mode][0] == alone[mode][1])


@pytest.mark.parametrize(
    "value",
    [
        "sum(near) if count() > 1 else None",
        "0 if min(f.id) == 1 else sum(near)",
        "sum(near) > 0 or count(f.id) > 1",
    ],
)
def test_a_test_of_a_group_that_counts_every_joined_row_keeps_the_join(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], value: str
) -> None:
    body = JOINED.replace("total = sum(near)", f"total = {value}")
    for dialect in ("postgres", "mysql"):
        texts = both(tmp_path / dialect, capsys, body, dialect).values()
        for authored, changed in texts:
            assert changed == authored
