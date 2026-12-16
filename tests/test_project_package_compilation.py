"""A package-root project compiled as one module set (PC.02 in
docs/decisions.md; docs/project-package.md, "Compiling a package-root
project"): the shop example split into a model package and a root
package checks and emits through the CLI and the Python compile API on
every dialect; M1, a package tree equals its schema-2 twin after the
normalizer; M3, a dependency checks as its own island; M4, two runs and any
manifest asset order compile alike; Phase85's J2, a dependency that two
packages declare is one package that every reader reads, alike after a
relocation or a swap of the root's entries, and a stale pin of it is refused
naming its declarer.

The negative cases of package compilation live with their owners: the front
half and the CLI contract in the check owner, cross-package semantics in the
import owners, emission and ``compile_query`` in the emission owners.
"""

from __future__ import annotations

from dataclasses import replace
import json
from pathlib import Path
import tomllib

import pytest

from _pietto_project_package import _TreePackage, _write_package_tree
import _pietto_project_package_compilation as packages
from pietto import execution
from pietto.compiler import compile_all_sql, compile_sql


@pytest.mark.parametrize("dialect", packages.DIALECTS)
def test_the_shop_packages_checks_and_emits_through_the_cli_and_compile_sql(
    tmp_path: Path, dialect: str
) -> None:
    root = packages.write(tmp_path, packages.tree(dialect), packages.contract(dialect))

    code, out, err = packages.check(root)
    document = json.loads(out)
    assert (code, err, document["ok"]) == (0, "", True)
    assert (document["diagnostics"], document["cli_errors"]) == ([], [])
    assert document["inputs"] == [
        {"path": k, "kind": "source", "status": "parsed"} for k in packages.WITNESS_KEYS
    ]

    code, out, err = packages.emit(root, dialect, "--all")
    batch = json.loads(out)
    statuses = tuple(item["document"]["status"] for item in batch["items"])
    assert statuses == packages.EMITTED[dialect]
    assert (code, err) == (0 if set(statuses) == {"VERIFIED"} else 1, "")
    assert [item["owner"] for item in batch["items"]] == [
        {"kind": "query", "module": "queries.pietto", "name": name}
        for name in packages.OWNERS
    ]
    assert all(
        item["document"]["sql"]
        for item in batch["items"]
        if item["document"]["status"] == "VERIFIED"
    )
    emission = compile_all_sql(
        root, dialect=dialect, emission_contract=packages.CONTRACT
    )
    assert (emission.status, emission.document) == (batch["status"], out.encode())

    for item in batch["items"]:
        owner = item["owner"]
        code, out, err = packages.emit(
            root,
            dialect,
            "--module",
            owner["module"],
            "--kind",
            "query",
            "--name",
            owner["name"],
        )
        verified = item["document"]["status"] == "VERIFIED"
        assert (code, err, json.loads(out)) == (
            0 if verified else 1,
            "",
            item["document"],
        )
        emission = compile_sql(
            root,
            module=owner["module"],
            kind="query",
            name=owner["name"],
            dialect=dialect,
            emission_contract=packages.CONTRACT,
        )
        assert (emission.status, emission.document) == (
            item["document"]["status"],
            out.encode(),
        )


def test_a_root_away_from_dot_emits_its_package_relative_import(
    tmp_path: Path,
) -> None:
    tree, dialect, document = packages.CASES["pkg-mount-mysql"]
    code, out, err = packages.emit(
        packages.write(tmp_path, tree, document), dialect, "--all"
    )

    (item,) = json.loads(out)["items"]
    assert (code, err, item["document"]["status"]) == (0, "", "VERIFIED")
    assert "SIGNED) END, 0)" in item["document"]["sql"]


