"""`pietto import dbt`: a dbt project's artifacts become a Pietto project. The fixture is
what dbt Core 1.12.8 with dbt-postgres 1.11.0 compiled; the catalog is written by hand in
that adapter's form (development evidence, not a database's report)."""

import copy
import json
import re
from collections.abc import Callable
from pathlib import Path
from typing import Any

import _pietto_cli_public as cli
import _pietto_project_contract as contract
import pytest

FIXTURES = Path(__file__).parent / "fixtures" / "import_dbt"
SNAPSHOT = Path(__file__).parent / "fixtures" / "contract" / "snapshot.postgres.json"
type Change = tuple[str, str, str] | Callable[[dict[str, Any], dict[str, Any]], None]


def shop(directory: Path, *changes: Change) -> Path:
    """A dbt project whose artifacts have (file, old, new) replaced, or are changed by a call."""
    target = directory / "shop" / "target"
    target.mkdir(parents=True)
    texts = {}
    for kind in ("manifest", "catalog"):
        text = (FIXTURES / f"{kind}.json").read_text(encoding="utf-8")
        for change in changes:
            if not callable(change) and change[0] == kind:
                assert change[1] in text, change[1]
                text = text.replace(*change[1:])
        texts[kind] = json.loads(text)
    for change in changes:
        if callable(change):
            change(texts["manifest"], texts["catalog"])
    for kind, value in texts.items():
        (target / f"{kind}.json").write_text(json.dumps(value), encoding="utf-8")
    return directory / "shop"


def model(name: str, sql: str, columns: dict[str, str], *parents: str) -> Change:
    """The model with other SQL, whose relation has these columns."""

    def change(manifest: dict[str, Any], catalog: dict[str, Any]) -> None:
        node = manifest["nodes"][f"model.shop.{name}"]
        node["compiled_code"] = sql
        node["depends_on"]["nodes"] = list(parents)
        catalog["nodes"][f"model.shop.{name}"]["columns"] = {
            column: {"name": column, "type": kind, "index": index, "comment": None}
            for index, (column, kind) in enumerate(columns.items(), 1)
        }

    return change


def imported(
    directory: Path,
    *changes: Change,
    code: int = 1,
    options: tuple[str | Path, ...] = (),
    dialect: str = "postgres",
):
    root, output = shop(directory, *changes), directory / "out"
    run = cli.run(
        "import", "dbt", root, "--dialect", dialect, "--output", output,
        "--format", "json", *options,
    )  # fmt: skip
    assert run.code == code, run.text + run.err.decode()
    return output, run.json


def read(output: Path, name: str) -> str:
    return (output / name).read_text(encoding="utf-8")


SOURCES = """\
# Drafted by pietto contract draft; review before use.
export shape Customers, source customers, shape Orders, source orders, relationship OrdersCustomers

shape Customers:
    id: Int
    name: Text | None
    customers_id_key = unique(id)

shape Orders:
    id: Int | None
    customer_id: Int | None
    amount: Decimal(12, 2) | None
    status: Text | None
    placed: Date | None

source customers: Customers = postgres.table("raw.customers")

source orders: Orders = postgres.table("raw.orders")

relationship OrdersCustomers(child: Orders, parent: Customers): child.customer_id == parent.id

check source_accepted_values_raw_orders_status__open__shipped:
    from orders
    ensure status is None or status in ("open", "shipped")

check source_relationships_raw_orders_customer_id__id__source_raw_customers_:
    from orders
    ensure orders.customer_id is None or any(OrdersCustomers(orders, parent) for parent in customers)
"""

STAGED = """\
# Imported from the dbt model model.shop.stg_orders; review before use.
from "sources/raw.pietto" import source customers, source orders
export query stg_orders

query stg_orders:
    from orders
    where status != "draft"
    select:
        id
        customer_id
        amount
        status
        placed

check not_null_stg_orders_id:
    from stg_orders
    ensure id is not None

check relationships_stg_orders_customer_id__id__source_raw_customers_:
    from stg_orders
    ensure stg_orders.customer_id is None or any(parent.id == stg_orders.customer_id for parent in customers)

check unique_stg_orders_id:
    from stg_orders
    where id is not None
    group by id
    ensure count() == 1
"""

TOTALS = """\
# Imported from the dbt model model.shop.customer_totals; review before use.
from "models/staging/stg_orders.pietto" import query stg_orders
export query customer_totals

query customer_totals:
    let orders:
        from stg_orders
        select:
            id
            customer_id
            amount
            status
            placed
    from orders
    group by customer_id
    select:
        customer_id
        total = sum(amount) if count(amount) > 0 else None
        orders = count()
"""


def test_a_project_keeps_its_graph_its_keys_and_its_tests(tmp_path: Path):
    output, document = imported(tmp_path)
    assert read(output, "sources/raw.pietto") == SOURCES
    assert read(output, "models/staging/stg_orders.pietto") == STAGED
    assert read(output, "models/customer_totals.pietto") == TOTALS
    assert document["tests_left"] == []
    assert document["converted"][0] == "model.shop.open_orders"
    check = cli.run("check", "--project", output)
    assert check.code == 0, check.text
    for path in sorted(output.rglob("*.pietto")):
        run = cli.run("fmt", "--check", path)
        assert run.code == 0, path
    emit = (
        "emit-sql", "--project", output, "--dialect", "postgres",
        "--emission-contract", "contract.json",
    )  # fmt: skip
    sql = cli.run(
        *emit, "--module", "models/customer_report.pietto", "--kind", "query",
        "--name", "customer_report",
    ).json  # fmt: skip
    assert sql["status"] == "VERIFIED"
    assert sql["sql"] == read(output, "generated/customer_report.sql")
    rules = cli.run(*emit, "--all", "--kind", "check", "--format", "json")
    assert rules.json["status"] == "VERIFIED"
    names = {item["owner"]["name"] for item in rules.json["items"]}
    assert {"unique_stg_orders_id", "customers.customers_id_key"} <= names


