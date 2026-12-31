"""`pietto import convert --project`: a report becomes a new module of a project, over the sources
and relationships that the project exports."""

import json
import os
from pathlib import Path

import pytest

import _pietto_cli_public as cli
import _pietto_project_contract as contract

CONFIG = 'schema_version = 2\n\n[sources]\ninclude = ["**/*.pietto"]\n'
TYPES = """export shape Customer, shape Orders, shape Lineitem, shape Partsupp, shape Supplier
export relationship OrderCustomer, relationship LineOrder, relationship LinePartsupp, relationship LineSupplier, relationship BigOrder

type Money = Decimal(15, 2)

shape Customer:
    c_custkey: Int
    c_name: Text
    c_nationkey: Int
    c_mktsegment: Text
    customer_key = unique(c_custkey)

shape Orders:
    o_orderkey: Int
    o_custkey: Int
    o_totalprice: Money
    o_orderdate: Date
    o_orderpriority: Text
    o_shippriority: Int
    order_key = unique(o_orderkey)

shape Lineitem:
    l_orderkey: Int
    l_partkey: Int
    l_suppkey: Int
    l_linenumber: Int
    l_quantity: Money
    l_extendedprice: Money
    l_discount: Money
    l_shipdate: Date
    l_commitdate: Date
    l_receiptdate: Date
    l_shipmode: Text
    line_key = unique(l_orderkey, l_linenumber)

shape Partsupp:
    ps_partkey: Int
    ps_suppkey: Int
    ps_supplycost: Money
    partsupp_key = unique(ps_partkey, ps_suppkey)

shape Supplier:
    s_suppkey: Int
    s_nationkey: Int
    supplier_key = unique(s_suppkey)

relationship OrderCustomer(o: Orders, c: Customer): o.o_custkey == c.c_custkey

relationship LineOrder(l: Lineitem, o: Orders): l.l_orderkey == o.o_orderkey

relationship LinePartsupp(l: Lineitem, ps: Partsupp):
    l.l_partkey == ps.ps_partkey and l.l_suppkey == ps.ps_suppkey

relationship LineSupplier(l: Lineitem, s: Supplier): l.l_suppkey == s.s_suppkey

relationship BigOrder(l: Lineitem, o: Orders): l.l_orderkey == o.o_orderkey and o.o_totalprice > 5

relationship SupplierCustomer(s: Supplier, c: Customer): s.s_nationkey == c.c_nationkey
"""
SHAPES = {
    "customer": "Customer",
    "orders": "Orders",
    "lineitem": "Lineitem",
    "partsupp": "Partsupp",
    "supplier": "Supplier",
}
DATABASE = {"postgres": "warehouse", "mysql": "tpch"}
SCHEMA = {"postgres": "public", "mysql": "tpch"}
REVENUE = "sum(l_extendedprice * (1 - l_discount))"
Q12 = """select l_shipmode, count(*) as line_count
from @orders, @lineitem
where o_orderkey = l_orderkey
    and l_shipmode in ('MAIL', 'SHIP')
    and l_receiptdate >= date '1994-01-01'
    and l_receiptdate < date '1994-01-01' + interval '1' year
group by l_shipmode
order by l_shipmode;
"""


def binding(dialect: str, tables: list[str]) -> str:
    lines = [f"export {', '.join(f'source {t}' for t in tables)}\n"]
    shapes = ", ".join(f"shape {SHAPES[t]}" for t in tables)
    lines.insert(0, f'from "model/types.pietto" import {shapes}\n')
    connector = contract.CONNECTORS[dialect]
    lines += [f"\nsource {t}: {SHAPES[t]} = {connector.format(t)}\n" for t in tables]
    return "".join(lines)


def tpch(
    tmp_path: Path,
    dialect: str,
    tables: list[str] | None = None,
    types: str = TYPES,
    extra: dict[str, str] | None = None,
) -> Path:
    """A project over `tables` with the contract that `pietto contract draft` writes."""
    files = {
        "model/types.pietto": types,
        "model/binding.pietto": binding(dialect, tables or list(SHAPES)),
        **(extra or {}),
    }
    root = cli.project(tmp_path, files, CONFIG)
    catalog = contract.write_snapshot(tmp_path, dialect)
    drafted = contract.draft(root, dialect, "--from", catalog, "--write")
    assert drafted.code == 0, drafted.text
    return root


def convert(
    tmp_path: Path, root: Path, dialect: str, sql: str, *options: str | Path
) -> cli.Run:
    """Convert `sql`, whose `@table` names stand for the tables of the dialect's schema."""
    text = sql.replace("@", f"{SCHEMA[dialect]}.")
    (tmp_path / "report.sql").write_text(text, encoding="utf-8")
    return cli.run(
        *("import", "convert", "report.sql", "--dialect", dialect),
        *("--database", DATABASE[dialect], "--name", "report"),
        *("--project", root, "--module", "reports/report.pietto"),
        *("--emission-contract", "contract.json", "--output", "review"),
        *("--format", "json", *options),
        cwd=tmp_path,
    )


def files(root: Path) -> dict[str, bytes]:
    return {
        path.relative_to(root).as_posix(): path.read_bytes()
        for path in root.rglob("*")
        if path.is_file()
    }


def module(root: Path) -> str:
    return (root / "reports" / "report.pietto").read_text(encoding="utf-8")


def emitted(root: Path, dialect: str) -> str:
    run = cli.run(
        *("emit-sql", "--project", root, "--module", "reports/report.pietto"),
        *("--kind", "query", "--name", "report", "--dialect", dialect),
        *("--emission-contract", "contract.json", "--format", "json"),
    )
    assert run.json["status"] == "VERIFIED", run.text
    return run.json["sql"]


@pytest.mark.parametrize("dialect", DATABASE)
def test_a_report_becomes_a_module_that_reads_the_projects_sources(
    tmp_path: Path, dialect: str
):
    root = tpch(tmp_path, dialect)
    before = files(root)
    run = convert(tmp_path, root, dialect, Q12)
    assert (run.code, run.err) == (0, b""), run.text
    assert run.json["module"] == "reports/report.pietto"
    assert run.json["written"] == ["reports/report.pietto"]
    text = module(root)
    assert text.startswith(
        'from "model/binding.pietto" import source orders, source lineitem\n'
        'from "model/types.pietto" import relationship LineOrder\n'
        "\n"
        "query report:\n"
        "    from orders\n"
        "    inner join lineitem on LineOrder(lineitem, orders)\n"
        "    where:\n"
    )
    after = files(root)
    assert after.pop("reports/report.pietto").decode() == text
    assert after == before
    assert cli.run("fmt", "--check", root / "reports" / "report.pietto").code == 0
    assert cli.run("check", "--project", root).code == 0
    review = tmp_path / "review"
    assert sorted(path.name for path in review.iterdir()) == [
        "generated.sql",
        "original.sql",
        "review.json",
    ]
    assert emitted(root, dialect) == (review / "generated.sql").read_text("utf-8")
    document = json.loads((review / "review.json").read_text("utf-8"))
    assert document["project"] == {
        "module": "reports/report.pietto",
        "sources": [
            {"module": "model/binding.pietto", "name": "orders"},
            {"module": "model/binding.pietto", "name": "lineitem"},
        ],
        "relationships": [{"module": "model/types.pietto", "name": "LineOrder"}],
        "ambiguous": [],
        "drafted": [],
    }
    [call] = [c for c in document["certificates"] if c["rule"] == "M28"]
    assert (call["construct"], call["sql"]["start"]) == ("relationship", [3, 7])