@pytest.mark.parametrize("case", sorted(packages.CASES))
def test_m1_a_package_tree_equals_its_schema_2_twin(tmp_path: Path, case: str) -> None:
    tree, dialect, document = packages.CASES[case]
    package_root = packages.write(tmp_path / "package", tree, document)
    twin_root = packages.write_twin(tmp_path / "twin", tree, document)

    code, out, err = packages.check(package_root)
    twin_code, twin_out, twin_err = packages.check(twin_root)
    assert (code, err) == (twin_code, twin_err)
    assert packages.normalized(out, tree) == packages.canonical(twin_out)
    checked = code == 0
    # --all, and each root owner's own document.
    for selectors in (
        ("--all",),
        *(
            ("--module", module, "--kind", "query", "--name", name)
            for module, name in packages.owners(tree)
        ),
    ):
        code, out, err = packages.emit(package_root, dialect, *selectors)
        twin_code, twin_out, twin_err = packages.emit(twin_root, dialect, *selectors)
        assert (code, err) == (twin_code, twin_err), selectors
        assert packages.normalized(out, tree) == packages.canonical(twin_out), selectors
        if checked and selectors == ("--all",):
            # Else a contract that misses the tree's mounts leaves M1
            # comparing two refusals.
            documents = {
                item["owner"]["name"]: item["document"]
                for item in json.loads(out)["items"]
            }
            assert {name: doc["status"] for name, doc in documents.items()} == {
                name: "BLOCKED" if name in packages.BLOCKED[dialect] else "VERIFIED"
                for _, name in packages.owners(tree)
            }
            if dialect == "duckdb" and "customers_to_invite" in documents:
                sql = documents["customers_to_invite"]["sql"]
                assert '"c2" IS NOT NULL' in sql
                assert "NOT EXISTS" in sql and '"u0"."c4" = "r"."c0"' in sql
            if dialect in ("duckdb", "sqlite") and "big_ids" in documents:
                query = documents["big_ids"]
                (column,) = query["columns"]
                assert (column["label"], column["correspondence"]["field"]) == ("id", 0)
                if dialect == "duckdb":
                    assert '"c2" >= CAST(100 AS BIGINT)' in query["sql"]
                else:
                    expected = (
                        "SELECT `s0`.`id` AS `id` FROM `main`.`orders` AS `s0`"
                        " WHERE `s0`.`amount` >= 100"
                    )
                    assert query["sql"] == documents["big"]["sql"] == expected
                    assert column["correspondence"]["source"] == {
                        "kind": "source",
                        "module": "model/shop.pietto",
                        "name": "orders",
                    }


def test_a_hint_spells_the_dependencys_module_as_the_root_writes_it(
    tmp_path: Path,
) -> None:
    # M1's normalizer maps every spelling to its K, so it cannot see this.
    tree, _, document = packages.CASES["hint-postgres"]
    _, out, _ = packages.check(packages.write(tmp_path, tree, document))

    target = "package:example/model/shop.pietto"
    hint = (
        f"orders is a source exported by {target}: import it with "
        f'from "{target}" import (source orders)'
    )
    assert [
        (item["code"], item["message"], item["suggestion"])
        for item in json.loads(out)["diagnostics"]
    ] == [("PIE-S2301", f"Unknown relation: orders; {hint}", hint)]


_SHOP_OWNERS = packages.SHOP.replace(
    "    relationship PlacedBy,\n)",
    "    relationship PlacedBy,\n    table big,\n    query small,\n)",
) + (
    "\ntable big:\n    from orders\n    where amount >= 100\n    select:\n"
    "        id\n        customer_id\n"
    "\nquery small:\n    from orders\n    where amount < 100\n    select:\n        id\n"
)
_READS = """from "package:example/model/shop.pietto" import (
    source customers,
    table big,
    query small,
)

query from_big:
    from big
    select:
        id

query from_small:
    from small
    select:
        id

query big_customers:
    from big
    inner join customers on big.customer_id == customers.id
    select:
        order_id = big.id
        name = customers.name
"""


@pytest.mark.parametrize("dialect", packages.DIALECTS)
def test_m1_each_root_owner_reading_a_dependencys_table_and_query_equals_its_twins(
    tmp_path: Path, dialect: str
) -> None:
    # Outside the corpus: the twin's --all also selects the dependency's
    # table and query, so M1 compares each root owner's own document.
    tree = packages.tree(dialect, shop=_SHOP_OWNERS, queries=_READS)
    document = packages.contract(dialect)
    package_root = packages.write(tmp_path / "package", tree, document)
    twin_root = packages.write_twin(tmp_path / "twin", tree, document)

    assert [name for _, name in packages.owners(tree)] == [
        "from_big",
        "from_small",
        "big_customers",
    ]
    for module, name in packages.owners(tree):
        selectors = ("--module", module, "--kind", "query", "--name", name)
        code, out, err = packages.emit(package_root, dialect, *selectors)
        twin_code, twin_out, twin_err = packages.emit(twin_root, dialect, *selectors)
        result = json.loads(out)
        if dialect == "sqlite" and name == "big_customers":
            # SQLite can inline a chain of projections, but not a JOIN of it.
            assert (code, err, result["status"]) == (1, "", "BLOCKED")
            assert [b["subject"]["detail"] for b in result["blockers"]] == [
                "sqlite_relation_shape_not_admitted",
                "sqlite_join_not_admitted",
            ]
        else:
            assert (code, err, result["status"]) == (0, "", "VERIFIED"), name
        assert (twin_code, twin_err) == (code, err), name
        assert packages.normalized(out, tree) == packages.canonical(twin_out), name