def test_an_incremental_model_is_refused_and_its_readers_read_its_table(tmp_path: Path):
    output, document = imported(tmp_path)
    (refused,) = document["diagnostics"]
    assert (refused["code"], refused["detail"], refused["construct"]) == (
        "PIE-M1005",
        "dbt_model_not_admitted",
        "model",
    )
    assert refused["path"].endswith("shop/models/orders_seen.sql")
    assert not (output / "models/orders_seen.pietto").exists()
    tables = read(output, "sources/dbt_tables.pietto")
    assert 'postgres.table("marts.orders_seen")' in tables
    reader = read(output, "models/open_orders.pietto")
    assert 'from "sources/dbt_tables.pietto" import source orders_seen\n' in reader
    review = json.loads(read(output, "review.json"))
    (table,) = review["tables"]
    assert (table["model"], table["readers"], table["built_by"]) == (
        "model.shop.orders_seen",
        ["model.shop.open_orders"],
        "dbt",
    )


def test_a_model_without_an_incremental_one_exits_with_0(tmp_path: Path):
    view = ("manifest", '"materialized":"incremental"', '"materialized":"view"')
    output, document = imported(tmp_path, view, code=0)
    assert document["ok"] and document["diagnostics"] == []
    assert not (output / "sources/dbt_tables.pietto").exists()


def test_a_model_needs_an_explicit_choice_between_tied_groups(tmp_path: Path):
    report = """select customer_id as buyer, count(*) as n from "shop"."raw"."orders"
group by customer_id order by n desc"""

    def orders(suffix: str) -> Change:
        return model(
            "open_orders",
            f"{report}{suffix} limit 3",
            {"buyer": "bigint", "n": "bigint"},
            "source.shop.raw.orders",
        )

    output, document = imported(tmp_path / "ties", orders(""))
    [found] = [d for d in document["diagnostics"] if d["code"] == "PIE-S2389"]
    assert found["path"].endswith("models/open_orders.sql")
    assert found["line"] == 2 and "`, 1 ASC`" in found["suggestion"]
    assert not (output / "generated/open_orders.sql").exists()
    # The author may choose the other direction.
    output, document = imported(tmp_path / "chosen", orders(", 1 DESC"))
    assert "model.shop.open_orders" in document["converted"]
    module = read(output, "models/open_orders.pietto")
    assert "order by n desc, buyer desc nulls first" in module


def test_dbt_warns_even_when_an_average_only_sorts_the_groups(tmp_path: Path):
    view = ("manifest", '"materialized":"incremental"', '"materialized":"view"')
    report = model(
        "open_orders",
        """select customer_id as buyer from "shop"."raw"."orders"
           group by customer_id order by avg(amount) desc, customer_id limit 3""",
        {"buyer": "bigint"},
        "source.shop.raw.orders",
    )
    project, output = shop(tmp_path, view, report), tmp_path / "out"
    run = cli.run("import", "dbt", project, "--dialect", "postgres", "--output", output)
    assert run.code == 0 and "quotient_places" in run.text
    module = read(output, "models/open_orders.pietto")
    assert "order_key = avg(amount)" in module
    assert (
        "    select:\n        buyer\n    order by order_key desc nulls first, buyer"
        in module
    )


def test_a_model_test_becomes_a_key_of_the_source_whose_rows_it_passes_on(
    tmp_path: Path,
):
    unfiltered = ("manifest", r"\nwhere status <> 'draft'", "")
    output, _ = imported(tmp_path, unfiltered)
    source = read(output, "sources/raw.pietto")
    assert "    orders_id_key = unique(id)\n" in source
    assert "shape Orders:\n    id: Int\n" in source
    staged = read(output, "models/staging/stg_orders.pietto")
    assert "check unique_stg_orders_id" not in staged
    review = json.loads(read(output, "review.json"))
    became = {t["test"]: t["became"] for t in review["tests"]}
    assert became["unique_stg_orders_id"] == "declaration"


@pytest.mark.parametrize(
    ("sql", "hidden", "key"),
    [
        ("SELECT orders.* FROM raw.orders", False, True),
        ("SELECT o.*, o.id FROM raw.orders AS o", True, True),
        ("SELECT o.* FROM raw.orders o WHERE o.amount > 0", False, False),
    ],
    ids=["table", "named-invisible", "filtered"],
)
def test_mysql_qualified_star_passes_tests_only_for_all_rows(
    tmp_path: Path, sql: str, hidden: bool, key: bool
):
    def tested(manifest: dict[str, Any], catalog: dict[str, Any]) -> None:
        staged = "model.shop.stg_orders"
        nodes, table = manifest["nodes"], catalog["nodes"][staged]
        mysql_orders(manifest, catalog)
        nodes[staged]["relation_name"] = "marts.stg_orders"
        tests = {"not_null_stg_orders_id", "unique_stg_orders_id"}
        manifest["nodes"].update(
            (k, node)
            for k, node in nodes.items()
            if k == staged or node["name"] in tests
        )
        catalog["nodes"][staged] = table

    dump = tmp_path / "schema.sql"
    fields = (
        "id BIGINT INVISIBLE, customer_id BIGINT, amount BIGINT"
        if hidden
        else MYSQL_FIELDS
    )
    dump.write_text(f"CREATE TABLE raw.orders ({fields});", encoding="utf-8")
    names = ["customer_id", "amount", "id"] if hidden else ["id", "amount"]
    staged = model(
        "stg_orders", sql, dict.fromkeys(names, "bigint"), "source.shop.raw.orders"
    )
    reader = model(
        "open_orders",
        "SELECT id, amount FROM marts.stg_orders ORDER BY id LIMIT 2",
        {"id": "bigint", "amount": "bigint"},
        "model.shop.stg_orders",
    )
    output, document = imported(
        tmp_path,
        tested,
        staged,
        reader,
        dialect="mysql",
        options=("--from", dump),
        code=0 if key else 1,
    )
    source = read(output, "sources/raw.pietto")
    assert ("shape Orders:\n    id: Int\n" in source) == key
    assert ("orders_id_key = unique(id)" in source) == key
    assert ("model.shop.open_orders" in document["converted"]) == key
    if not key:
        assert [d["code"] for d in document["diagnostics"]] == ["PIE-S2389"]
        query = read(output, "models/staging/stg_orders.pietto")
        assert "check not_null_stg_orders_id:" in query
        assert "check unique_stg_orders_id:" in query