JOINS = {
    "an explicit JOIN, turned": (
        "SELECT l.l_linenumber FROM @lineitem AS l JOIN @orders AS o "
        "ON o.o_orderkey = l.l_orderkey AND o.o_shippriority > 5",
        "    inner join o on LineOrder(l, o) and o.o_shippriority > 5\n",
    ),
    "a LEFT JOIN": (
        "SELECT l.l_linenumber FROM @lineitem AS l LEFT JOIN @orders AS o "
        "ON l.l_orderkey = o.o_orderkey",
        "    left join o on LineOrder(l, o)\n",
    ),
    "two equalities are one call": (
        "SELECT l_linenumber FROM @lineitem, @partsupp "
        "WHERE ps_suppkey = l_suppkey AND l_partkey = ps_partkey",
        "    inner join partsupp on LinePartsupp(lineitem, partsupp)\n",
    ),
    "one of the two is no call": (
        "SELECT l_linenumber FROM @lineitem, @partsupp WHERE l_partkey = ps_partkey",
        "    inner join partsupp on lineitem.l_partkey == partsupp.ps_partkey\n",
    ),
    "each other input by itself": (
        "SELECT l_linenumber FROM @customer, @orders, @lineitem, @supplier "
        "WHERE c_custkey = o_custkey AND l_orderkey = o_orderkey "
        "AND l_suppkey = s_suppkey AND c_nationkey = s_nationkey",
        "    inner join orders on OrderCustomer(orders, customer)\n"
        "    inner join lineitem on LineOrder(lineitem, orders)\n"
        "    inner join supplier on LineSupplier(lineitem, supplier)"
        " and customer.c_nationkey == supplier.s_nationkey\n",
    ),
    "a source of the shape under another name": (
        "SELECT a.l_linenumber FROM @lineitem AS a, @lineitem AS b, @orders "
        "WHERE a.l_partkey = b.l_partkey AND b.l_orderkey = o_orderkey",
        "    inner join b on a.l_partkey == b.l_partkey\n"
        "    inner join orders on LineOrder(b, orders)\n",
    ),
}


@pytest.mark.parametrize("name", JOINS)
def test_an_equality_set_is_a_call_where_it_is_the_whole_relationship(
    tmp_path: Path, name: str
):
    sql, lines = JOINS[name]
    root = tpch(tmp_path, "postgres")
    run = convert(tmp_path, root, "postgres", sql)
    assert run.code == 0, run.text
    assert lines in module(root)


def test_the_shapes_keys_refuse_a_total_that_the_join_repeats(tmp_path: Path):
    root = tpch(tmp_path, "postgres")
    before = files(root)
    run = convert(
        tmp_path,
        root,
        "postgres",
        "SELECT sum(o_totalprice) AS total\nFROM @orders, @lineitem\nWHERE o_orderkey = l_orderkey",
    )
    assert run.code == 1, run.text
    [finding] = run.json["diagnostics"]
    assert (finding["code"], finding["line"], finding["column"]) == ("PIE-S2333", 1, 8)
    assert files(root) == before
    assert not (tmp_path / "review").exists()


def test_two_relationships_with_one_body_leave_the_equality(tmp_path: Path):
    again = TYPES.replace(
        "relationship BigOrder\n", "relationship BigOrder, relationship OfOrder\n"
    )
    again += (
        "\nrelationship OfOrder(o: Orders, l: Lineitem): o.o_orderkey == l.l_orderkey\n"
    )
    root = tpch(tmp_path, "postgres", types=again)
    run = convert(tmp_path, root, "postgres", Q12)
    assert run.code == 0, run.text
    assert "on orders.o_orderkey == lineitem.l_orderkey\n" in module(root)
    review = json.loads((tmp_path / "review" / "review.json").read_text("utf-8"))
    assert review["project"]["relationships"] == []
    [several] = review["project"]["ambiguous"]
    assert (several["line"], several["column"]) == (3, 7)
    assert [r["name"] for r in several["relationships"]] == ["LineOrder", "OfOrder"]


def test_a_private_relationship_is_no_call_and_a_private_source_no_table(
    tmp_path: Path,
):
    private = TYPES.replace("relationship LineOrder, ", "")
    root = tpch(tmp_path, "postgres", types=private)
    run = convert(tmp_path, root, "postgres", Q12)
    assert run.code == 0, run.text
    assert "on orders.o_orderkey == lineitem.l_orderkey\n" in module(root)
    (root / "reports" / "report.pietto").unlink()
    hidden = (root / "model" / "binding.pietto").read_text(encoding="utf-8")
    hidden = hidden.replace("source orders, ", "", 1)
    # The export of its model exports no source.
    model = "\nmodel orders:\n    n = count()\n\nexport model orders\n"
    for text in (hidden, hidden + model):
        (root / "model" / "binding.pietto").write_text(text, encoding="utf-8")
        run = convert(tmp_path, root, "postgres", Q12, "--output", "second")
        assert run.code == 1, run.text
        [found] = run.json["diagnostics"]
        assert (found["code"], found["detail"]) == ("PIE-M1003", "sql_table_missing")
        assert found["suggestion"] == "export the source orders from its module"


@pytest.mark.parametrize("dialect", DATABASE)
def test_a_table_without_a_source_is_drafted_from_a_catalog(
    tmp_path: Path, dialect: str
):
    root = tpch(tmp_path, dialect, ["orders", "lineitem"])
    entries = json.loads((root / "contract.json").read_text("utf-8"))["sources"]
    sql = "SELECT p_type, count(*) AS n\nFROM @lineitem, @part\nWHERE l_partkey = p_partkey\nGROUP BY p_type"
    missing = convert(tmp_path, root, dialect, sql)
    assert missing.code == 1, missing.text
    [finding] = missing.json["diagnostics"]
    assert (finding["detail"], finding["line"]) == ("sql_table_missing", 2)
    run = convert(tmp_path, root, dialect, sql, "--from", "catalog.json")
    assert run.code == 0, run.text
    assert run.json["written"] == ["reports/report.pietto", "contract.json"]
    text = module(root)
    assert text.startswith('from "model/binding.pietto" import source lineitem\n')
    [shape] = [p for p in text.split("\n\n") if p.startswith("shape Part:")]
    assert "\n    p_type: Text\n" in shape and "= unique(p_partkey)" in shape
    assert "    inner join part on lineitem.l_partkey == part.p_partkey\n" in text
    assert cli.run("fmt", "--check", root / "reports" / "report.pietto").code == 0
    after = json.loads((root / "contract.json").read_text("utf-8"))["sources"]
    assert after[:-1] == entries
    assert after[-1]["selector"] == {
        "module": "reports/report.pietto",
        "kind": "source",
        "name": "part",
    }
    assert cli.run("check", "--project", root).code == 0
    generated = (tmp_path / "review" / "generated.sql").read_text("utf-8")
    assert emitted(root, dialect) == generated
    review = json.loads((tmp_path / "review" / "review.json").read_text("utf-8"))
    assert {
        item["source"]["name"]
        for item in review["project"]["drafted"]
        if item["source"]
    } == {"part"}


def test_the_sql_is_the_one_of_the_project_with_its_whole_contract(tmp_path: Path):
    root = tpch(tmp_path, "mysql")
    path = root / "contract.json"
    document = json.loads(path.read_text("utf-8"))
    [customer] = [s for s in document["sources"] if s["selector"]["name"] == "customer"]
    [segment] = [f for f in customer["fields"] if f["name"] == "c_mktsegment"]
    segment["representation"]["storage"] = {"kind": "my_char", "length": 10}
    path.write_text(json.dumps(document), encoding="utf-8")
    sql = "SELECT max(o_orderkey) AS last FROM @orders WHERE o_custkey > 5"
    run = convert(tmp_path, root, "mysql", sql)
    assert run.code == 0, run.text
    # A char(n) column of a table that the statement does not read changes nothing.
    generated = (tmp_path / "review" / "generated.sql").read_text("utf-8")
    assert "MAX(" in generated and "COALESCE" not in generated
    assert emitted(root, "mysql") == generated


def test_the_contract_tells_two_tables_of_one_name_apart(tmp_path: Path):
    # The project's connector is "orders", without a schema.
    root = tpch(tmp_path, "postgres")
    (tmp_path / "old.sql").write_text(
        "CREATE TABLE archive.orders (id bigint PRIMARY KEY, total bigint);\n",
        encoding="utf-8",
    )
    sql = "SELECT a.total FROM @orders b JOIN archive.orders a ON b.o_orderkey = a.id"
    run = convert(tmp_path, root, "postgres", sql, "--from", "old.sql")
    assert run.code == 0, run.text
    text = module(root)
    assert 'source orders: Orders = postgres.table("archive.orders")\n' in text
    assert "import source orders as orders_2\n" in text
    assert "    let b = orders_2\n" in text and "    let a = orders\n" in text
    assert cli.run("check", "--project", root).code == 0


