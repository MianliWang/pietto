"""Models (Q15) in EXPLICIT_MODULES projects and package trees: export, import, the relation that
an imported model brings, and the refusals that need more than one module."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_project_check import _check, _check_packages, _package
from _pietto_sql_check_project import contract, source, write
from _pietto_semantic_models import (
    ADDS_TWICE,
    MODELS,
    NONE,
    REFUSED,
    RELATIONSHIPS,
    SCHEMA,
    SHAPES,
    SOURCES,
    STORED_JOIN,
    SUMS,
    places,
)
from pietto.cli import main

EXPORT_ALL = (
    "export shape Nation, shape Customer, shape Order, shape Line\n"
    "export source nation, source customer, source orders, source lineitem\n"
    "export relationship LineOrder, relationship OrderCustomer, relationship CustomerNation\n"
)
BASE = EXPORT_ALL + SCHEMA
IMPORTS = (
    'from "base.pietto" import source nation, source customer, source orders, source lineitem\n'
    'from "base.pietto" import relationship LineOrder, relationship OrderCustomer, '
    "relationship CustomerNation\n"
)
MODEL = IMPORTS + MODELS + "\nexport model customer, model orders, model lineitem\n"


def _query(relation: str, name: str = "q") -> str:
    return f"query {name}:\n    from {relation}\n    select:\n        o_orderkey\n"


@pytest.mark.parametrize(
    "reader",
    [
        # An imported model brings its relation, under the name that it is given.
        'from "model.pietto" import model orders\n' + _query("orders"),
        'from "model.pietto" import model orders as o\n' + _query("o"),
        'from "model.pietto" import (\n    model orders,\n    model lineitem,\n)\n'
        + _query("orders"),
        # The same relation by its model and by its source is one relation.
        'from "model.pietto" import model orders\n'
        'from "base.pietto" import source orders as o\n' + _query("o"),
        'from "model.pietto" import model orders, source orders as o\n' + _query("o"),
    ],
)
def test_a_model_is_exported_and_imported(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], reader: str
) -> None:
    # A module may export a model and its relation, each by its own item.
    model = MODEL + "export source orders\n"
    files = {"base.pietto": BASE, "model.pietto": model, "reader.pietto": reader}
    assert _check(tmp_path, capsys, files) == []


def test_members_cross_modules(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    near = (
        IMPORTS
        + "shift: Int = 1\n\n"
        + "def moved(k: Int) -> Int: return k + shift\n\n"
        + "model nation:\n    key = moved(n_nationkey)\n\n"
        + "model customer:\n    nation = nation on CustomerNation(customer, nation)\n"
        + "    big = moved(c_custkey) > 100\n    customers = count()\n\n"
        + "export model customer\n"
    )
    again = 'from "near.pietto" import model customer as c\nexport model c\n'
    far = (
        'from "base.pietto" import source orders\n'
        'from "again.pietto" import model c as buyers\n\n'
        "model orders:\n"
        "    buyer = buyers on buyer.c_custkey == o_custkey\n"
        "    nation_key = buyer.nation.key\n"
        "    nation_name = buyer.nation.n_name\n"
        "    big_orders = sum(1 if buyer.big else 0)\n"
        "    buyers = buyer.customers\n"
        "    weighted = sum(orders.o_custkey * buyer.nation.key)\n"
        "    wrong = {}\n"
    )
    files = {
        "again.pietto": again,
        "base.pietto": BASE,
        "far.pietto": far.format("buyer.nation.key + 1"),
        "near.pietto": near,
    }
    accepted = tmp_path / "accepted"
    accepted.mkdir()
    assert _check(accepted, capsys, files) == []
    for wrong, code in [
        ("upper(buyer.nation.key)", "PIE-S2104"),
        ("buyer.nation.kay", "PIE-S2102"),
        ("buyer.customers + o_custkey", "PIE-S2908"),
    ]:
        files["far.pietto"] = far.format(wrong)
        refused = tmp_path / code
        refused.mkdir()
        [found] = _check(refused, capsys, files)
        assert found[:3] == (code, "far.pietto", 11)
        assert "$" not in found[4]


def test_a_sum_of_a_measure_is_never_none(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    far = """from "work.pietto" import model work, def whole