def test_a_model_that_is_refused_later_states_no_key_of_its_source(tmp_path: Path):
    """Its table is read, whose rows nobody compared with those of the source."""
    output, document = imported(
        tmp_path,
        ("manifest", r"\nwhere status <> 'draft'", ""),
        ("manifest", "select id, customer_id, amount, status, placed", "select id, customer_id, amount, status || '' as status, placed"),
    )  # fmt: skip
    assert "PIE-M1002" in {d["code"] for d in document["diagnostics"]}
    assert "orders_id_key" not in read(output, "sources/raw.pietto")
    tables = read(output, "sources/dbt_tables.pietto")
    assert "    stg_orders_id_key = unique(id)\n" in tables


def test_an_ephemeral_model_is_a_module_and_no_text_inside_its_readers(tmp_path: Path):
    output, _ = imported(tmp_path)
    reader = read(output, "models/recent_customers.pietto")
    assert 'from "models/recent.pietto" import query recent\n' in reader
    assert "__dbt__cte__" not in reader


def test_a_cte_beside_an_exists_is_a_table_of_the_model(tmp_path: Path):
    sql = (
        'with shipped as (select customer_id from "shop"."raw"."orders" where status '
        '= \'shipped\') select c.id, c.name from "shop"."raw"."customers" c where '
        "exists (select 1 from shipped s where s.customer_id = c.id)"
    )
    seen = model(
        "open_orders", sql, {"id": "bigint", "name": "text"},
        "source.shop.raw.orders", "source.shop.raw.customers",
    )  # fmt: skip
    output, document = imported(tmp_path, seen)
    assert "model.shop.open_orders" in document["converted"], document["diagnostics"]
    [path] = output.glob("models/**/open_orders.pietto")
    text = path.read_text(encoding="utf-8")
    assert "export query open_orders\n\ntable shipped:\n" in text
    assert "    where any(s.customer_id == customers.id for s in shipped)\n" in text


def test_the_readers_of_an_unconverted_ephemeral_model_stay_with_dbt(tmp_path: Path):
    # The same text stands in the model and in its reader.
    day = ("manifest", "placed >= date '2026-01-01'", "placed ~ 'a'")
    output, document = imported(tmp_path, day)
    found = {
        Path(d["path"]).name: d["message"]
        for d in document["diagnostics"]
        if "orders_seen" not in d["path"]
    }
    assert "no rule for this operator" in found["recent.sql"]
    assert "it reads model.shop.recent, an ephemeral" in found["recent_customers.sql"]
    assert not (output / "models/recent_customers.pietto").exists()


@pytest.mark.parametrize(
    ("changes", "detail", "why"),
    [
        ([("manifest", '"compiled":true', '"compiled":false')], "dbt_manifest_mismatch", "holds no compiled SQL"),
        ([("manifest", '"materialized":"table"', '"materialized":"delta"')], "dbt_model_not_admitted", "materialization delta"),
        ([("manifest", '"language":"sql"', '"language":"python"')], "dbt_model_not_admitted", "not written in SQL"),
        ([("manifest", "count(*) as orders", "count(*) as sales")], "dbt_manifest_mismatch", "lists other columns"),
        ([("manifest", r"with orders as (\n    select * from \"shop\".\"marts\".\"stg_orders\"", r"with orders as (\n    select * from marts.stg_orders")], "sql_table_missing", "declares no table that the SQL names so"),
        ([("catalog", '"type":"date"', '"type":"interval"')], "sql_construct_not_admitted", "no type or no name for: placed (interval)"),
        ([("catalog", '"placed"', '"Order Date"')], "sql_construct_not_admitted", "no type or no name for: Order Date (its name)"),
    ],
    ids="compiled materialized language columns table type name".split(),
)  # fmt: skip
def test_a_model_that_does_not_convert_is_named_with_its_reason(
    tmp_path: Path, changes: list, detail: str, why: str
):
    _, document = imported(tmp_path, *changes)
    found = [d for d in document["diagnostics"] if why in d["message"]]
    assert found and {d["detail"] for d in found} == {detail}, document["diagnostics"]


@pytest.mark.parametrize(
    "change",
    [
        ("manifest", '"dbt_version":"1.12.8"', '"dbt_version":"1.9.0"'),
        ("manifest", '"adapter_type":"postgres"', '"adapter_type":"snowflake"'),
        ("catalog", "source.shop.raw.orders", "source.shop.raw.others"),
    ],
    ids="release adapter project".split(),
)
def test_other_artifacts_are_an_input_error(
    tmp_path: Path, change: tuple[str, str, str]
):
    output, document = imported(tmp_path, change, code=2)
    assert [e["kind"] for e in document["errors"]] == ["draft_input_not_admitted"]
    assert not output.exists()


def test_a_project_without_its_artifacts_is_an_input_error(tmp_path: Path):
    run = cli.run(
        "import", "dbt", tmp_path, "--dialect", "postgres", "--output", tmp_path / "o",
    )  # fmt: skip
    assert run.code == 2
    assert b"target/manifest.json" in run.err


def test_a_value_that_dbt_would_cut_short_makes_no_check(tmp_path: Path):
    _, document = imported(tmp_path, ("manifest", '["open","shipped"]', '["it\'s"]'))
    assert document["tests_left"] == [
        "source_accepted_values_raw_orders_status__open__shipped"
    ]