@pytest.mark.parametrize("case", sorted(packages.CASES))
def test_m3_a_dependency_checks_as_its_own_island(tmp_path: Path, case: str) -> None:
    tree, _, document = packages.CASES[case]
    dependency = tree[0]
    assert dependency.dependencies == ()
    _, out, _ = packages.check(packages.write(tmp_path / "package", tree, document))
    _, island, _ = packages.check(
        packages.write_island(tmp_path / "island", dependency)
    )

    document = json.loads(island)
    assert packages.islanded(out, dependency) == {
        "inputs": document["inputs"],
        "diagnostics": document["diagnostics"],
    }


@pytest.mark.parametrize("case", sorted(packages.CASES))
def test_m4_two_runs_and_any_manifest_asset_order_compile_alike(
    tmp_path: Path, case: str
) -> None:
    tree, dialect, document = packages.CASES[case]
    reordered = tuple(replace(package, assets=package.assets[::-1]) for package in tree)
    assert reordered != tree

    def runs(root: Path) -> tuple[tuple[int, str, str], ...]:
        return (packages.check(root), packages.emit(root, dialect, "--all"))

    first = packages.write(tmp_path / "first", tree, document)
    second = packages.write(tmp_path / "second", reordered, document)
    result = runs(first)
    assert json.loads(result[0][1])["inputs"], "the tree was refused before its modules"
    assert result == runs(first) == runs(second)
    assert (first / "pietto.toml").read_bytes() != (second / "pietto.toml").read_bytes()
    for package in tree:
        if len(package.assets) > 1:
            first_order, second_order = (
                [
                    asset["path"]
                    for asset in tomllib.loads(
                        (root / package.path / "pietto-package.toml").read_text()
                    )["assets"]
                ]
                for root in (first, second)
            )
            assert first_order != second_order, package.path


# Phase85 (J2): the package page's tree with a queries package that declares
# the model too, so the root at "." and deps/queries share it; the root reads
# the model's sources and one of the queries package's queries.
_IMPORTS = """from "package:example/model/shop.pietto" import (
    source customers,
    source orders,
    relationship PlacedBy,
)
"""
_ORDERS = (
    _IMPORTS
    + """
# Each order with its customer's name.
query order_customers:
    from orders
    inner join customers on orders.customer_id == customers.id
    select:
        order_id = orders.id
        name = customers.name
        amount = orders.amount

export (
    query order_customers,
)
"""
)
_REPORT = (
    _IMPORTS
    + """from "package:example/queries/queries.pietto" import (
    query order_customers,
)

# Customers we can email who have not ordered yet.
query customers_to_invite:
    from customers
    where:
        email is not None
        not any(PlacedBy(order, customers) for order in orders)
    select:
        id
        name
        email

# The names on the orders that the queries package selects.
query order_names:
    from order_customers
    select:
        name
"""
)
_QUERIES = "deps/queries"


def _shared(*, swapped: bool = False) -> tuple[_TreePackage, ...]:
    """The model, the queries package that declares it, and the root that
    declares both, in that order or, ``swapped``, the other."""
    model, root = packages.tree("postgres")
    declared = (packages.MODEL, _QUERIES)
    return (
        model,
        _TreePackage(
            _QUERIES,
            "queries",
            (("queries.pietto", _ORDERS.encode()),),
            (packages.MODEL,),
        ),
        replace(
            root,
            assets=(("report.pietto", _REPORT.encode()),),
            dependencies=declared[::-1] if swapped else declared,
        ),
    )


def _read(root: Path) -> list[tuple[int, str, str]]:
    """What check, emit-sql (--all and each root owner), fmt --check and the
    relation columns of explain make of the shared tree at ``root``."""
    owners = packages.owners(_shared())
    return [
        packages.check(root),
        packages.emit(root, "postgres", "--all"),
        *(
            packages.emit(
                root, "postgres", "--module", m, "--kind", "query", "--name", n
            )
            for m, n in owners
        ),
        packages.run(["fmt", "--project", str(root), "--check"]),
        packages.run(["explain", "--project", str(root), "--format", "json"]),
    ]