shape Day:
    id: Int
    day_key = unique(id)

source day: Day = postgres.table("day")

model day:
    works = work on works.hours == day.id
    hours = whole(works.total_hours)
"""
    exports = "\nexport model work\nexport def whole\n"
    for place, member in enumerate(["whole(sum(id))", *NONE]):
        root = tmp_path / str(place)
        root.mkdir()
        files = {"day.pietto": far, "work.pietto": SUMS.format(member) + exports}
        codes = [found[0] for found in _check(root, capsys, files)]
        assert codes == (["PIE-S2395"] if place else []), member


def test_a_member_reads_what_its_module_imports(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A constant, and a def named as the built-in `total`, which it then is not."""

    files = {
        "base.pietto": BASE,
        "far.pietto": "least: Int = 3\n\ndef total(x: Int) -> Int: return x * 2\n\n"
        "export constant least, def total\n",
        "near.pietto": IMPORTS
        + 'from "far.pietto" import constant least, def total\n\n'
        + "model orders:\n    late = o_custkey + least\n    twice = total(o_custkey)\n"
        + "    x = sum(late) + least\n    y = sum(twice)\n",
    }
    assert _check(tmp_path, capsys, files) == []


def test_a_constant_has_no_name_of_a_member_that_an_import_brings(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """At the constant alone, whether or not something reads the member."""

    reader = (
        'from "base.pietto" import source orders\n'
        'from "model.pietto" import model customer as buyers\n\n'
        "{}: Int = 3\n\n"
        "model orders:\n    buyer = buyers on buyer.c_custkey == o_custkey\n    x = {}\n"
    )
    model = MODEL.replace(
        "model orders:",
        "    big = c_custkey > 3\n    customers = count()\n\nmodel orders:",
    )
    for number, (name, read) in enumerate(
        [
            ("big", "buyer.big"),
            ("big", "buyer.c_mktsegment"),
            ("customers", "buyer.customers"),
            ("nation", "buyer.nation.n_name"),
        ]
    ):
        root = tmp_path / str(number)
        root.mkdir()
        files = {"base.pietto": BASE, "model.pietto": model}
        files["reader.pietto"] = reader.format(name, read)
        [found] = _check(root, capsys, files)
        assert found[:4] == ("PIE-S2391", "reader.pietto", 4, 1)
        assert f"Constant `{name}` is also a member" in found[4]
        assert "`model buyers`" in found[4]


def test_a_member_of_a_model_that_is_not_imported_is_told_its_import(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    imports = (
        'from "base.pietto" import source orders\n'
        'from "base.pietto" import source customer as buyers, source lineitem\n\n'
    )
    reader = (
        "model orders:\n    buyer = buyers on buyer.c_custkey == o_custkey\n"
        "    lines = lineitem on lines.l_orderkey == o_orderkey\n    x = {}\n"
    )
    near = (
        IMPORTS
        + "model customer:\n    nation = nation on CustomerNation(customer, nation)\n"
        + "    customers = count()\n\n"
        + "model lineitem:\n    quantity = sum(l_quantity)\n\nexport model customer\n"
    )
    exported = near + "export model lineitem\n"
    path = 'from "near.pietto" import model '
    cases = [
        (
            "buyer.customers",
            exported,
            "PIE-S2102",
            "Unknown field: buyer.customers; customers is a member of model customer of near.pietto; "
            f"import that model in place of buyers: {path}customer as buyers",
        ),
        (
            "buyer.nation.n_name",
            exported,
            "PIE-S2102",
            "Unknown field: buyer.nation.n_name; nation is a member of model customer of near.pietto; "
            f"import that model in place of buyers: {path}customer as buyers",
        ),
        (
            "sum(lines.l_quantity)",
            exported,
            "PIE-S2906",
            "lines may reach many rows of lineitem for one row of orders: define the aggregate in "
            "model lineitem of near.pietto and read it as lines.NAME; import that model in place "
            f"of lineitem: {path}lineitem",
        ),
        (
            "any(l.l_quantity > 1 for l in lines)",
            exported,
            "PIE-S2908",
            "A member reads the rows of path lines in the model of its target: define the aggregate "
            "in model lineitem of near.pietto, over `for x in group`, and read it as lines.NAME; "
            f"import that model in place of lineitem: {path}lineitem",
        ),
        (
            "sum(l.l_quantity for l in orders.lines)",
            near,
            "PIE-S2908",
            "A member reads the rows of path lines in the model of its target: define the aggregate "
            "in model lineitem of near.pietto, over `for x in group`, and read it as lines.NAME; "
            "this module does not import that model",
        ),
        (
            "lines.quantity",
            near,
            "PIE-S2102",
            "Unknown field: lines.quantity; quantity is a member of model lineitem of near.pietto; "
            "this module does not import that model",
        ),
    ]
    for number, (read, model, code, message) in enumerate(cases):
        root = tmp_path / str(number)
        root.mkdir()
        files = {"base.pietto": BASE, "near.pietto": model}
        files["reader.pietto"] = imports + reader.format(read)
        [found] = _check(root, capsys, files)
        assert (found[0], found[4]) == (code, message)
    # As the messages say.
    followed = (
        'from "base.pietto" import source orders\n'
        'from "near.pietto" import model customer as buyers\n'
        'from "near.pietto" import model lineitem\n\n'
    )
    root = tmp_path / "followed"
    root.mkdir()
    text = reader.format("buyer.customers + lines.quantity")
    files = {
        "base.pietto": BASE,
        "near.pietto": exported,
        "reader.pietto": followed + text,
    }
    assert _check(root, capsys, files) == []


def test_a_call_of_an_imported_def_counts_as_written_out(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Its body reads the constants and calls the defs of its own module."""

    defs = (
        "LEAST: Int = 1\n\ndef inner(x: Int | None) -> Int | None: return max(x, LEAST)\n\n"
        "def outer(x: Int | None) -> Int | None: return inner(x)\n\nexport def outer\n"
    )
    members = "".join(f"    d{n} = grow(a.d{n - 1})\n" for n in range(1, 30))
    reader = (
        'from "base.pietto" import source orders\nfrom "defs.pietto" import def outer as grow\n\n'
        "def inner(x: Int) -> Int: return x\n\n"
        "model orders:\n    a = orders on a.o_orderkey == orders.o_custkey\n    d0 = o_custkey\n"
    )
    files = {
        "base.pietto": BASE,
        "defs.pietto": defs,
        "reader.pietto": reader + members,
    }
    [found] = _check(tmp_path, capsys, files)
    assert found[:3] == ("PIE-S2399", "reader.pietto", reader.count("\n") + 8)
    assert "member d8 of model orders has 1786 expression nodes" in found[4]


def test_a_collected_list_is_read_as_in_a_query(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = SCHEMA + (
        "query buyers:\n    let rows:\n        capture customer\n        from orders\n"
        "        where orders.o_custkey == customer.c_custkey\n"
        "        select o_orderkey, o_custkey\n        order by o_orderkey\n"
        "    from customer\n    select c_custkey, order_list = collect rows\n\n"
    )
    reads = [
        "len(buyers.order_list)",
        "sum(o.o_custkey for o in buyers.order_list if o.o_orderkey > 1)",
        "any(o.o_custkey > 1 for o in buyers.order_list)",
    ]
    query = "query q:\n    from buyers\n    select:\n"
    query += "".join(f"        x{n} = {read}\n" for n, read in enumerate(reads))
    model = "model buyers:\n"
    model += "".join(f"    x{n} = {read}\n" for n, read in enumerate(reads))
    model += "    most = max(x0)\n    all_orders = sum(x0)\n    y = x0 + 1\n"
    assert _check(tmp_path, capsys, {"a.pietto": text + query + "\n" + model}) == []


def test_a_refusal_names_the_member_and_no_query_of_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    models = "model orders:\n    odd = abs(o_orderkey + (-None))\n"
    [found] = _check(tmp_path, capsys, {"models.pietto": SCHEMA + models})
    assert found[0] == "PIE-S2908"
    assert found[4] == (
        "Member odd of model orders could not be analysed: PIE-S2333 "
        "Project relation semantic completion is unavailable: orders.odd"
    )


def test_a_read_of_a_member_that_is_none_says_so_at_the_read(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    models = "model orders:\n    nothing = None\n    none = count(nothing) + 1\n"
    [found] = _check(tmp_path, capsys, {"models.pietto": SCHEMA + models})
    lines = (SCHEMA + models).split("\n")
    assert found[0] == "PIE-S2333"
    assert lines[found[2] - 1][found[3] - 1 :] == "nothing) + 1"
    assert found[4].startswith("`orders.nothing` is None in every row and has no type")


def test_a_model_changes_no_project_sql(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    fields = {"c_custkey": "Int", "c_nationkey": "Int", "c_mktsegment": "Text"}
    document = contract("postgres", source("postgres", "a.pietto", "customer", fields))
    query = "query q:\n    from customer\n    select:\n        c_custkey\n\n"
    sql = []
    for models in ("", MODELS):
        root = write(
            tmp_path / str(len(sql)), {"a.pietto": SCHEMA + query + models}, document
        )
        code = main(
            [
                "emit-sql",
                "--project",
                str(root),
                "--module",
                "a.pietto",
                "--kind",
                "query",
            ]
            + ["--name", "q", "--dialect", "postgres"]
            + ["--emission-contract", "contract.json"]
        )
        out = capsys.readouterr()
        assert code == 0, out
        sql.append(json.loads(out.out)["sql"])
    assert sql[0] == sql[1] and "c_custkey" in sql[0]


def test_a_measure_that_adds_a_row_twice_is_refused(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    for number, measure in enumerate((*ADDS_TWICE, "count()")):
        root = tmp_path / str(number)
        root.mkdir()
        text = SCHEMA + STORED_JOIN + f"    x = {measure}\n"
        found = _check(root, capsys, {"a.pietto": text})
        assert [item[0] for item in found] == ["PIE-S2333"] * (measure != "count()")
        assert all("read it through a path" in item[4] for item in found)


def test_a_warning_stands_beside_an_aggregate_over_a_path(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A project gives its warnings only where its analysis has no error, a hidden one included."""

    text = SCHEMA + (
        "model lineitem:\n    order = orders on LineOrder(lineitem, order)\n"
        "    x = sum(order.o_custkey) / 2\n"
        "    y = sum(order.o_custkey + l_linenumber if l_orderkey > 3 else 0) / 2\n\n"
        "check numbered:\n    from lineitem\n    ensure l_linenumber / 2 > 0\n"
    )
    root = write(tmp_path / "project", {"a.pietto": text}, {})
    assert main(["check", "--project", str(root), "--format", "json"]) == 0
    found = [
        (item["code"], item["location"]["line"])
        for item in json.loads(capsys.readouterr().out)["diagnostics"]
    ]
    line = SCHEMA.count("\n")
    assert found == [
        ("PIE-S2106", line + 3),
        ("PIE-S2106", line + 4),
        ("PIE-S2106", line + 8),
    ]


def test_a_query_reads_the_relation_that_a_model_brings(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Its SQL and its lineage are those of the relation imported by name."""

    fields = {"c_custkey": "Int", "c_nationkey": "Int", "c_mktsegment": "Text"}
    entry = source("postgres", "base.pietto", "customer", fields)
    near = IMPORTS + "model customer:\n    n = count()\n\nexport model customer\n"
    found = []
    for item in ('from "near.pietto" import model', 'from "base.pietto" import source'):
        reader = (
            f"{item} customer as c\n\n"
            "query q:\n    from c\n    select:\n        c_custkey\n"
        )
        modules = {"base.pietto": BASE, "near.pietto": near, "reader.pietto": reader}
        root = write(tmp_path / str(len(found)), modules, contract("postgres", entry))
        command = ["--project", str(root), "--module", "reader.pietto"]
        command += ["--kind", "query", "--name", "q"]
        emit = ["--dialect", "postgres", "--emission-contract", "contract.json"]
        assert main(["emit-sql", *command, *emit]) == 0, capsys.readouterr()
        sql = json.loads(capsys.readouterr().out)["sql"]
        assert main(["explain", *command[:2], "--lineage"]) == 0, capsys.readouterr()
        found.append((sql, capsys.readouterr().out))
    assert found[0] == found[1]
    assert "customer" in found[0][0]


@pytest.mark.parametrize("packaged", [False, True])
@pytest.mark.parametrize(
    ("exported", "relation", "kind"),
    [
        ("model customer", "customer", "model"),
        ("model customer, source customer", "customer", "source"),
        ("model few", "few", "model"),
    ],
)
def test_an_unknown_relation_is_told_an_import_that_binds_it(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    exported: str,
    relation: str,
    kind: str,
    packaged: bool,
) -> None:
    """The export of a model brings its relation, which an import then names by the model."""
    near = (
        SHAPES
        + SOURCES
        + "table few:\n    from customer\n    select c_custkey, c_mktsegment\n\n"
        + "model customer:\n    n = count()\n\nmodel few:\n    n = count()\n\n"
        + f"export {exported}\n"
    )
    # Another module exports it again under a name of its own.
    again = (
        f'from "near.pietto" import {kind} {relation} as other\nexport {kind} other\n'
    )
    query = "query q:\n    from {}\n    select c_mktsegment\n"

    def found(name: str, reader: str) -> list[tuple[str, str, int, int, str]]:
        directory = tmp_path / name
        directory.mkdir()
        below = {"near.pietto": near, "again.pietto": again}
        files = {"reader.pietto": reader}
        if not packaged:
            return _check(directory, capsys, below | files)
        return _check_packages(
            directory,
            capsys,
            _package("packages/base", "base", below),
            _package(".", "root", files, ("packages/base",)),
        )

    for place, name in enumerate((relation, "other")):
        [(code, _, _, _, message)] = found(f"told{place}", query.format(name))
        assert code == "PIE-S2301"
        _, _, item = message.partition(": import it with ")
        assert item.endswith(f" import ({kind} {name})"), message
        assert found(f"bound{place}", f"{item}\n\n{query.format(name)}") == []


def test_a_re_export_chains(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    files = {
        "base.pietto": BASE,
        "model.pietto": MODEL,
        "all.pietto": 'from "model.pietto" import model orders as o\nexport model o\n',
        "reader.pietto": 'from "all.pietto" import model o\n' + _query("o"),
    }
    assert _check(tmp_path, capsys, files) == []


def test_a_re_export_leads_to_two_relations_of_one_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The module between names neither, and reads one of them by another model too."""
    counted = (
        'from "base.pietto" import source orders\n\nexport query counted\n\n'
        "query counted:\n    from orders\n    group by {0}\n    select {0}, n = count()\n"
    )
    model = (
        'from "base.pietto" import source customer, source nation\n'
        'from "one.pietto" import query counted\n'
        'from "two.pietto" import query counted as others\n\n'
        "export model customer, model nation\n\n"
        "model customer:\n    one = counted on one.o_custkey == c_custkey\n"
        "    two = others on two.o_orderkey == c_custkey\n\n"
        "model nation:\n    one = counted on one.o_custkey == n_nationkey\n"
    )
    files = {
        "base.pietto": BASE,
        "one.pietto": counted.format("o_custkey"),
        "two.pietto": counted.format("o_orderkey"),
        "model.pietto": model,
        "again.pietto": 'from "model.pietto" import model customer, model nation\n\n'
        "export model customer\n\nquery own:\n    from nation\n    select n = one.n\n",
        "reader.pietto": 'from "again.pietto" import model customer\n\n'
        "query q:\n    from customer\n    select a = one.n, b = two.n\n",
    }
    assert _check(tmp_path, capsys, files) == []


@pytest.mark.parametrize("name", REFUSED)
def test_a_module_refuses_what_a_file_refuses(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    marked, code, _ = REFUSED[name]
    models, expected = places(marked, SCHEMA.count("\n"))
    found = _check(tmp_path, capsys, {"a.pietto": SCHEMA + models})
    assert [(c, line, column) for c, _, line, column, _ in found] == [
        (code, *place) for place in expected
    ]


MODULE_REFUSED = {
    # A second relation of the name that the model brings.
    "collision": (
        'from "model.pietto" import model orders\n'
        'from "base.pietto" import source orders\n' + _query("orders"),
        "PIE-S2706",
        "import only the model if source orders is that relation",
    ),
    "a model beside another relation": (
        'from "model.pietto" import model orders as customer\n'
        'from "base.pietto" import source customer\n' + _query("customer"),
        "PIE-S2706",
        "if source customer is that relation, else import one of them as <name>",
    ),
    "a second model of an imported one": (
        'from "model.pietto" import model orders\nmodel orders:\n    n = count()\n',
        "PIE-S2706",
        "a relation has one model: define the members in model orders, which model.pietto exports",
    ),
    "wrong kind": (
        'from "model.pietto" import source orders\n' + _query("orders"),
        "PIE-S2705",
        "write model orders",
    ),
    "a header parameter": (
        "query late(since: Date):\n    from orders\n    where o_orderdate >= since\n"
        "    select:\n        o_orderkey\n"
        "model late:\n    n = count()\n",
        "PIE-S2901",
        "late",
    ),
}


@pytest.mark.parametrize("name", MODULE_REFUSED)
def test_a_module_level_refusal(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    reader, code, text = MODULE_REFUSED[name]
    if "import" not in reader:
        reader = 'from "base.pietto" import source orders\n' + reader
    files = {"base.pietto": BASE, "model.pietto": MODEL, "reader.pietto": reader}
    found = _check(tmp_path, capsys, files)
    assert {item[0] for item in found} == {code}, found
    assert all(item[1] == "reader.pietto" for item in found)
    assert text in found[0][4]


def test_one_relation_has_one_model_in_a_project(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    second = (
        'from "base.pietto" import source orders\n\nmodel orders:\n    m = count()\n'
    )
    files = {"base.pietto": BASE, "model.pietto": MODEL, "second.pietto": second}
    found = _check(tmp_path, capsys, files)
    line = MODEL.split("\n").index("model orders:") + 1
    assert [item[:4] for item in found] == [
        ("PIE-S2902", "model.pietto", line, 7),
        ("PIE-S2902", "second.pietto", 3, 7),
    ]
    assert f"model.pietto:{line}" in found[0][4] and "second.pietto:3" in found[0][4]


def test_a_package_exports_its_models(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    base = _package(
        "packages/base", "base", {"base.pietto": BASE, "model.pietto": MODEL}
    )
    root = _package(
        ".",
        "root",
        {
            "main.pietto": 'from "package:example/base/model.pietto" import model orders\n'
            + _query("orders")
        },
        ("packages/base",),
    )
    assert _check_packages(tmp_path, capsys, base, root) == []


def test_a_member_of_a_model_of_a_package_is_told_its_import(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    model = IMPORTS + "model lineitem:\n    n = count()\n\nexport model lineitem\n"
    base = _package(
        "packages/base", "base", {"base.pietto": BASE, "model.pietto": model}
    )
    main = (
        'from "package:example/base/base.pietto" import source orders, source lineitem\n\n'
        "model orders:\n    lines = lineitem on lines.l_orderkey == o_orderkey\n    x = lines.n\n"
    )
    root = _package(".", "root", {"main.pietto": main}, ("packages/base",))
    [(code, _, _, _, message)] = _check_packages(tmp_path, capsys, base, root)
    assert code == "PIE-S2102"
    assert message.endswith(
        "import that model in place of lineitem: "
        'from "package:example/base/model.pietto" import model lineitem'
    )


@pytest.mark.parametrize("packaged", [False, True])
def test_a_path_exports_no_relation_to_a_written_import(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], packaged: bool
) -> None:
    """A query that reads a path needs no import of the path's relation. For every item that a
    module writes, that relation is as private as without the query."""
    base = (
        SHAPES
        + SOURCES
        + "table few:\n    from customer\n    where c_custkey < 3\n    select c_custkey, c_mktsegment\n\n"
        + "model orders:\n    buyer = customer on buyer.c_custkey == o_custkey\n"
        + "    fewer = few on fewer.c_custkey == o_custkey\n    n = count()\n\n"
        + "export model orders\nexport source nation\n"
    )
    middle = (
        'from "base.pietto" import source nation\n\nshape Row:\n    id: Int\n    row_key = unique(id)\n\n'
        'source rows: Row = postgres.table("rows")\n\n'
        "model rows:\n    home = nation on home.n_nationkey == id\n\nexport model rows\n"
    )
    module = '"package:example/base/{}.pietto"' if packaged else '"{}.pietto"'
    path = (
        f"from {module.format('base')} import model orders\n"
        f"from {module.format('middle')} import model rows\n\n"
        "query by_path:\n    from orders\n"
        "    select a = orders.buyer.c_mktsegment, b = orders.fewer.c_mktsegment\n\n"
        "query by_other:\n    from rows\n    select rows.home.n_name\n"
    )
    read = "from {} import {}\n\nquery reader:\n    from {}\n    select {}\n"

    def found(name: str, files: dict[str, str]) -> list[tuple[str, str, int, int, str]]:
        directory = tmp_path / name
        directory.mkdir()
        below = {"base.pietto": base, "middle.pietto": middle}
        if not packaged:
            return _check(directory, capsys, below | files)
        return _check_packages(
            directory,
            capsys,
            _package("packages/base", "base", below),
            _package(".", "root", files, ("packages/base",)),
        )

    assert found("path", {"path.pietto": path}) == []
    refused = [
        ("base", "source customer", "customer", "c_mktsegment"),
        ("base", "source customer as mine", "mine", "c_mktsegment"),
        ("base", "table few", "few", "c_mktsegment"),
        # The wrong kind, and names that are near to the private one.
        ("base", "table customer", "customer", "c_mktsegment"),
        ("base", "source custome", "custome", "c_mktsegment"),
        # A module that imports a relation does not export it either.
        ("middle", "source nation", "nation", "n_name"),
    ]
    for place, (target, item, relation, field) in enumerate(refused):
        reader = {
            "reader.pietto": read.format(module.format(target), item, relation, field)
        }
        alone = found(f"alone{place}", reader)
        assert [item[:3] for item in alone] == [("PIE-S2705", "reader.pietto", 1)]
        assert "private" in alone[0][4] or item in ("table customer", "source custome")
        assert found(f"beside{place}", {"path.pietto": path, **reader}) == alone, item
    # An unknown name is told that the relation is private, not that it is exported.
    unknown = {
        "reader.pietto": "query reader:\n    from customer\n    select c_mktsegment\n"
    }
    alone = found("alone", unknown)
    assert [item[0] for item in alone] == ["PIE-S2301"]
    assert "declared but not exported" in alone[0][4]
    assert found("beside", {"path.pietto": path, **unknown}) == alone
    exported = read.format(module.format("base"), "source nation", "nation", "n_name")
    assert found("exported", {"path.pietto": path, "reader.pietto": exported}) == []


def test_a_schema_1_project_has_no_models(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    from _pietto_project_check import _diagnostics

    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (root / "a.pietto").write_text(
        SHAPES + SOURCES + RELATIONSHIPS + "model orders:\n    n = count()\n"
    )
    found = _diagnostics(root, capsys)
    assert [item[0] for item in found] == ["PIE-S2901"]
    assert "schema_version = 2" in found[0][4]