def test_a_test_that_can_pass_over_a_row_is_left_with_its_reason(tmp_path: Path):
    warn = ("manifest", '"severity":"ERROR"', '"severity":"warn"')
    output, document = imported(tmp_path, warn)
    assert "unique_stg_orders_id" in document["tests_left"]
    review = json.loads(read(output, "review.json"))
    reasons = {t["test"]: t.get("reason", "") for t in review["tests"]}
    assert "that fail on any row" in reasons["unique_stg_orders_id"]


def test_a_column_that_no_field_can_be_named_after_says_so(tmp_path: Path):
    late = model(
        "open_orders", 'select id, "Order Date" as placed from "shop"."raw"."orders"',
        {"id": "bigint", "placed": "date"}, "source.shop.raw.orders",
    )  # fmt: skip
    _, document = imported(tmp_path, late, ("catalog", '"placed"', '"Order Date"'))
    (found,) = [d for d in document["diagnostics"] if "open_orders" in d["path"]]
    assert (found["code"], found["detail"]) == ("PIE-M1003", "sql_column_missing")
    assert "no field can have its name, Order Date" in found["message"]
    assert "read a view" in found["suggestion"]


SCHEMA = """
CREATE TABLE raw.customers (
    id bigint PRIMARY KEY,
    name text COLLATE pg_catalog."C" NOT NULL
);
CREATE TABLE raw.orders (
    id bigint PRIMARY KEY,
    customer_id bigint NOT NULL REFERENCES raw.customers (id),
    amount numeric(12,2),
    status text,
    placed date
);
"""


def test_a_schema_dump_states_what_the_catalog_leaves_out(tmp_path: Path):
    dump = tmp_path / "schema.sql"
    dump.write_text(SCHEMA, encoding="utf-8")
    output, _ = imported(tmp_path, options=("--from", dump))
    source = read(output, "sources/raw.pietto")
    assert "    name: Text\n" in source
    assert "    customer_id: Int\n" in source
    assert "    orders_key = unique(id)\n" in source
    staged = read(output, "models/staging/stg_orders.pietto")
    # The key is the database's, and the view keeps each of its columns that is never None.
    assert "    where id is not None\n" not in staged

    dump.write_text(SCHEMA.replace("amount", "price"), encoding="utf-8")
    other = tmp_path / "other"
    run = cli.run(
        "import", "dbt", tmp_path / "shop", "--dialect", "postgres", "--output", other,
        "--from", dump, "--format", "json",
    )  # fmt: skip
    (error,) = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "draft_input_mismatch")
    assert "raw.orders" in error["message"] and not other.exists()


def mysql_orders(manifest: dict[str, Any], catalog: dict[str, Any]) -> None:
    """One model of a table with an invisible customer_id in the middle."""
    source, view = "source.shop.raw.orders", "model.shop.open_orders"
    for document in (manifest, catalog):
        document["sources"] = {source: document["sources"][source]}
        document["nodes"] = {view: document["nodes"][view]}
    manifest["metadata"]["adapter_type"] = "mysql"
    manifest["sources"][source]["relation_name"] = "raw.orders"
    manifest["nodes"][view]["relation_name"] = "marts.open_orders"
    columns = catalog["sources"][source]["columns"]
    columns["amount"]["type"] = "bigint"
    catalog["sources"][source]["columns"] = {
        name: columns[name] for name in ("id", "customer_id", "amount")
    }


MYSQL_FIELDS = "id BIGINT, customer_id BIGINT INVISIBLE, amount BIGINT"


@pytest.mark.parametrize(
    ("sql", "names"),
    [
        ("SELECT * FROM raw.orders", ["id", "amount"]),
        ("SELECT o.* FROM raw.orders o", ["id", "amount"]),
        (
            "SELECT o.*, o.customer_id FROM raw.orders o",
            ["id", "amount", "customer_id"],
        ),
        (
            "WITH x AS (SELECT customer_id FROM raw.orders) SELECT * FROM x",
            ["customer_id"],
        ),
    ],
    ids=["bare", "qualified", "named", "cte"],
)
def test_mysql_star_leaves_invisible_columns_for_named_reads(
    tmp_path: Path, sql: str, names: list[str]
):
    dump = tmp_path / "schema.sql"
    dump.write_text(f"CREATE TABLE raw.orders ({MYSQL_FIELDS});", encoding="utf-8")
    view = model(
        "open_orders", sql, dict.fromkeys(names, "bigint"), "source.shop.raw.orders"
    )
    output, _ = imported(
        tmp_path, mysql_orders, view, code=0, dialect="mysql", options=("--from", dump)
    )
    assert "    customer_id: Int | None\n" in read(output, "sources/raw.pietto")
    query = read(output, "models/open_orders.pietto")
    assert query.rsplit("    select:\n", 1)[1].split() == names
    inner, outer = read(output, "generated/open_orders.sql").rsplit("SELECT ", 1)
    select, source = outer.split(" FROM ", 1)
    assert re.findall(r" AS `(\w+)`", select) == names
    if sql.startswith("WITH "):
        [(cte, column)] = re.findall(
            r"WITH `(\w+)` AS \(SELECT `\w+`\.`customer_id` AS `(\w+)` FROM `raw`\.`orders`",
            inner,
        )
        assert source.startswith(f"`{cte}` AS ")
        assert select.endswith(f".`{column}` AS `customer_id`")


@pytest.mark.parametrize(
    ("fields", "sql", "detail"),
    [
        (
            MYSQL_FIELDS.replace("amount BIGINT", "amount TIME"),
            "SELECT * FROM raw.orders",
            "sql_construct_not_admitted",
        ),
        (
            "id BIGINT INVISIBLE, customer_id BIGINT INVISIBLE, amount BIGINT INVISIBLE",
            "SELECT o.*, o.customer_id FROM raw.orders o",
            "sql_construct_not_admitted",
        ),
        (
            MYSQL_FIELDS,
            "SELECT customer_id FROM raw.orders a JOIN raw.orders b ON a.id = b.id",
            "sql_column_conflict",
        ),
    ],
    ids=["unsupported", "empty", "ambiguous"],
)
def test_mysql_invisible_columns_do_not_hide_refusals(
    tmp_path: Path, fields: str, sql: str, detail: str
):
    dump = tmp_path / "schema.sql"
    dump.write_text(f"CREATE TABLE raw.orders ({fields});", encoding="utf-8")
    view = model(
        "open_orders", sql, {"customer_id": "bigint"}, "source.shop.raw.orders"
    )
    output, document = imported(
        tmp_path, mysql_orders, view, dialect="mysql", options=("--from", dump)
    )
    (found,) = document["diagnostics"]
    assert found["detail"] == detail
    assert not output.exists()


