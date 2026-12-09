"""A package-root project compiled as one module set (PC.02 in
docs/decisions.md; docs/project-package.md, "Compiling a package-root
project"): the README quick start split into a model package and a root
package checks and emits through the CLI and the Python compile API on
every dialect; M1, a package tree equals its schema-2 twin after the
normalizer; M3, a dependency checks as its own island; M4, two runs and any
manifest asset order compile alike.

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

import _pietto_project_package_compilation as packages
from pietto.compiler import compile_all_sql, compile_sql


@pytest.mark.parametrize("dialect", packages.DIALECTS)
def test_the_readme_split_checks_and_emits_through_the_cli_and_compile_sql(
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
            assert {
                item["owner"]["name"]: item["document"]["status"]
                for item in json.loads(out)["items"]
            } == {
                name: "BLOCKED" if name in packages.BLOCKED[dialect] else "VERIFIED"
                for _, name in packages.owners(tree)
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


# Postgres and MySQL emit all three; DuckDB and SQLite block a query that
# reads a table or a query.
@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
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
        assert (code, err, json.loads(out)["status"]) == (0, "", "VERIFIED"), name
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