def test_a_drafted_text_column_sorts_as_the_file_says(tmp_path: Path):
    root = tpch(tmp_path, "postgres", ["orders", "lineitem"])
    # A dump does not say how the database sorts a column without a collation of its own.
    dump = "CREATE TABLE public.part (p_partkey bigint PRIMARY KEY, p_type text{});\n"
    (tmp_path / "part.sql").write_text(dump.format(""), encoding="utf-8")
    ordered = "SELECT p_type FROM @part ORDER BY p_type"
    run = convert(tmp_path, root, "postgres", ordered, "--from", "part.sql")
    assert run.code == 1, run.text
    [finding] = run.json["diagnostics"]
    assert (finding["construct"], finding["column"]) == ("ORDER BY item", 41)
    sql = "SELECT p_partkey FROM @part WHERE p_type = 'x'"
    run = convert(tmp_path, root, "postgres", sql, "--from", "part.sql")
    assert run.code == 0, run.text
    review = json.loads((tmp_path / "review" / "review.json").read_text("utf-8"))
    premises = [p for c in review["certificates"] for p in c["premises"]]
    assert premises == [{"key": "text_collation", "about": "p_type (not stated)"}]
    binary = dump.format(' COLLATE pg_catalog."C"')
    (tmp_path / "part.sql").write_text(binary, encoding="utf-8")
    run = convert(
        *(tmp_path, root, "postgres", ordered, "--from", "part.sql"),
        *("--module", "reports/second.pietto", "--output", "second"),
    )
    assert run.code == 0, run.text


def test_a_column_without_a_type_is_named_so(tmp_path: Path):
    root = cli.project(tmp_path, {}, CONFIG)
    dump = "CREATE TABLE lines (id INTEGER PRIMARY KEY, qty INT, note);\n"
    (tmp_path / "lines.sql").write_text(dump, encoding="utf-8")
    sql = "SELECT id, qty FROM lines WHERE note = 'late'"
    (tmp_path / "report.sql").write_text(sql, encoding="utf-8")
    run = cli.run(
        *("import", "convert", "report.sql", "--dialect", "sqlite"),
        *("--name", "report", "--project", root, "--module", "reports/report.pietto"),
        *("--emission-contract", "contract.json", "--output", "review"),
        *("--format", "json", "--from", "lines.sql"),
        cwd=tmp_path,
    )
    message = refusal(run)["message"]
    assert "no type for this column: note (no declared type)" in message


@pytest.mark.parametrize("known", [False, True])
@pytest.mark.parametrize(
    ("dialect", "integer", "end"),
    [("duckdb", "BIGINT", ";"), ("sqlite", "INTEGER", " STRICT;")],
)
def test_a_text_column_names_the_collation_that_the_file_declares(
    tmp_path: Path, dialect: str, integer: str, end: str, known: bool
):
    fields = f"p_partkey {integer} NOT NULL PRIMARY KEY, p_type TEXT COLLATE NOCASE"
    # The drafter has one name for a table `Part` and its shape.
    table = "Part" if known else "part"
    dump = f"CREATE TABLE {table} ({fields}){end}\n"
    (tmp_path / "part.sql").write_text(dump, encoding="utf-8")
    source = contract.CONNECTORS[dialect].format(table)
    model = (
        "export shape Part, source part\n\n"
        "shape Part:\n    p_partkey: Int\n    p_type: Text | None\n\n"
        f"source part: Part = {source}\n"
    )
    # A source of the project, or one that the command drafts.
    root = cli.project(tmp_path, {"model.pietto": model} if known else {}, CONFIG)
    if known:
        drafted = contract.draft(
            root, dialect, "--from", tmp_path / "part.sql", "--write"
        )
        assert drafted.code == 0, drafted.text
    sql = f"SELECT p_partkey FROM {table} WHERE p_type = 'x'"
    (tmp_path / "report.sql").write_text(sql, encoding="utf-8")
    run = cli.run(
        *("import", "convert", "report.sql", "--dialect", dialect),
        *("--name", "report", "--project", root, "--module", "reports/report.pietto"),
        *("--emission-contract", "contract.json", "--output", "review"),
        *("--format", "json", "--from", "part.sql"),
        cwd=tmp_path,
    )
    assert run.code == 0, run.text
    review = json.loads((tmp_path / "review" / "review.json").read_text("utf-8"))
    premises = [p for c in review["certificates"] for p in c["premises"]]
    assert premises == [{"key": "text_collation", "about": "p_type NOCASE"}]


def test_a_report_is_the_first_module_of_an_empty_project(tmp_path: Path):
    root = cli.project(tmp_path, {}, CONFIG)
    contract.write_snapshot(tmp_path, "postgres")
    run = convert(tmp_path, root, "postgres", Q12, "--from", "catalog.json")
    assert run.code == 0, run.text
    text = module(root)
    assert "relationship LineitemOrders(child: Lineitem, parent: Orders)" in text
    assert "    inner join lineitem on LineitemOrders(lineitem, orders)\n" in text
    assert cli.run("check", "--project", root).code == 0


def test_a_failure_leaves_the_project_as_it_was(tmp_path: Path):
    root = tpch(tmp_path, "postgres", ["orders", "lineitem"])
    before = files(root)
    (tmp_path / "review").mkdir()
    (tmp_path / "review" / "mine").write_text("kept")
    sql = "SELECT p_type FROM @part"
    run = convert(tmp_path, root, "postgres", sql, "--from", "catalog.json")
    assert (run.code, run.json["errors"][0]["kind"]) == (2, "output_path"), run.text
    assert files(root) == before
    assert not (root / "reports").exists()


@pytest.mark.skipif(
    not hasattr(os, "geteuid") or os.geteuid() == 0, reason="root writes any file"
)
def test_a_contract_that_cannot_change_leaves_no_module(tmp_path: Path):
    root = tpch(tmp_path, "postgres", ["orders", "lineitem"])
    (root / "contract.json").chmod(0o444)
    before = files(root)
    sql = "SELECT p_type FROM @part"
    run = convert(tmp_path, root, "postgres", sql, "--from", "catalog.json")
    [error] = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "output_write"), run.text
    assert "emission contract is read-only" in error["message"]
    assert files(root) == before
    assert not (root / "reports").exists() and not (tmp_path / "review").exists()


@pytest.mark.parametrize(
    ("options", "kind"),
    [
        (("--module", "model/types.pietto"), "output_path"),
        (("--module", "report.txt"), "output_path"),
        (("--module", "../report.pietto"), "output_path"),
        (("--name", "part", "--from", "catalog.json"), "usage"),
        (("--emission-contract", "other.json"), "emission_contract_read"),
        (("--emission-contract", "../contract.json"), "output_path"),
    ],
)
def test_an_input_error_exits_2(tmp_path: Path, options: tuple[str, ...], kind: str):
    root = tpch(tmp_path, "postgres", ["orders", "lineitem"])
    before = files(root)
    run = convert(tmp_path, root, "postgres", "SELECT p_type FROM @part", *options)
    assert (run.code, [e["kind"] for e in run.json["errors"]]) == (2, [kind]), run.text
    assert files(root) == before


@pytest.mark.parametrize(
    ("option", "message"),
    [
        (("--module", "m.pietto"), b"--module belongs to --project"),
        (("--project", "."), b"--project needs --module"),
    ],
)
def test_a_project_and_its_new_module_are_named_together(
    tmp_path: Path, option: tuple[str, str], message: bytes
):
    (tmp_path / "report.sql").write_text("SELECT 1", encoding="utf-8")
    run = cli.run(
        *("import", "convert", "report.sql", "--dialect", "sqlite", "--name", "q"),
        *("--emission-contract", "c.json", "--output", "out", *option),
        cwd=tmp_path,
    )
    assert run.code == 2
    assert message in run.err


def test_two_sources_of_one_table_are_no_choice(tmp_path: Path):
    second = 'from "model/types.pietto" import shape Orders\nexport source again\n\nsource again: Orders = postgres.table("orders")\n'
    root = tpch(tmp_path, "postgres", extra={"model/second.pietto": second})
    run = convert(tmp_path, root, "postgres", "SELECT o_orderkey FROM @orders")
    assert run.code == 1, run.text
    [finding] = run.json["diagnostics"]
    assert (finding["code"], finding["detail"]) == ("PIE-M1003", "sql_table_conflict")


def test_an_alias_that_is_another_sources_name_renames_the_import(tmp_path: Path):
    root = tpch(tmp_path, "postgres")
    sql = (
        "SELECT supplier.o_orderkey FROM @orders AS supplier, @lineitem, @supplier AS s "
        "WHERE l_orderkey = supplier.o_orderkey AND l_suppkey = s.s_suppkey"
    )
    run = convert(tmp_path, root, "postgres", sql)
    assert run.code == 0, run.text
    text = module(root)
    assert "source supplier as supplier_2" in text
    assert "    let supplier = orders\n" in text
    assert "    let s = supplier_2\n" in text
    assert "    inner join s on LineSupplier(lineitem, s)\n" in text