def mysql_staged(manifest: dict[str, Any], catalog: dict[str, Any]) -> None:
    """An explicitly named projection and its reader, both absent from the catalog."""
    stage = "model.shop.stg_orders"
    parent = manifest["nodes"][stage]
    mysql_orders(manifest, catalog)
    parent.update(
        alias="published",
        relation_name="`marts`.`published`",
        compiled_code="SELECT id, customer_id, amount FROM raw.orders",
    )
    parent["config"]["materialized"] = "table"
    manifest["nodes"][stage] = parent
    reader = manifest["nodes"]["model.shop.open_orders"]
    reader["depends_on"]["nodes"] = [stage]
    reader["compiled_code"] = "SELECT * FROM `marts`.`published` p"
    catalog["nodes"].clear()


@pytest.mark.parametrize("evidence", ["dump", "snapshot", "listed", "named"])
def test_mysql_model_star_uses_the_stored_columns(tmp_path: Path, evidence: str):
    def change(manifest: dict, catalog: dict) -> None:
        if evidence == "listed":
            entry = copy.deepcopy(catalog["sources"]["source.shop.raw.orders"])
            entry["metadata"].update(schema="marts", name="published")
            entry["unique_id"] = "model.shop.stg_orders"
            catalog["nodes"][entry["unique_id"]] = entry
        if evidence == "named":
            reader = manifest["nodes"]["model.shop.open_orders"]
            reader["compiled_code"] = (
                "SELECT p.*, p.customer_id FROM `marts`.`published` p"
            )

    def snapshot(document: dict) -> None:
        table = contract.relation(document, "tpch", "region")
        integer = next(c for c in table["columns"] if c["type"] == "bigint")
        table.update(
            namespace="marts",
            name="published",
            indexes=[],
            columns=[
                integer | {"name": "amount", "ordinal": 3},
                integer | {"name": "customer_id", "ordinal": 2, "extra": "INVISIBLE"},
                integer | {"name": "id", "ordinal": 1},
            ],
        )
        document["relations"] = [table]

    if evidence == "snapshot":
        stated = contract.write_snapshot(tmp_path, "mysql", snapshot)
    else:
        stated = tmp_path / "schema.sql"
        stated.write_text(
            f"CREATE TABLE marts.published ({MYSQL_FIELDS});", encoding="utf-8"
        )
    output, _ = imported(
        tmp_path,
        mysql_staged,
        change,
        code=0,
        dialect="mysql",
        options=("--from", stated),
    )
    parent = read(output, "models/staging/stg_orders.pietto")
    assert parent.rsplit("    select:\n", 1)[1].split() == [
        "id",
        "customer_id",
        "amount",
    ]
    expected = ["id", "amount"] + (["customer_id"] if evidence == "named" else [])
    reader = read(output, "models/open_orders.pietto")
    assert reader.rsplit("    select:\n", 1)[1].split() == expected
    sql = read(output, "generated/open_orders.sql").rsplit("SELECT ", 1)[1]
    assert re.findall(r" AS `(\w+)`", sql.split(" FROM ", 1)[0]) == expected


@pytest.mark.parametrize("case", ["absent", "other", "ephemeral"])
def test_mysql_model_star_does_not_borrow_visibility(tmp_path: Path, case: str):
    def change(manifest: dict, _: dict) -> None:
        if case == "ephemeral":
            parent = manifest["nodes"]["model.shop.stg_orders"]
            parent["config"]["materialized"] = "ephemeral"
            parent["relation_name"] = None
            reader = manifest["nodes"]["model.shop.open_orders"]
            reader["compiled_code"] = (
                f"WITH __dbt__cte__published AS ({parent['compiled_code']}) "
                "SELECT * FROM __dbt__cte__published"
            )

    dump = tmp_path / "schema.sql"
    tables = ["raw.orders", "other.published", "marts.stg_orders"]
    if case == "ephemeral":
        tables.append("marts.published")
    dump.write_text(
        "".join(f"CREATE TABLE {name} ({MYSQL_FIELDS});\n" for name in tables),
        encoding="utf-8",
    )
    output, _ = imported(
        tmp_path,
        mysql_staged,
        change,
        code=0,
        dialect="mysql",
        options=() if case == "absent" else ("--from", dump),
    )
    reader = read(output, "models/open_orders.pietto")
    assert reader.rsplit("    select:\n", 1)[1].split() == [
        "id",
        "customer_id",
        "amount",
    ]


@pytest.mark.parametrize("case", ["order", "contract", "identity"])
def test_mysql_unlisted_model_still_needs_matching_evidence(tmp_path: Path, case: str):
    def change(manifest: dict, _: dict) -> None:
        parent = manifest["nodes"]["model.shop.stg_orders"]
        if case == "order":
            parent["compiled_code"] = "SELECT amount, customer_id, id FROM raw.orders"
        elif case == "contract":
            parent["config"]["contract"] = {"enforced": True}
        else:
            parent["schema"] = "other"

    dump = tmp_path / "schema.sql"
    dump.write_text(f"CREATE TABLE marts.published ({MYSQL_FIELDS});", encoding="utf-8")
    output, document = imported(
        tmp_path,
        mysql_staged,
        change,
        code=2 if case == "identity" else 1,
        dialect="mysql",
        options=("--from", dump),
    )
    assert not output.exists()
    if case == "identity":
        (error,) = document["errors"]
        assert error["kind"] == "draft_input_mismatch"
    else:
        assert any(
            d["detail"] == "dbt_manifest_mismatch"
            and d["path"].endswith("stg_orders.sql")
            for d in document["diagnostics"]
        )