def test_a_dependency_two_packages_declare_is_one_package_that_every_reader_reads(
    tmp_path: Path,
) -> None:
    tree, document = _shared(), packages.contract("postgres")
    root = packages.write(tmp_path / "package", tree, document)
    twin = packages.write_twin(tmp_path / "twin", tree, document)

    checked, _, *owned, formatted, explained = _read(root)
    code, out, err = checked
    assert (code, err, json.loads(out)["cli_errors"]) == (0, "", [])
    assert [item["path"] for item in json.loads(out)["inputs"]] == [
        "deps/model/shop.pietto",
        "deps/model/types.pietto",
        _QUERIES + "/queries.pietto",
        "report.pietto",
    ]
    # Each root owner's document equals its schema-2 twin's (M1; the twin's
    # --all also selects the queries package's query), and compile_query
    # compiles its SQL.
    for (module, name), (code, out, err) in zip(packages.owners(tree), owned):
        selectors = ("--module", module, "--kind", "query", "--name", name)
        twin_code, twin_out, twin_err = packages.emit(twin, "postgres", *selectors)
        assert (code, err, json.loads(out)["status"]) == (0, "", "VERIFIED"), name
        assert (twin_code, twin_err) == (code, err), name
        assert packages.normalized(out, tree) == packages.canonical(twin_out), name
        query = execution.compile_query(
            root,
            module=module,
            kind="query",
            name=name,
            dialect="postgres",
            emission_contract=packages.CONTRACT,
        )
        assert query.emission is not None, name
        assert json.loads(query.emission)["sql"] == json.loads(out)["sql"], name
    assert formatted == (0, "", "")
    code, out, err = explained
    assert (code, err) == (0, "")
    assert [(r["module"], r["name"]) for r in json.loads(out)["relations"]] == [
        ("report.pietto", "customers_to_invite"),
        ("report.pietto", "order_names"),
    ]


def test_a_shared_tree_reads_alike_after_a_relocation_or_a_swap(
    tmp_path: Path,
) -> None:
    document = packages.contract("postgres")
    first = packages.write(tmp_path / "first", _shared(), document)
    moved = packages.write(tmp_path / "x y" / "deeper", _shared(), document)
    swapped = packages.write(tmp_path / "swapped", _shared(swapped=True), document)
    manifests = [
        (root / "pietto-package.toml").read_bytes() for root in (first, swapped)
    ]

    read = _read(first)
    assert manifests[0] != manifests[1]
    assert read == _read(moved) == _read(swapped)
    assert read[0][0] == 0


_EX = "namespace='example', name="


def _entry(declaring: str, position: int, path: str, resolved: str) -> str:
    return (
        f"{_EX}'{declaring}', version='1.0.0' --dependency[{position}] path='{path}'"
        f" resolved='{resolved}'--> {_EX}'model', version='1.0.0'"
    )


@pytest.mark.parametrize("swapped", [False, True], ids=["model-first", "queries-first"])
@pytest.mark.parametrize("stale", [".", _QUERIES], ids=["root", "queries"])
def test_a_stale_pin_of_a_shared_dependency_is_refused_naming_its_declarer(
    tmp_path: Path, stale: str, swapped: bool
) -> None:
    # Whichever entry the walk reaches first decides the refusal's kind: the
    # stale one fails its own load, a fresh one leaves the stale one a conflict.
    _write_package_tree(
        tmp_path, *_shared(swapped=swapped), stale=(stale, packages.MODEL)
    )
    root_entry = _entry("shop", int(swapped), "deps/model", "deps/model")
    queries_entry = _entry("queries", 0, "../model", "deps/model")
    loaded_first = (stale == ".") != swapped
    if loaded_first:
        declarer = "shop" if stale == "." else "queries"
        expected = (
            "project_resource",
            "In dependency package example/model@1.0.0: Package content digest does"
            " not match the sha256 pinned by [[dependencies]] in"
            f" example/{declarer}@1.0.0.",
            "deps/model/pietto-package.toml",
        )
    else:
        occurrences = (
            (queries_entry, root_entry) if stale == "." else (root_entry, queries_entry)
        )
        expected = (
            "project_path",
            "Dependency conflict (incompatible content digest pins):"
            f" {' | '.join(occurrences)}. No package winner was selected.",
            "pietto-package.toml"
            if stale == "."
            else f"{_QUERIES}/pietto-package.toml",
        )

    code, out, err = packages.check(tmp_path)
    document = json.loads(out)
    assert (code, err, document["inputs"]) == (2, "", [])
    assert [
        (error["kind"], error["message"], error["path"])
        for error in document["cli_errors"]
    ] == [expected]