def test_a_refused_report_leaves_a_draft_beside_the_review(tmp_path: Path):
    root = tpch(tmp_path, "postgres")
    before = files(root)
    sql = "SELECT o_orderkey, o_custkey % 2 AS half\nFROM @orders\nJOIN @lineitem ON o_orderkey = l_orderkey"
    # The directory can stand in the project, whose check a draft would fail.
    run = convert(
        tmp_path, root, "postgres", sql, "--draft", "--output", root / "review"
    )
    assert run.code == 1, run.text
    assert run.json["draft"] == str(root / "review")
    after = files(root)
    drafted = {name: after.pop(name).decode() for name in set(after) - set(before)}
    assert after == before
    assert sorted(drafted) == [
        "review/original.sql",
        "review/report.pietto.draft",
        "review/review.json",
    ]
    text = drafted["review/report.pietto.draft"]
    assert "    inner join lineitem on LineOrder(lineitem, orders)\n" in text
    assert "        # pietto import: unconverted 1:20 operator\n" in text
    assert json.loads(drafted["review/review.json"])["project"]["module"] == (
        "reports/report.pietto"
    )
    assert cli.run("check", "--project", root).code == 0
    shown = convert(tmp_path, root, "postgres", sql, "--draft", "--format", "text")
    assert b"Wrote a draft to review: report.pietto.draft has a comment" in shown.err


def test_the_text_names_every_file_that_the_command_wrote(tmp_path: Path):
    root = tpch(tmp_path, "postgres", ["orders", "lineitem"])
    sql = "SELECT p_type FROM @part"
    run = convert(
        *(tmp_path, root, "postgres", sql, "--from", "catalog.json"),
        *("--format", "text"),
    )
    assert run.code == 0, run.text
    assert run.out.startswith(
        b"Wrote reports/report.pietto and contract.json in the project, and "
        b"original.sql, generated.sql and review.json in review: query report, VERIFIED."
    )


def test_a_project_that_does_not_check_is_an_input_error(tmp_path: Path):
    root = tpch(tmp_path, "postgres")
    broken = (root / "model" / "types.pietto").read_text(encoding="utf-8")
    broken = broken.replace("o_custkey: Int", "o_custkey: Whole")
    (root / "model" / "types.pietto").write_text(broken, encoding="utf-8")
    run = convert(tmp_path, root, "postgres", Q12)
    assert (run.code, [e["kind"] for e in run.json["errors"]]) == (2, ["project_check"])
    places = [(d["path"], d["code"]) for d in run.json["diagnostics"]]
    assert ("model/types.pietto", "PIE-S2002") in places, run.text


def test_a_fault_of_the_contract_names_its_place_in_the_project(tmp_path: Path):
    root = tpch(tmp_path, "postgres")
    path = root / "contract.json"
    document = json.loads(path.read_text("utf-8"))
    [orders] = [s for s in document["sources"] if s["selector"]["name"] == "orders"]
    [day] = [f for f in orders["fields"] if f["name"] == "o_orderdate"]
    [key] = [f for f in orders["fields"] if f["name"] == "o_orderkey"]
    day["representation"] = key["representation"]
    path.write_text(json.dumps(document), encoding="utf-8")
    run = convert(tmp_path, root, "postgres", "SELECT o_orderdate FROM @orders")
    assert run.code == 2, run.text
    [error] = run.json["errors"]
    assert (error["kind"], error["path"]) == ("emission_contract_read", "contract.json")
    assert "model/" in error["message"], error["message"]


def test_a_premise_that_does_not_fit_names_its_source_in_the_project(tmp_path: Path):
    # PostgreSQL's emission has no place for it. The report reads the last two of three sources.
    dump = "".join(
        f"CREATE TABLE public.{name} (id bigint PRIMARY KEY, day date NOT NULL);\n"
        for name in ("late", "early", "never")
    )
    model = (
        "export source {0}\n\nshape {1}:\n    id: Int\n    day: Date\n\n"
        'source {0}: {1} = postgres.table("public.{0}")\n'
    )
    texts = {
        "c.pietto": model.format("late", "Late"),
        "b.pietto": model.format("early", "Early"),
        "a.pietto": model.format("never", "Never"),
    }
    root = cli.project(tmp_path, texts, CONFIG)
    (tmp_path / "shop.sql").write_text(dump, encoding="utf-8")
    drafted = contract.draft(
        root, "postgres", "--from", tmp_path / "shop.sql", "--write"
    )
    assert drafted.code == 0, drafted.text
    path = root / "contract.json"
    good = path.read_text(encoding="utf-8")
    sql = "SELECT x.day FROM @late AS x JOIN @early AS y ON y.id = x.id"
    for name, module in (("late", "c.pietto"), ("early", "b.pietto")):
        document = json.loads(good)
        [entry] = [s for s in document["sources"] if s["selector"]["name"] == name]
        other = {"key": "value_domain", "scope": "source", "value": {"kind": "bytes"}}
        entry["premises"].append(other)
        path.write_text(json.dumps(document), encoding="utf-8")
        run = convert(tmp_path, root, "postgres", sql)
        assert run.code == 2, run.text
        errors = run.json["errors"]
        assert len(errors) == 2, errors
        for field, error in zip(("id", "day"), errors):
            part = f"source {name} of {module}, field {field}: PIE-B1005"
            assert part in error["message"], error["message"]


def test_a_source_without_an_entry_gets_one(tmp_path: Path):
    root = tpch(tmp_path, "postgres")
    path = root / "contract.json"
    document = json.loads(path.read_text("utf-8"))
    whole = document["sources"]
    # Neither table has an entry; the statement reads one of them.
    document["sources"] = [
        s for s in whole if s["selector"]["name"] not in ("orders", "supplier")
    ]
    path.write_text(json.dumps(document), encoding="utf-8")
    run = convert(
        *(tmp_path, root, "postgres", "SELECT o_orderkey FROM @orders"),
        *("--from", "catalog.json"),
    )
    assert run.code == 0, run.text
    assert module(root).startswith(
        'from "model/binding.pietto" import source orders\n\nquery report:\n'
    )
    names = [
        s["selector"]["name"] for s in json.loads(path.read_text("utf-8"))["sources"]
    ]
    assert names == ["customer", "lineitem", "partsupp", "orders"]


def test_the_query_can_have_the_name_of_a_source(tmp_path: Path):
    root = tpch(tmp_path, "postgres")
    run = convert(
        *(tmp_path, root, "postgres", "SELECT o_orderkey FROM @orders"),
        *("--name", "orders"),
    )
    assert run.code == 0, run.text
    assert module(root) == (
        'from "model/binding.pietto" import source orders as orders_2\n'
        "\n"
        "query orders:\n"
        "    from orders_2\n"
        "    select:\n"
        "        o_orderkey\n"
    )


def test_a_package_root_project_takes_no_new_module(tmp_path: Path):
    config = 'schema_version = 4\n\n[package]\nmanifest = "pietto-package.toml"\n\n[capability_environment]\n'
    root = cli.project(tmp_path, {"main.pietto": "shape A:\n    a: Int\n"}, config)
    run = convert(tmp_path, root, "postgres", "SELECT a FROM @a")
    assert run.code == 2, run.text


NATION = (
    'SELECT n_name, count(*) AS n\nFROM {0}"nation", {0}"region"\n'
    "WHERE n_regionkey = r_regionkey AND r_name LIKE '%'\nGROUP BY n_name"
)


@pytest.mark.parametrize(("dialect", "schema"), [("duckdb", ""), ("sqlite", "main.")])
def test_every_target_reads_the_projects_sources(
    tmp_path: Path, dialect: str, schema: str
):
    sources = "".join(
        f"\nsource {name}: {shape} = {contract.CONNECTORS[dialect].format(name)}\n"
        for name, shape in (("region", "Region"), ("nation", "Nation"))
    )
    text = (
        "export source region, source nation, relationship InRegion\n\n"
        + contract.SHAPES
        + sources
        + "\nrelationship InRegion(n: Nation, r: Region): n.n_regionkey == r.r_regionkey\n"
    )
    root = cli.project(tmp_path, {"model.pietto": text}, CONFIG)
    catalog = contract.write_snapshot(tmp_path, dialect)
    assert contract.draft(root, dialect, "--from", catalog, "--write").code == 0
    (tmp_path / "report.sql").write_text(NATION.format(schema), encoding="utf-8")
    run = cli.run(
        *("import", "convert", "report.sql", "--dialect", dialect),
        *("--name", "report", "--project", root, "--module", "reports/report.pietto"),
        *("--emission-contract", "contract.json", "--output", "review"),
        *("--format", "json"),
        cwd=tmp_path,
    )
    assert run.code == 0, run.text
    assert "    inner join region on InRegion(nation, region)\n" in module(root)
    generated = (tmp_path / "review" / "generated.sql").read_text("utf-8")
    assert emitted(root, dialect) == generated