def test_a_text_sorts_only_by_a_collation_that_is_stated(tmp_path: Path):
    """The catalog names none, and the database may sort `name` by a language."""
    sort = (
        "manifest",
        "as t on t.customer_id = c.id",
        "as t on t.customer_id = c.id\\norder by c.name",
    )
    _, document = imported(tmp_path, sort)
    (found,) = [d for d in document["diagnostics"] if d["code"] == "PIE-M1002"]
    assert "one that is not stated" in found["message"]
    assert found["path"].endswith("target/compiled/shop/models/customer_report.sql")
    dump = tmp_path / "schema.sql"
    dump.write_text(SCHEMA, encoding="utf-8")
    output = tmp_path / "sorted"
    run = cli.run(
        "import", "dbt", tmp_path / "shop", "--dialect", "postgres", "--output", output,
        "--from", dump, "--format", "json",
    )  # fmt: skip
    assert "PIE-M1002" not in {d["code"] for d in run.json["diagnostics"]}
    assert "    order by c.name\n" in read(output, "models/customer_report.pietto")


SORTED = """select id, case when id > 5 then 'big' else 'Small' end as band
from "shop"."marts"."orders_seen" order by band, id limit 2"""


def test_a_text_of_literals_sorts_only_by_a_stated_collation(tmp_path: Path):
    """It has the collation of the database, which en_US sorts `big` before `Small`."""
    banded = model(
        "open_orders", SORTED, {"id": "bigint", "band": "text"}, "model.shop.orders_seen"
    )  # fmt: skip
    _, document = imported(tmp_path / "a", banded)
    (found,) = [d for d in document["diagnostics"] if d["code"] == "PIE-M1002"]
    assert found["path"].endswith("open_orders.sql")
    assert "sorts by the collation of its column or of the database" in found["message"]
    snapshot = json.loads(SNAPSHOT.read_text(encoding="utf-8")) | {"relations": []}
    for provider, collation, converts in (
        ("c", "C", True),
        ("c", "en_US.utf8", False),
        ("b", "en_US.utf8", True),
        ("i", "C", False),
    ):
        snapshot["server"] |= {"datlocprovider": provider, "datcollate": collation}
        stated = tmp_path / "database.json"
        stated.write_text(json.dumps(snapshot), encoding="utf-8")
        case = tmp_path / f"{provider}-{collation}"
        _, document = imported(case, banded, options=("--from", stated))
        assert ("model.shop.open_orders" in document["converted"]) is converts, case


def enforce_totals(manifest: dict[str, Any], _: dict[str, Any]) -> None:
    node = manifest["nodes"]["model.shop.customer_totals"]
    node["config"]["contract"] = {"enforced": True, "alias_types": True}


def test_a_table_with_an_enforced_contract_has_to_hold_its_sql(tmp_path: Path):
    output, document = imported(tmp_path / "exact", enforce_totals)
    assert "model.shop.customer_totals" in document["converted"]
    rounds = ("catalog", '"type":"numeric"', '"type":"numeric(12,1)"')
    output, document = imported(tmp_path / "rounds", enforce_totals, rounds)
    (found,) = [d for d in document["diagnostics"] if "contract" in d["message"]]
    assert (found["code"], found["detail"]) == ("PIE-M1005", "dbt_model_not_admitted")
    assert "stores total as numeric(12,1)" in found["message"]
    # Its reader takes the rounded values from the table.
    reader = read(output, "models/customer_report.pietto")
    assert "import source customer_totals\n" in reader


def totals_snapshot(directory: Path, change: dict) -> Path:
    def totals(document: dict) -> None:
        edge = contract.relation(document, "extra", "edge")
        columns = {c["name"]: c for c in edge["columns"]}
        integer = columns["id"] | {
            "not_null": False,
            "not_null_valid": None,
            "not_null_no_inherit": None,
        }
        edge.update(
            namespace="marts",
            name="customer_totals",
            constraints=[],
            unique_indexes=[],
            columns=[
                integer | {"name": "customer_id"},
                columns["nu"] | {"name": "total", "ordinal": 2} | change,
                integer | {"name": "orders", "ordinal": 3},
            ],
        )
        document["relations"] = [edge]

    return contract.write_snapshot(directory, "postgres", totals)


def test_enforced_numeric_table_requires_agreeing_inputs(tmp_path: Path):
    def dump(name: str, kind: str) -> Path:
        path = tmp_path / name
        path.write_text(
            "CREATE TABLE marts.customer_totals "
            f"(customer_id bigint, total {kind}, orders bigint);",
            encoding="utf-8",
        )
        return path

    bare = dump("bare.sql", "numeric")
    rounds = dump("rounds.sql", "numeric(5,-2)")
    for first, second in ((bare, rounds), (rounds, bare)):
        output, document = imported(
            tmp_path / first.stem,
            enforce_totals,
            options=("--from", first, "--from", second),
            code=2,
        )
        (error,) = document["errors"]
        assert error["kind"] == "draft_input_mismatch"
        assert "marts.customer_totals" in error["message"] and not output.exists()

    snapshot = totals_snapshot(tmp_path, {})
    alias = dump("alias.sql", '"pg_catalog"."numeric"')
    _, document = imported(
        tmp_path / "plain",
        enforce_totals,
        options=("--from", snapshot, "--from", alias, "--from", bare),
    )
    models = {"model.shop.customer_totals", "model.shop.customer_report"}
    assert models <= set(document["converted"])
    # A matching pair overrides the project's catalog, which says plain numeric.
    signed = dump("signed.sql", "DECIMAL(5, -2)")
    _, document = imported(
        tmp_path / "signed",
        enforce_totals,
        options=("--from", signed, "--from", rounds),
    )
    assert models.isdisjoint(document["converted"])
    assert any(
        "stores total as numeric(5,-2)" in d["message"] for d in document["diagnostics"]
    )
    (reader,) = [d for d in document["diagnostics"] if "customer_report" in d["path"]]
    assert (reader["code"], reader["detail"]) == ("PIE-M1003", "sql_column_missing")
    assert "with this field as `Decimal(p, s)`" in reader["suggestion"]