def test_a_parquet_file_describes_a_table_on_duckdb(tmp_path: Path):
    pa = pytest.importorskip("pyarrow")
    parquet = pytest.importorskip("pyarrow.parquet")
    parquet.write_table(
        pa.table({"city": ["Oslo"], "stays": [3]}), tmp_path / "visits.parquet"
    )
    root = cli.project(tmp_path, {}, CONFIG)
    (tmp_path / "report.sql").write_text(
        "SELECT city, sum(stays) AS total FROM visits GROUP BY city", encoding="utf-8"
    )
    run = cli.run(
        *("import", "convert", "report.sql", "--dialect", "duckdb", "--name", "report"),
        *("--project", root, "--module", "reports/report.pietto"),
        *("--emission-contract", "contract.json", "--output", "review"),
        *("--from", "visits.parquet", "--format", "json"),
        cwd=tmp_path,
    )
    assert run.code == 0, run.text
    assert '= duckdb.arrow("visits")\n' in module(root)
    assert cli.run("check", "--project", root).code == 0


SHOP = {
    "postgres": """CREATE TABLE public.orders (
    order_id bigint PRIMARY KEY, customer text NOT NULL, status text NOT NULL, amount numeric(12, 2) NOT NULL
);
CREATE TABLE public.order_lines (
    order_id bigint NOT NULL REFERENCES public.orders, line_no bigint NOT NULL, qty bigint NOT NULL,
    status text NOT NULL, amount numeric NOT NULL, "Unit price" bigint, PRIMARY KEY (order_id, line_no)
);
""",
    "mysql": """CREATE TABLE tpch.orders (
    order_id bigint NOT NULL PRIMARY KEY, customer varchar(20) NOT NULL, status varchar(20) NOT NULL,
    amount decimal(12, 2) NOT NULL
) DEFAULT CHARSET=utf8mb4;
CREATE TABLE tpch.order_lines (
    order_id bigint NOT NULL, line_no bigint NOT NULL, qty bigint NOT NULL,
    status varchar(20) NOT NULL, amount geometry NOT NULL, `Unit price` bigint, PRIMARY KEY (order_id, line_no)
) DEFAULT CHARSET=utf8mb4;
""",
}
NAMES = ("orders", "order_lines")
PART = """export source orders, source lines, relationship {0}

shape Order:
    order_id: Int
    customer: Text
    status: Text
    order_key = unique(order_id)

shape Line:
    order_id: Int
    line_no: Int
    qty: Int
    line_key = unique(order_id, line_no)

source orders: Order = {1}

source lines: Line = {2}

relationship {0}(line: Line, order: Order): line.order_id == order.order_id
"""


def shop(tmp_path: Path, dialect: str, relationship: str = "LineOrder") -> Path:
    """A project whose shape of the lines leaves columns of the table out."""
    connector = contract.CONNECTORS[dialect]
    text = PART.format(relationship, *map(connector.format, NAMES))
    root = cli.project(tmp_path, {"model.pietto": text}, CONFIG)
    (tmp_path / "shop.sql").write_text(SHOP[dialect], encoding="utf-8")
    drafted = contract.draft(root, dialect, "--from", tmp_path / "shop.sql", "--write")
    assert drafted.code == 0, drafted.text
    return root


def refusal(run: cli.Run) -> dict[str, str]:
    assert run.code == 1, run.text
    [finding] = run.json["diagnostics"]
    return finding


def review(tmp_path: Path, name: str = "review") -> dict[str, object]:
    return json.loads((tmp_path / name / "review.json").read_text("utf-8"))


def premises(document: dict[str, object]) -> list[tuple[str, str]]:
    certificates = document["certificates"]
    assert isinstance(certificates, list)
    return [(p["key"], p["about"]) for c in certificates for p in c["premises"]]


LATE = (
    "SELECT o.order_id FROM @orders AS o WHERE {}EXISTS (SELECT 1 FROM @order_lines AS l"
    " WHERE l.order_id = o.order_id AND {})"
)
GROUPED = (
    "SELECT l.qty + 1 AS {0}, count(*) AS n FROM @order_lines AS l GROUP BY l.qty, {0}"
)


@pytest.mark.parametrize("dialect", DATABASE)
@pytest.mark.parametrize(
    ("sql", "whole"),
    [
        (LATE.format("", "status = 'late'"), LATE.format("", "customer = 'late'")),
        (LATE.format("NOT ", "status = 'late'"), LATE.format("NOT ", "customer = 'a'")),
        (GROUPED.format("status"), GROUPED.format("more")),
    ],
)
def test_a_column_that_the_shape_leaves_out_is_no_other_column(
    tmp_path: Path, dialect: str, sql: str, whole: str
):
    root = shop(tmp_path, dialect)
    before = files(root)
    # The table can have any column that the contract does not list.
    for text in (sql, whole):
        finding = refusal(convert(tmp_path, root, dialect, text))
        assert (finding["code"], finding["detail"]) == (
            "PIE-M1003",
            "sql_column_missing",
        )
        assert "may have a column of this name" in finding["message"]
        assert "--from" in finding["suggestion"]
    # A file of the database says which ones it has.
    finding = refusal(convert(tmp_path, root, dialect, sql, "--from", "shop.sql"))
    assert "its source lines has no field for it" in finding["message"]
    assert "contract draft --replace lines" in finding["suggestion"]
    assert files(root) == before
    run = convert(tmp_path, root, dialect, whole, "--from", "shop.sql")
    assert run.code == 0, run.text


def test_the_name_of_the_outer_table_says_which_column_it_is(tmp_path: Path):
    root = shop(tmp_path, "postgres")
    sql = LATE.format("", "o.status = 'late'")
    run = convert(tmp_path, root, "postgres", sql)
    assert run.code == 0, run.text
    assert "orders.status == " in module(root)


@pytest.mark.parametrize("dialect", DATABASE)
def test_an_exists_over_a_query_reads_a_table_of_the_module(
    tmp_path: Path, dialect: str
):
    root = shop(tmp_path, dialect)
    sql = (
        "WITH late AS (SELECT order_id, max(qty) AS most FROM @order_lines"
        " GROUP BY order_id) SELECT o.order_id FROM @orders AS o WHERE NOT EXISTS"
        " (SELECT 1 FROM late WHERE late.order_id = o.order_id AND most > 3)"
    )
    run = convert(tmp_path, root, dialect, sql, "--from", "shop.sql")
    assert run.code == 0, run.text
    text = module(root)
    assert "\ntable late:\n" in text and "\nquery report:\n    from orders\n" in text
    generated = (tmp_path / "review" / "generated.sql").read_text("utf-8")
    assert emitted(root, dialect) == generated


def test_an_unsupported_mysql_enum_is_named_without_its_long_list(tmp_path: Path):
    root = cli.project(tmp_path, {}, CONFIG)
    labels = ",".join(f"'{letter * 150}'" for letter in "ab")
    (tmp_path / "shop.sql").write_text(
        f"CREATE TABLE tpch.orders (id bigint, status enum({labels}) CHARACTER SET latin1);",
        encoding="utf-8",
    )
    sql = "SELECT status FROM @orders"
    finding = refusal(convert(tmp_path, root, "mysql", sql, "--from", "shop.sql"))
    assert "status (enum (2 labels))" in finding["message"]
    assert labels not in finding["message"]


def test_an_import_refuses_dumps_with_different_enum_orders(tmp_path: Path):
    root = cli.project(tmp_path, {}, CONFIG)
    table = "CREATE TABLE tpch.orders (id bigint, status enum({}) COLLATE utf8mb4_bin);"
    for path, labels in (("a.sql", "'ok','sad'"), ("b.sql", "'sad','ok'")):
        (tmp_path / path).write_text(table.format(labels), encoding="utf-8")
    sql = "SELECT id FROM @orders ORDER BY status"
    run = convert(tmp_path, root, "mysql", sql, "--from", "a.sql", "--from", "b.sql")
    assert run.code == 2 and run.json["errors"][0]["kind"] == "draft_input_mismatch"


def test_a_mysql_timestamp_rests_on_the_time_zone_of_the_session(tmp_path: Path):
    root = cli.project(tmp_path, {}, CONFIG)
    (tmp_path / "visits.sql").write_text(
        "CREATE TABLE tpch.visits (id bigint NOT NULL PRIMARY KEY,"
        " at timestamp(6) NOT NULL, seen datetime(6) NOT NULL);\n",
        encoding="utf-8",
    )
    sql = "SELECT id, at, seen FROM @visits"
    run = convert(tmp_path, root, "mysql", sql, "--from", "visits.sql")
    assert run.code == 0, run.text
    assert premises(review(tmp_path)) == [("session_time_zone", "time_zone is +00:00")]


def test_the_way_to_a_field_that_a_refusal_names_works(tmp_path: Path):
    root = shop(tmp_path, "postgres")
    sql = "SELECT l.qty FROM @order_lines AS l WHERE l.status = 'late'"
    for options in ((), ("--from", "shop.sql")):
        finding = refusal(convert(tmp_path, root, "postgres", sql, *options))
        assert (
            "add one there and write the source's entry again" in finding["suggestion"]
        )
    assert "--replace lines --from FILE --write" in finding["suggestion"]
    path = root / "model.pietto"
    text = path.read_text(encoding="utf-8").replace(
        "    qty: Int\n", "    qty: Int\n    status: Text\n"
    )
    path.write_text(text, encoding="utf-8")
    catalog = tmp_path / "shop.sql"
    again = contract.draft(
        *(root, "postgres", "--replace", "lines", "--from", catalog, "--write")
    )
    assert again.code == 0, again.text
    run = convert(tmp_path, root, "postgres", sql)
    assert run.code == 0, run.text


def test_a_column_whose_name_no_field_can_have_is_mapped_by_hand(tmp_path: Path):
    root = shop(tmp_path, "postgres")
    sql = 'SELECT l."Unit price" AS price FROM @order_lines AS l'
    finding = refusal(convert(tmp_path, root, "postgres", sql, "--from", "shop.sql"))
    assert "no field can have its name, Unit price" in finding["message"]
    assert "--replace" not in finding["suggestion"]
    assert "map it to the column by hand" in finding["suggestion"]
    path = root / "model.pietto"
    text = path.read_text(encoding="utf-8").replace(
        "    qty: Int\n", "    qty: Int\n    unit_price: Int | None\n"
    )
    path.write_text(text, encoding="utf-8")
    entries = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    [fields] = [
        e["fields"] for e in entries["sources"] if e["selector"]["name"] == "lines"
    ]
    whole = {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)}
    storage = {"storage": {"kind": "pg_int8"}, "nullable": True, "domain": whole}
    price = {"name": "unit_price", "column": "Unit price", "representation": storage}
    fields.append({"ordinal": 3, **price})
    (root / "contract.json").write_text(json.dumps(entries), encoding="utf-8")
    run = convert(tmp_path, root, "postgres", sql, "--from", "shop.sql")
    assert run.code == 0, run.text


@pytest.mark.parametrize("entry", [False, True])
def test_a_field_of_another_type_than_its_column_says_so(tmp_path: Path, entry: bool):
    text = PART.format("LineOrder", *map(contract.CONNECTORS["postgres"].format, NAMES))
    text = text.replace("    qty: Int\n", "    qty: Int\n    status: Int\n")
    root = cli.project(tmp_path, {"model.pietto": text}, CONFIG)
    (tmp_path / "shop.sql").write_text(SHOP["postgres"], encoding="utf-8")
    catalog = tmp_path / "shop.sql"
    if entry:
        drafted = contract.draft(root, "postgres", "--from", catalog, "--write")
        assert drafted.code == 0, drafted.text
    sql = "SELECT l.qty FROM @order_lines AS l WHERE l.status = 'late'"
    finding = refusal(convert(tmp_path, root, "postgres", sql, "--from", "shop.sql"))
    assert "the field is Int; the column is text" in finding["message"]
    assert "give the field the type of the column" in finding["suggestion"]
    assert "--replace lines --from FILE --write" in finding["suggestion"]
    text = text.replace("    status: Int\n", "    status: Text\n")
    (root / "model.pietto").write_text(text, encoding="utf-8")
    options = ("--replace", "lines", "--from", catalog, "--write")
    again = contract.draft(root, "postgres", *options)
    assert again.code == 0, again.text
    run = convert(tmp_path, root, "postgres", sql, "--from", "shop.sql")
    assert run.code == 0, run.text


def test_a_refused_column_is_that_of_its_own_source_and_field(tmp_path: Path):
    dump = "CREATE TABLE {}.orders (id bigint PRIMARY KEY, status text NOT NULL, state bigint NOT NULL);\n"
    catalog = tmp_path / "shop.sql"
    catalog.write_text(dump.format("public") + dump.format("old"), encoding="utf-8")
    model = (
        "export source orders\n\nshape Order:\n    id: Int\n{}\n"
        'source orders: Order = postgres.table("{}.orders")\n'
    )
    texts = {
        "a.pietto": model.format("    status: Int\n", "public"),
        "b.pietto": model.format("", "old"),
    }
    root = cli.project(tmp_path, texts, CONFIG)
    drafted = contract.draft(root, "postgres", "--from", catalog, "--write")
    assert drafted.code == 0, drafted.text
    sql = "SELECT o.id FROM {}.orders AS o WHERE o.status = 'late'"
    options = ("--from", "shop.sql")

    def refused(namespace: str) -> dict[str, str]:
        text = sql.format(namespace)
        return refusal(convert(tmp_path, root, "postgres", text, *options))

    # Two sources have the name, and the field of the other one is of another type.
    assert "the field is Int; the column is text" in refused("public")["message"]
    assert "its source orders has no field for it" in refused("old")["message"]
    # The field has the column's name, and it reads another column.
    path = root / "contract.json"
    entries = json.loads(path.read_text(encoding="utf-8"))
    [fields] = [
        entry["fields"]
        for entry in entries["sources"]
        if entry["relation"]["namespace"] == "public"
    ]
    fields.append({**fields[0], "ordinal": 1, "name": "status", "column": "state"})
    path.write_text(json.dumps(entries), encoding="utf-8")
    assert "its source orders has no field for it" in refused("public")["message"]


def test_a_report_over_wide_drafted_tables_says_how_to_go_on(tmp_path: Path):
    root = cli.project(tmp_path, {}, CONFIG)
    columns = "".join(f", c{i} bigint" for i in range(900))
    dump = "".join(
        f"CREATE TABLE public.t{i} (id bigint PRIMARY KEY{columns});\n"
        for i in range(2)
    )
    (tmp_path / "wide.sql").write_text(dump, encoding="utf-8")
    sql = "SELECT x.id FROM @t0 AS x JOIN @t1 AS y ON y.id = x.id"
    finding = refusal(convert(tmp_path, root, "postgres", sql, "--from", "wide.sql"))
    assert finding["detail"] == "generated_structure_limit_exceeded"
    assert "a shape of the columns that you need" in finding["suggestion"]
    # A source of the project with a narrow shape is the way.
    narrow = (
        "export source t0\n\nshape T0:\n    id: Int\n\n"
        'source t0: T0 = postgres.table("public.t0")\n'
    )
    (root / "t0.pietto").write_text(narrow, encoding="utf-8")
    run = convert(
        *(tmp_path, root, "postgres", sql),
        *("--from", "wide.sql", "--output", "narrow"),
    )
    assert run.code == 0, run.text