@pytest.mark.parametrize(
    "change",
    [
        {"typmod": 329_730},  # numeric(5,-2), with the displayed type left unchanged
        {"typmod": 4_325_381},  # numeric(66,1)
        {"typmod": 65_543},  # numeric(1,3)
        {"typmod": -2},
        {"typmod": 655_367 + (1 << 11)},
        {"typmod": 655_367 + (1 << 32)},
        {"type_oid": 700},
        {"type_namespace": "other"},
        {"type_name": "float8"},
        {"type_type": "e"},
        {"type_type": "d"},
        {"enum_labels": ["one", "two"]},
        {"type": "numeric(5,-2)"},  # typmod alone says unconstrained
    ],
)
def test_enforced_numeric_table_uses_snapshot_typmod(tmp_path: Path, change: dict):
    snapshot = totals_snapshot(tmp_path, change)
    _, document = imported(tmp_path, enforce_totals, options=("--from", snapshot))
    assert "model.shop.customer_totals" not in document["converted"]
    assert "model.shop.customer_report" not in document["converted"]
    (found,) = [d for d in document["diagnostics"] if "stores total as" in d["message"]]
    assert (found["code"], found["detail"]) == ("PIE-M1005", "dbt_model_not_admitted")


def test_enforced_numeric_table_checks_the_displayed_scale(tmp_path: Path):
    # One row for 0.004 survives in numeric(14,3); numeric(14,2) stores 0.00.
    amount = ("catalog", '"type":"numeric(12,2)"', '"type":"numeric(14,3)"')
    models = {"model.shop.customer_totals", "model.shop.customer_report"}
    exact = totals_snapshot(tmp_path, {"type": "numeric(14,3)", "typmod": 917_511})
    _, document = imported(
        tmp_path / "exact", amount, enforce_totals, options=("--from", exact)
    )
    assert models <= set(document["converted"])
    for index, display in enumerate(("numeric(14,2)", "numeric(8,-2)")):
        case = tmp_path / str(index)
        case.mkdir()
        stale = totals_snapshot(case, {"type": display, "typmod": 917_511})
        _, document = imported(case, amount, enforce_totals, options=("--from", stale))
        assert models.isdisjoint(document["converted"])
        assert any(
            d["code"] == "PIE-M1005" and f"stores total as {display}" in d["message"]
            for d in document["diagnostics"]
        )
        (reader,) = [
            d for d in document["diagnostics"] if "customer_report" in d["path"]
        ]
        assert (reader["code"], reader["detail"]) == ("PIE-M1003", "sql_column_missing")
        assert "fresh catalog snapshot" in reader["suggestion"]
        assert "Decimal" not in reader["suggestion"]
        for first, second in ((exact, stale), (stale, exact)):
            output, document = imported(
                case / first.parent.name,
                amount,
                enforce_totals,
                options=("--from", first, "--from", second),
                code=2,
            )
            (error,) = document["errors"]
            assert error["kind"] == "draft_input_mismatch"
            assert "marts.customer_totals" in error["message"] and not output.exists()


def test_a_model_with_a_hook_that_deletes_is_read_as_its_table(tmp_path: Path):
    """Its test proves the rows that the hook left, and no key of the source."""

    def hooked(manifest: dict[str, Any], _: dict[str, Any]) -> None:
        node = manifest["nodes"]["model.shop.stg_orders"]
        node["compiled_code"] = node["compiled_code"].partition("where")[0]
        sql = "delete from {{ this }} where amount < 0"
        node["config"]["post-hook"] = [{"sql": sql, "transaction": True, "index": None}]

    output, document = imported(tmp_path, hooked)
    (found,) = [d for d in document["diagnostics"] if "hook" in d["message"]]
    assert "delete from {{ this }}" in found["message"]
    assert (
        "id: Int | None" in read(output, "sources/raw.pietto").partition("Orders:")[2]
    )
    tables = read(output, "sources/dbt_tables.pietto")
    assert "    stg_orders_id_key = unique(id)\n" in tables


def test_a_duckdb_project_converts(tmp_path: Path):
    types = (("bigint", "BIGINT"), ("text", "VARCHAR"), ("numeric(12,2)", "DECIMAL(12,2)"),
             ("numeric", "DECIMAL(38,2)"), ("date", "DATE"))  # fmt: skip
    changes = [("catalog", f'"type":"{old}"', f'"type":"{new}"') for old, new in types]
    adapter = ("manifest", '"adapter_type":"postgres"', '"adapter_type":"duckdb"')
    output, document = imported(tmp_path, adapter, *changes, dialect="duckdb")
    assert len(document["converted"]) == 6, document["diagnostics"]
    assert 'duckdb.arrow("orders")' in read(output, "sources/raw.pietto")
    run = cli.run("check", "--project", output)
    assert run.code == 0, run.text
    # A dump states the collations, which the catalog does not have.
    dump = tmp_path / "schema.sql"
    dump.write_text(
        "CREATE TABLE raw.customers (id BIGINT, name VARCHAR COLLATE NOCASE);\n",
        encoding="utf-8",
    )
    known = tmp_path / "known"
    known.mkdir()
    for directory, options, stated in (
        (tmp_path, (), "name (not stated)"),
        (known, ("--from", dump), "name NOCASE"),
    ):
        if options:
            output, _ = imported(
                directory, adapter, *changes, dialect="duckdb", options=options
            )
        review = json.loads(read(output, "review.json"))
        certificates = [c for m in review["models"] for c in m.get("certificates", [])]
        premises = [p for c in certificates for p in c["premises"]]
        assert {"key": "text_collation", "about": stated} in premises, premises


def test_a_cast_without_a_label_has_the_name_of_its_column(tmp_path: Path):
    plain = r"select id, customer_id, amount, status, placed\nfrom"
    cast = r"select id, customer_id, amount::numeric(14,2), status, placed\nfrom"
    output, document = imported(tmp_path, ("manifest", plain, cast))
    assert "model.shop.customer_totals" in document["converted"]
    staged = read(output, "models/staging/stg_orders.pietto")
    assert "        amount = Decimal(amount, 14, 2)\n" in staged


JOINED = """select o.id, o.amount, c.name from "shop"."marts"."stg_orders" o
join "shop"."raw"."customers" c on c.id = o.customer_id"""
TOTAL = """select f.name, sum(o.amount) as total from "shop"."raw"."orders" o
join "shop"."marts"."customer_totals" f on f.id = o.id group by f.name"""


def test_the_hint_for_a_total_over_a_join_names_a_way_that_works(tmp_path: Path):
    """The joined model is a JOIN itself: a test on it states no key, one on each source does."""
    facts = model(
        "customer_totals", JOINED, {"id": "bigint", "amount": "numeric(12,2)", "name": "text"},
        "model.shop.stg_orders", "source.shop.raw.customers",
    )  # fmt: skip
    total = model(
        "customer_report", TOTAL, {"name": "text", "total": "numeric"},
        "source.shop.raw.orders", "model.shop.customer_totals",
    )  # fmt: skip

    def tested(on: str) -> Change:
        def change(manifest: dict[str, Any], _: dict[str, Any]) -> None:
            nodes = manifest["nodes"]
            for kind in ("unique", "not_null"):
                known = f"test.shop.source_{kind}_raw_customers_id."
                (test,) = [n for key, n in nodes.items() if key.startswith(known)]
                own = copy.deepcopy(test)
                own["name"] = f"{kind}_{on.rpartition('.')[2]}_id"
                own["depends_on"]["nodes"] = [on]
                own["attached_node"] = on if on.startswith("model.") else None
                nodes[f"test.shop.{own['name']}.1"] = own

        return change

    on_model = tested("model.shop.customer_totals")
    _, document = imported(tmp_path / "model", facts, total, on_model)
    (found,) = [d for d in document["diagnostics"] if "customer_report" in d["path"]]
    way = "in dbt on the key of each source table that the model reads"
    assert way in found["suggestion"]
    on_source = tested("source.shop.raw.orders")
    _, document = imported(tmp_path / "source", facts, total, on_model, on_source)
    assert "model.shop.customer_report" in document["converted"]

    first = model(
        "open_orders", 'select id, placed from "shop"."raw"."orders" order by id limit 2',
        {"id": "bigint", "placed": "date"}, "source.shop.raw.orders",
    )  # fmt: skip
    _, document = imported(tmp_path / "ties", first)
    (found,) = [d for d in document["diagnostics"] if "open_orders" in d["path"]]
    assert found["code"] == "PIE-S2389" and way in found["suggestion"]
    _, document = imported(tmp_path / "key", first, on_source)
    assert "model.shop.open_orders" in document["converted"]

    # The tests are there, and a package's macro in the place of dbt's keeps them from it.
    def replaced(manifest: dict[str, Any], _: dict[str, Any]) -> None:
        manifest["macros"] = {"macro.elementary.materialization_test_default": {}}

    output, document = imported(tmp_path / "macro", first, on_source, replaced)
    (found,) = [d for d in document["diagnostics"] if "open_orders" in d["path"]]
    macro = "replaces dbt's macro materialization_test_default"
    assert found["code"] == "PIE-S2389" and way not in found["suggestion"]
    assert macro in found["suggestion"] and "--from" in found["suggestion"]
    tests = json.loads(read(output, "review.json"))["tests"]
    assert tests and all(macro in test["reason"] for test in tests)


def test_the_output_directory_is_looked_at_before_the_models(tmp_path: Path):
    """No model converts, which was the answer while the writer looked at the end."""
    python = ("manifest", '"language":"sql"', '"language":"python"')
    (tmp_path / "out").mkdir()
    (tmp_path / "out" / "mine.txt").write_text("x", encoding="utf-8")
    _, document = imported(tmp_path, python, code=2)
    (error,) = document["errors"]
    assert (error["kind"], error["message"]) == (
        "output_path",
        "The output directory is not empty.",
    )


def test_tables_past_the_contract_limit_are_named_before_the_models(tmp_path: Path):
    def wide(manifest: dict[str, Any], catalog: dict[str, Any]) -> None:
        known = "source.shop.raw.orders"
        for number in range(200):
            table, own = f"t{number}", f"source.shop.raw.t{number}"
            node = manifest["sources"][known] | {"name": table, "identifier": table}
            node["relation_name"] = f'"shop"."raw"."{table}"'
            manifest["sources"][own] = node
            entry = copy.deepcopy(catalog["sources"][known])
            entry["metadata"]["name"] = table
            entry["columns"] = {
                f"c{i}": {"name": f"c{i}", "type": "numeric(12,2)", "index": i}
                for i in range(1, 41)
            }
            catalog["sources"][own] = entry

    _, document = imported(tmp_path, wide, code=2)
    (error,) = document["errors"]
    assert error["kind"] == "output_write"
    assert "contract of the project's tables has" in error["message"]


def test_a_model_with_subtotals_keeps_its_totals_for_its_readers(tmp_path: Path):
    output, _ = imported(
        tmp_path,
        model(
            "customer_totals",
            "select customer_id, status, grouping(customer_id, status) as level, "
            'sum(amount) as total, count(*) as orders from "shop"."marts"."stg_orders" '
            "group by rollup (customer_id, status)",
            {
                "customer_id": "bigint",
                "status": "text",
                "level": "integer",
                "total": "numeric",
                "orders": "bigint",
            },
            "model.shop.stg_orders",
        ),
    )
    text = read(output, "models/customer_totals.pietto")
    assert "    group by rollup(customer_id, status)\n" in text
    assert "        level = grouping_id(customer_id, status)\n" in text