@pytest.mark.parametrize("dialect", DATABASE)
def test_a_second_report_finds_each_column_of_a_drafted_table(
    tmp_path: Path, dialect: str
):
    root = cli.project(tmp_path, {}, CONFIG)
    (tmp_path / "shop.sql").write_text(SHOP[dialect], encoding="utf-8")
    first = "SELECT sum(l.qty) AS units FROM @order_lines AS l"
    run = convert(tmp_path, root, dialect, first, "--from", "shop.sql")
    assert run.code == 0, run.text
    text = module(root)
    assert "    order_lines_key = unique(order_id, line_no)\n" in text
    # Neither a type nor a name that Pietto does not have stops the draft.
    assert (
        "amount" not in text
        and "    status: Text\n    unit_price: Int | None\n" in text
    )
    price = {"postgres": '"Unit price"', "mysql": "`Unit price`"}[dialect]
    named = ("--module", "reports/named.pietto", "--output", "named")
    sql = f"SELECT sum(l.{price}) AS prices FROM @order_lines AS l"
    run = convert(tmp_path, root, dialect, sql, "--from", "shop.sql", *named)
    assert run.code == 0, run.text
    assert "sum(unit_price)" in (root / "reports/named.pietto").read_text("utf-8")
    second = ("--module", "reports/second.pietto", "--output", "second")
    joined = (
        "SELECT o.status, sum(o.amount) AS total FROM @orders AS o JOIN @order_lines AS l"
        " ON l.order_id = o.order_id AND l.line_no = 1 WHERE l.status = 'late' GROUP BY o.status"
    )
    run = convert(tmp_path, root, dialect, joined, "--from", "shop.sql", *second)
    assert run.code == 0, run.text
    assert run.json["written"] == ["reports/second.pietto", "contract.json"]
    assert cli.run("check", "--project", root).code == 0
    # The column without a type is named, also where another table has one of its name.
    sql = LATE.format("", "amount > 100")
    third = ("--module", "reports/third.pietto", "--output", "third")
    finding = refusal(
        convert(tmp_path, root, dialect, sql, "--from", "shop.sql", *third)
    )
    assert "no type for this column: amount (" in finding["message"]
    # A shape can tell the digits of a `numeric` without any.
    declared = "with this field as `Decimal(p, s)`" in finding["suggestion"]
    assert declared == (dialect == "postgres")


def test_numeric_advice_follows_the_postgres_column_type(tmp_path: Path):
    def mixed(document: dict) -> None:
        edge = contract.relation(document, "extra", "edge")
        columns = {c["name"]: c for c in edge["columns"]}
        bare = columns["nu"]
        edge.update(
            constraints=[],
            unique_indexes=[],
            columns=[
                columns["id"],
                columns["f4"],
                columns["n"] | {"type": "numeric(10,2)"},  # modifier says (10,3)
                bare | {"type": "DECIMAL"},
                columns["nn"] | {"type": '"pg_catalog"."numeric"(5,-2)'},
                bare | {"ordinal": 15, "name": "bad", "typmod": -2},
                bare | {"ordinal": 16, "name": "wrong", "type_name": "int8"},
                columns["wide"],
            ],
        )
        document["relations"] = [edge]

    root = cli.project(tmp_path, {}, CONFIG)
    snapshot = contract.write_snapshot(tmp_path, "postgres", mixed)
    sql = "SELECT bad, nu, n, nn, wrong, wide, f4 FROM extra.edge"
    run = convert(tmp_path, root, "postgres", sql, "--from", snapshot)
    assert run.code == 1, run.text
    found = run.json["diagnostics"]
    assert {d["code"] for d in found} == {"PIE-M1003"}
    assert {d["detail"] for d in found} == {"sql_column_missing"}
    names = [sql[d["column"] - 1 : d["end_column"] - 1] for d in found]
    assert names == "bad nu n nn wrong wide f4".split()
    bad, bare, stale, negative, wrong, wide, real = found
    for item in (bare, negative, wide):
        assert "with this field as `Decimal(p, s)`" in item["suggestion"]
    for item in (bad, stale, wrong):
        assert "fresh catalog snapshot" in item["suggestion"]
        assert "Decimal" not in item["suggestion"]
    assert "cast it to another type" in real["suggestion"]

    star = "SELECT * FROM extra.edge"
    item = refusal(convert(tmp_path, root, "postgres", star, "--from", snapshot))
    assert (item["code"], item["detail"]) == ("PIE-M1002", "sql_construct_not_admitted")
    assert item["message"].endswith(
        'f4 (real), n (numeric(10,2)), nu (DECIMAL), nn ("pg_catalog"."numeric"(5,-2)), '
        "bad (numeric), wrong (numeric), wide (numeric(70,2))"
    )
    assert item["suggestion"] == "name the columns that the query needs"


@pytest.mark.parametrize("dialect", DATABASE)
def test_a_collation_that_no_file_states_is_a_premise_of_every_report(
    tmp_path: Path, dialect: str
):
    root = cli.project(tmp_path, {}, CONFIG)
    (tmp_path / "shop.sql").write_text(SHOP[dialect], encoding="utf-8")
    sql = "SELECT o.order_id FROM @orders AS o WHERE o.customer = 'ann'"
    for name in ("one", "two"):
        run = convert(
            *(tmp_path, root, dialect, sql, "--from", "shop.sql"),
            *("--module", f"{name}.pietto", "--output", name),
        )
        assert run.code == 0, run.text
        assert premises(review(tmp_path, name)) == [
            ("text_collation", "customer (not stated)")
        ]
    ordered = "SELECT o.customer FROM @orders AS o ORDER BY o.customer, o.order_id"
    run = convert(tmp_path, root, dialect, ordered, "--from", "shop.sql")
    if dialect == "postgres":
        assert "not stated" in refusal(run)["message"]
    else:
        assert run.code == 0 and premises(review(tmp_path)), run.text


@pytest.mark.parametrize("dialect", DATABASE)
@pytest.mark.parametrize("lacks", ["the table", "a column"])
def test_a_file_that_lacks_a_part_of_the_contract_confirms_no_collation(
    tmp_path: Path, dialect: str, lacks: str
):
    root = cli.project(tmp_path, {}, CONFIG)
    (tmp_path / "shop.sql").write_text(SHOP[dialect], encoding="utf-8")
    first = "SELECT o.order_id FROM @orders AS o"
    run = convert(tmp_path, root, dialect, first, "--from", "shop.sql")
    assert run.code == 0, run.text
    if lacks == "the table":
        # A dump of the new table alone.
        dump = f"CREATE TABLE {SCHEMA[dialect]}.pets (pet bigint NOT NULL PRIMARY KEY, person bigint NOT NULL);\n"
        join, about = " JOIN @pets AS p ON p.person = o.order_id", "o.status"
    else:
        # The table as it is since its first text column was dropped.
        text = {"postgres": "text", "mysql": "varchar(20)"}[dialect]
        dump = SHOP[dialect].replace(f" customer {text} NOT NULL,", "")
        assert dump != SHOP[dialect]
        join, about = "", "status"
    (tmp_path / "new.sql").write_text(dump, encoding="utf-8")
    sql = f"SELECT o.order_id FROM @orders AS o{join} WHERE o.status = 'late'"
    options = ("--from", "new.sql", "--module", "second.pietto", "--output", "second")
    run = convert(tmp_path, root, dialect, sql, *options)
    assert run.code == 0, run.text
    assert premises(review(tmp_path, "second")) == [
        ("text_collation", f"{about} (not stated)")
    ]
    ordered = sql + " ORDER BY o.status, o.order_id"
    options = ("--from", "new.sql", "--module", "third.pietto", "--output", "third")
    run = convert(tmp_path, root, dialect, ordered, *options)
    if dialect == "postgres":
        assert "not stated" in refusal(run)["message"]
    else:
        assert run.code == 0 and premises(review(tmp_path, "third")), run.text


def test_a_collation_that_the_file_states_is_named(tmp_path: Path):
    root = shop(tmp_path, "mysql")
    entry = (root / "contract.json").read_text(encoding="utf-8")
    assert "utf8mb4_0900_ai_ci" not in entry
    stated = SHOP["mysql"].replace(
        "customer varchar(20)", "customer varchar(20) COLLATE utf8mb4_0900_ai_ci"
    )
    (tmp_path / "shop.sql").write_text(stated, encoding="utf-8")
    sql = "SELECT o.order_id FROM @orders AS o WHERE o.customer = 'ann'"
    run = convert(tmp_path, root, "mysql", sql, "--from", "shop.sql")
    assert run.code == 0, run.text
    assert premises(review(tmp_path)) == [
        ("text_collation", "customer utf8mb4_0900_ai_ci")
    ]


def test_a_contract_that_is_full_says_how_to_go_on(tmp_path: Path):
    root = cli.project(tmp_path, {}, CONFIG)
    # A name counts twice in an entry.
    columns = ", ".join(f"{'c' * 5000}{i} BIGINT" for i in range(60))
    dump = "".join(f"CREATE TABLE t{i} (id BIGINT, {columns});\n" for i in range(2))
    (tmp_path / "wide.sql").write_text(dump, encoding="utf-8")

    def read(name: str, tables: str, entries: str) -> cli.Run:
        sql = f"SELECT x.id FROM {tables}"
        (tmp_path / "report.sql").write_text(sql, encoding="utf-8")
        return cli.run(
            *("import", "convert", "report.sql", "--dialect", "duckdb"),
            *("--name", "report", "--project", root, "--module", f"{name}.pietto"),
            *("--emission-contract", entries, "--output", f"review-{name}"),
            *("--from", "wide.sql", "--format", "json"),
            cwd=tmp_path,
        )

    run = read("first", "t0 AS x", "contract.json")
    assert run.code == 0, run.text
    both = "t0 AS x JOIN t1 AS y ON y.id = x.id"
    for tables, entries, way in [
        ("t1 AS x", "contract.json", "does not exist yet with --emission-contract"),
        (both, "both.json", "a shape of the columns that you need"),
    ]:
        run = read("second", tables, entries)
        [error] = run.json["errors"]
        assert (run.code, error["kind"]) == (2, "output_write"), run.text
        assert "1048576 bytes" in error["message"] and way in error["message"]
    run = read("second", "t1 AS x", "second.json")
    assert run.code == 0, run.text


def test_a_name_that_duckdb_reads_as_a_part_of_a_column(tmp_path: Path):
    root = cli.project(tmp_path, {}, CONFIG)
    (tmp_path / "shop.sql").write_text(
        "CREATE TABLE orders (id BIGINT PRIMARY KEY, x BIGINT NOT NULL);\n"
        "CREATE TABLE lines (id BIGINT PRIMARY KEY, o STRUCT(x BIGINT), doc JSON);\n",
        encoding="utf-8",
    )
    sql = (
        "SELECT {0}.id FROM orders AS {0} WHERE EXISTS"
        " (SELECT 1 FROM lines AS l WHERE l.id = 1 AND {0}.x = 3)"
    )
    for alias in ("o", "doc", "r"):
        (tmp_path / "report.sql").write_text(sql.format(alias), encoding="utf-8")
        run = cli.run(
            *("import", "convert", "report.sql", "--dialect", "duckdb"),
            *("--name", "report", "--project", root, "--module", "report.pietto"),
            *("--emission-contract", "contract.json", "--output", f"review-{alias}"),
            *("--from", "shop.sql", "--format", "json"),
            cwd=tmp_path,
        )
        if alias == "r":
            assert run.code == 0, run.text
        else:
            finding = refusal(run)
            assert f"has a column {alias}, and DuckDB" in finding["message"]
            assert "an alias that is no column's name" in finding["suggestion"]
    # No table around has the name: the report means the part.
    (tmp_path / "report.sql").write_text("SELECT o.x AS x FROM lines", encoding="utf-8")
    run = cli.run(
        *("import", "convert", "report.sql", "--dialect", "duckdb"),
        *("--name", "report", "--project", root, "--module", "part.pietto"),
        *("--emission-contract", "contract.json", "--output", "review-part"),
        *("--from", "shop.sql", "--format", "json"),
        cwd=tmp_path,
    )
    finding = refusal(run)
    assert "has a column o, and DuckDB" in finding["message"]
    assert "a view that gives the part as a column" in finding["suggestion"]
    assert "alias" not in finding["suggestion"]


@pytest.mark.skipif(os.name == "nt", reason="a limit for the size of a file is POSIX's")
@pytest.mark.parametrize("fails", ["the module", "the contract"])
def test_a_file_that_is_cut_off_is_taken_back(tmp_path: Path, fails: str):
    import resource

    root = cli.project(tmp_path, {}, CONFIG)
    before = files(root)
    # The module holds each column once in a short line, and the contract in a long entry.
    columns = ", ".join(f"column_{i} bigint" for i in range(60))
    dump = f"CREATE TABLE public.wide ({columns});\n"
    (tmp_path / "shop.sql").write_text(dump, encoding="utf-8")
    limits = resource.getrlimit(resource.RLIMIT_FSIZE)
    size = 1024 if fails == "the module" else 4096
    resource.setrlimit(resource.RLIMIT_FSIZE, (size, limits[1]))
    try:
        run = convert(
            *(tmp_path, root, "postgres", "SELECT w.column_1 FROM @wide AS w"),
            *("--from", "shop.sql", "--emission-contract", "contracts/new.json"),
        )
    finally:
        resource.setrlimit(resource.RLIMIT_FSIZE, limits)
    [error] = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "output_write"), run.text
    named = "reports/report.pietto" if fails == "the module" else "contracts/new.json"
    assert error["path"] == named
    assert files(root) == before
    assert [path.name for path in root.iterdir()] == ["pietto.toml"]


def test_a_table_that_no_source_can_read_says_why(tmp_path: Path):
    root = shop(tmp_path, "postgres")
    dump = SHOP["postgres"] + "CREATE TABLE public.marks (mark numeric NOT NULL);\n"
    (tmp_path / "shop.sql").write_text(dump, encoding="utf-8")
    sql = "SELECT m.mark FROM @marks AS m"
    finding = refusal(convert(tmp_path, root, "postgres", sql, "--from", "shop.sql"))
    assert finding["detail"] == "sql_table_missing"
    assert "numeric without digits: declare the field as" in finding["message"]
    # A source reads the table, and the dump states only a part of its columns.
    late = 'source late: Order = postgres.table("late_orders")\n'
    (root / "late.pietto").write_text(
        'from "model.pietto" import shape Order\n\nexport source late\n\n' + late,
        encoding="utf-8",
    )
    path = root / "model.pietto"
    text = path.read_text(encoding="utf-8")
    path.write_text(text.replace("export ", "export shape Order, ", 1), "utf-8")
    dump += "CREATE TABLE public.late_orders (days bigint) INHERITS (public.orders);\n"
    (tmp_path / "shop.sql").write_text(dump, encoding="utf-8")
    sql = "SELECT o.status FROM @late_orders AS o"
    finding = refusal(convert(tmp_path, root, "postgres", sql, "--from", "shop.sql"))
    assert finding["detail"] == "sql_table_missing"
    assert "the dump does not list the columns" in finding["message"]
    assert "name a catalog snapshot with --from" in finding["suggestion"]
    # A source that its module keeps to itself, with and without an entry.
    path = root / "model.pietto"
    text = path.read_text(encoding="utf-8").replace("source orders, ", "", 1)
    path.write_text(text, encoding="utf-8")
    sql = "SELECT o.status FROM @orders AS o"
    for options in ((), ("--from", "shop.sql")):
        finding = refusal(convert(tmp_path, root, "postgres", sql, *options))
        assert finding["suggestion"] == "export the source orders from its module"


def test_a_report_reads_the_tables_of_one_database(tmp_path: Path):
    root = shop(tmp_path, "mysql")
    sql = "SELECT o.status FROM @orders AS o JOIN crm.people AS p ON p.id = o.order_id"
    finding = refusal(convert(tmp_path, root, "mysql", sql))
    assert "another database than the one that --database names" in finding["message"]


def test_a_quoted_table_is_the_source_that_reads_it(tmp_path: Path):
    root = cli.project(
        tmp_path,
        {
            "model.pietto": "export source items\n\nshape Item:\n    qty: Int\n\n"
            'source items: Item = postgres.table("public.Order Lines")\n'
        },
        CONFIG,
    )
    (tmp_path / "shop.sql").write_text(
        'CREATE TABLE public."Order Lines" (qty bigint NOT NULL);\n', encoding="utf-8"
    )
    sql = 'SELECT sum("Order Lines".qty) AS units FROM @"Order Lines"'
    run = convert(tmp_path, root, "postgres", sql, "--from", "shop.sql")
    assert run.code == 0, run.text
    assert "    from items\n" in module(root)


@pytest.mark.parametrize("name", ["first", "sum", "any", "Decimal", "count"])
def test_a_relationship_with_the_name_of_a_function_is_imported_under_another(
    tmp_path: Path, name: str
):
    root = shop(tmp_path, "postgres", name)
    sql = (
        "SELECT o.customer, l.qty FROM @orders AS o"
        " JOIN @order_lines AS l ON l.order_id = o.order_id"
    )
    run = convert(tmp_path, root, "postgres", sql)
    assert run.code == 0, run.text
    text = module(root)
    assert f"import relationship {name} as {name}_2\n" in text
    assert f"on {name}_2(l, o)\n" in text
