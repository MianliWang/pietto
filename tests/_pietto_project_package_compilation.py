"""Package compilation's assurance (PC.02 in docs/decisions.md): the shop
example split into a model package and a root package with the queries,
its emission contract on each dialect, the corpus of package trees that M1,
M3 and M4 run over, and those laws' normalizers.

A tree is a tuple of `_TreePackage`s, each after its dependencies, the root
last (`_pietto_project_package._write_package_tree`). The resolver here is
the test's own reading of an authored target T (PC.02 (1)), never the
product's: an asset of the importer's package, or ``package:NS/NAME/R`` with
R an asset of a direct dependency. M1's domain is the trees in which every T
resolves, no spelling of one module is another module's compilation key K,
and the corpus declares tables and queries only in the root package, so
``--all`` selects the same owners in a package tree and in its twin.
"""

from __future__ import annotations

import contextlib
import copy
from dataclasses import replace
import hashlib
import io
import json
from pathlib import Path
import posixpath
import re
from typing import Any, cast
from unittest import mock

from _pietto_project_package import _TreePackage, _write_package_tree
import _pietto_harness_generated_forms as forms
import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission_worlds as emission_worlds
import _pietto_sql_sqlite as sqlite
from pietto import cli

DIALECTS = ("postgres", "mysql", "duckdb", "sqlite")
CONTRACT = "contract.json"
MODEL = "deps/model"
_IMPORT = re.compile(r'^from "([^"]*)" import', re.MULTILINE)

# The shop example split in two packages: the model package at
# deps/model declares the shapes in one module and the sources and the
# relationship in another; the root at "." imports them across its package
# edge, runs two reporting queries and adds a JOIN that every dialect
# emits.
_SOURCE = {
    "postgres": 'postgres.table("shop.{}")',
    "mysql": 'mysql.table("shop.{}")',
    "duckdb": 'duckdb.arrow("{}")',
    "sqlite": 'sqlite.table("{}")',
}
_FIELDS = {
    "customers": (
        ("id", "Int", False),
        ("name", "Text", False),
        ("email", "Text", True),
    ),
    "orders": (
        ("id", "Int", False),
        ("customer_id", "Int", False),
        ("amount", "Int", False),
    ),
}
TYPES = """shape Customer:
    id: Int
    name: Text
    email: Text | None
    customer_key = unique(id)

shape Order:
    id: Int
    customer_id: Int
    amount: Int

export (
    shape Customer,
    shape Order,
)
"""
SHOP = """from "types.pietto" import (
    shape Customer,
    shape Order,
)

source customers: Customer = {customers}

source orders: Order = {orders}

relationship PlacedBy(order: Order, customer: Customer):
    order.customer_id == customer.id

export (
    source customers,
    source orders,
    relationship PlacedBy,
)
"""
QUERIES = """from "package:example/model/shop.pietto" import (
    source customers,
    source orders,
    relationship PlacedBy,
)

# Every customer, with the number and total amount of their orders.
query customer_totals:
    from customers
    let order = orders
    left join order on PlacedBy(order, customers)
    group by customers.id, customers.name
    select:
        customer_id = customers.id
        name = customers.name
        order_count = count(order.id)
        total_amount = sum(order.amount)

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

# Each order with its customer's name, a JOIN that every dialect emits.
query order_customers:
    from orders
    inner join customers on orders.customer_id == customers.id
    select:
        order_id = orders.id
        name = customers.name
        amount = orders.amount
"""
WITNESS_KEYS = ("deps/model/shop.pietto", "deps/model/types.pietto", "queries.pietto")
# The corpus queries each dialect blocks at its own limit, as the same query
# is blocked in a schema-2 project (M1 compares the bytes): MySQL's project
# sum(Int) forms, SQLite's sum of a mixed-sign Int over JOIN rows and JOINs of
# projected relations; on every dialect a query of a source with an enum field, which has
# no project SQL representation (PIE-B1003); and beyond PostgreSQL the
# nested case's Collect read and its Unnest (PIE-B1003). A tree that checks
# emits every other root owner VERIFIED.
BLOCKED = {
    "postgres": ("gold_badges",),
    "mysql": ("customer_totals", "gold_badges", "order_lists", "listed_orders"),
    "duckdb": ("gold_badges", "order_lists", "listed_orders"),
    "sqlite": (
        "customer_totals",
        "gold_badges",
        "order_lists",
        "listed_orders",
    ),
}
OWNERS = ("customer_totals", "customers_to_invite", "order_customers")
# What each dialect emits of the witness.
EMITTED = {
    dialect: tuple("BLOCKED" if name in blocked else "VERIFIED" for name in OWNERS)
    for dialect, blocked in BLOCKED.items()
}


def tree(
    dialect: str = "postgres",
    *,
    shop: str = SHOP,
    queries: str = QUERIES,
    extra: tuple[tuple[str, bytes], ...] = (),
) -> tuple[_TreePackage, ...]:
    """The README split with ``dialect``'s sources, edited by a corpus case."""
    sources = {name: _SOURCE[dialect].format(name) for name in _FIELDS}
    return (
        _TreePackage(
            MODEL,
            "model",
            assets=(
                ("types.pietto", TYPES.encode()),
                ("shop.pietto", shop.format(**sources).encode()),
                *extra,
            ),
        ),
        _TreePackage(
            ".",
            "shop",
            assets=(("queries.pietto", queries.encode()),),
            dependencies=(MODEL,),
        ),
    )


_IMPORTS = QUERIES[: QUERIES.index("\n)\n") + 3]
_DEF = "\ndef large(amount: Int) -> Bool:\n    return amount >= 100\n"
_SHOP_DEF = (
    SHOP.replace(
        "    relationship PlacedBy,\n)", "    relationship PlacedBy,\n    def large,\n)"
    )
    + _DEF
)
_QUERIES_DEF = QUERIES.replace(
    "    relationship PlacedBy,\n)", "    relationship PlacedBy,\n    def large,\n)", 1
) + (
    "\nquery big_orders:\n    from orders\n    where large(amount)\n    select:\n        id\n        amount\n"
)
_BASE = """from "package:example/model/shop.pietto" import (
    source orders,
    def large,
)

query big:
    from orders
    where large(amount)
    select:
        id

export (
    query big,
)
"""
_TOP = """from "base.pietto" import (
    query big,
)

query big_ids:
    from big
    select:
        id
"""


def _mounted(dialect: str) -> tuple[_TreePackage, ...]:
    """The root mounted at ``app`` with two modules, one importing the other
    by its package-relative path, and the dependency mounted at ``model``."""
    model, root = tree(dialect, shop=_SHOP_DEF)
    return (
        replace(model, path="model"),
        replace(
            root,
            path="app",
            assets=(("top.pietto", _TOP.encode()), ("base.pietto", _BASE.encode())),
            dependencies=("model",),
        ),
    )


_MID = """from "package:example/model/shop.pietto" import (
    source customers,
    source orders,
    relationship PlacedBy,
)

export (
    source customers,
    source orders,
    relationship PlacedBy,
)
"""


def _reexported(dialect: str) -> tuple[_TreePackage, ...]:
    """The root imports the model's sources and relationship from a middle
    package at ``deps/mid`` that re-exports them across its own package edge;
    the contract still names the declaring module."""
    model, root = tree(dialect)
    queries = QUERIES.replace(
        "package:example/model/shop.pietto", "package:example/mid/m.pietto"
    )
    return (
        model,
        _TreePackage("deps/mid", "mid", (("m.pietto", _MID.encode()),), (MODEL,)),
        replace(
            root,
            assets=(("queries.pietto", queries.encode()),),
            dependencies=("deps/mid",),
        ),
    )


# The root's own def and a relationship over the dependency's shapes, in a
# JOIN that the root emits.
_SHAPES = """
from "package:example/model/types.pietto" import (
    shape Customer,
    shape Order,
)

def large(amount: Int) -> Bool:
    return amount >= 100

relationship Owns(order: Order, customer: Customer):
    order.customer_id == customer.id

query big_owned:
    from orders
    let owner = customers
    inner join owner on Owns(orders, owner)
    where large(orders.amount)
    select:
        order_id = orders.id
        name = owner.name
"""
_NESTED = """
query order_lists:
    let placed:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select id, amount
        order by id
    from customers
    select id, placed_orders = collect placed

query listed_orders:
    from order_lists
    let o = unnest(order_lists.placed_orders)
    cross join o
    select:
        customer_id = order_lists.id
        order_id = o.id
        amount = o.amount
"""


# Each dialect-neutral case of the corpus, a tree with the given dialect's sources.
_NEUTRAL = {
    "witness": tree,
    # A def of the dependency, inlined at its call in the root.
    "def": lambda dialect: tree(dialect, shop=_SHOP_DEF, queries=_QUERIES_DEF),
    # The same def with a body the check refuses, once, at the def in the
    # dependency's module.
    "def-error": lambda dialect: tree(
        dialect,
        shop=_SHOP_DEF.replace("amount >= 100", 'amount >= "100"'),
        queries=_QUERIES_DEF,
    ),
    # A one-line import whose last item the dependency does not export: the
    # error sits after the target on the target's line.
    "item": lambda dialect: tree(
        dialect,
        queries=QUERIES.replace(
            _IMPORTS,
            'from "package:example/model/shop.pietto" import source customers, '
            "source orders, relationship PlacedBy, query nothing\n",
        ),
    ),
    # A relation the root reads without importing it: the hint spells the
    # dependency's module as the root writes it, which M1's normalizer maps
    # to K (the raw text is the hint test's).
    "hint": lambda dialect: tree(
        dialect, queries=QUERIES.replace("    source orders,\n", "", 1)
    ),
    # A dependency module that nothing imports is still checked.
    "orphan": lambda dialect: tree(
        dialect, extra=(("extra.pietto", b"shape Broken:\n    id: Nope\n"),)
    ),
    "mount": _mounted,
    # Integration (78-11): a source and a relationship re-exported by a
    # middle package; the dependency's shapes in the root's relationship.
    "reexport": _reexported,
    "shapes": lambda dialect: tree(dialect, queries=QUERIES + _SHAPES),
    # Each customer's orders collected across the package edge, and the
    # Unnest of that collection.
    "nested": lambda dialect: tree(dialect, queries=QUERIES + _NESTED),
}


# Integration (78-11): the dependency's type alias and enum, imported by
# the root to type the fields of the root's own sources, which its queries
# read. The alias's query emits; the enum's is BLOCKED (see BLOCKED).
_KINDS = """type Amount = Int

enum Tier: gold, silver

export (
    type Amount,
    enum Tier,
)
"""
_KIND_FIELDS = {
    "members": (("id", "Int", False), ("spent", "Int", False)),
    # No representation names an enum: emission refuses its logical type first.
    "badges": (("id", "Int", False), ("tier", "Text", False)),
}
_KIND_QUERIES = """
from "package:example/model/kinds.pietto" import (
    type Amount,
    enum Tier,
)

shape Member:
    id: Int
    spent: Amount

shape Badge:
    id: Int
    tier: Tier

source members: Member = {members}

source badges: Badge = {badges}

query big_spenders:
    from members
    where spent >= 100
    select:
        id
        spent

query gold_badges:
    from badges
    where tier == "gold"
    select:
        id
"""


def _kinds(dialect: str) -> tuple[_TreePackage, ...]:
    sources = {name: _SOURCE[dialect].format(name) for name in _KIND_FIELDS}
    return tree(
        dialect,
        queries=QUERIES + _KIND_QUERIES.format(**sources),
        extra=(("kinds.pietto", _KINDS.encode()),),
    )


def key(package: _TreePackage, asset: str) -> str:
    """The compilation key K of ``asset`` in ``package``."""
    return asset if package.path == "." else posixpath.join(package.path, asset)


def spellings(
    packages: tuple[_TreePackage, ...], importer: _TreePackage
) -> dict[str, str]:
    """Every target that ``importer``'s modules can write, mapped to its K:
    its own assets, and ``package:NS/NAME/R`` over its direct edges."""
    by_path = {package.path: package for package in packages}
    table = {asset: key(importer, asset) for asset, _ in importer.assets}
    for path in dict.fromkeys(importer.dependencies):
        dependency = by_path[path]
        for asset, _ in dependency.assets:
            table[f"package:{dependency.namespace}/{dependency.name}/{asset}"] = key(
                dependency, asset
            )
    return table


def _twins(
    packages: tuple[_TreePackage, ...],
) -> dict[str, tuple[bytes, bytes, tuple[tuple[int, int, int], ...]]]:
    """Each module's K: its authored bytes, its twin's bytes (each T
    rewritten to its K) and, per rewritten target, (line, the column of its
    closing quote, the rewrite's byte delta)."""
    keys = {key(package, asset) for package in packages for asset, _ in package.assets}
    twins = {}
    for package in packages:
        table = spellings(packages, package)
        # M1's domain: a spelling that is not its own K never names another module.
        assert not {spelled for spelled, k in table.items() if spelled != k} & keys
        for asset, content in package.assets:
            text = content.decode()
            shifts: list[tuple[int, int, int]] = []

            def rewrite(match: re.Match[str]) -> str:
                target = match.group(1)
                resolved = table[target]  # a KeyError is a tree outside M1's domain
                line = text.count("\n", 0, match.start()) + 1
                shifts.append(
                    (line, len('from "') + len(target) + 1, len(target) - len(resolved))
                )
                return f'from "{resolved}" import'

            twin = _IMPORT.sub(rewrite, text)
            twins[key(package, asset)] = (content, twin.encode(), tuple(shifts))
    return twins


def owners(packages: tuple[_TreePackage, ...]) -> list[tuple[str, str]]:
    """Each root owner's K and name, read from the source even when the
    check refuses the tree: the corpus declares queries only, in the root."""
    root = packages[-1]
    return [
        (key(root, asset), name)
        for asset, content in root.assets
        for name in re.findall(r"^query (\w+):", content.decode(), re.MULTILINE)
    ]


def write(
    project: Path, packages: tuple[_TreePackage, ...], document: str | None = None
) -> Path:
    """The package tree and, given one, its contract ``document`` at the root."""
    project.mkdir(parents=True, exist_ok=True)
    _write_package_tree(project, *packages)
    if document is not None:
        (project / CONTRACT).write_text(document, encoding="utf-8")
    return project


def write_twin(
    project: Path, packages: tuple[_TreePackage, ...], document: str | None = None
) -> Path:
    """M1's schema-2 twin: every module at its K, ``include`` naming every
    K, each authored target rewritten to its K, and the same contract."""
    project.mkdir(parents=True, exist_ok=True)
    twins = _twins(packages)
    for k, (_, twin, _) in twins.items():
        path = project / k
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(twin)
    include = ", ".join(f'"{k}"' for k in twins)
    (project / "pietto.toml").write_bytes(
        f"schema_version = 2\n\n[sources]\ninclude = [{include}]\n".encode()
    )
    if document is not None:
        (project / CONTRACT).write_text(document, encoding="utf-8")
    return project


def write_island(project: Path, package: _TreePackage) -> Path:
    """M3's island: ``package``'s own directory as a schema-2 project."""
    project.mkdir(parents=True, exist_ok=True)
    for asset, content in package.assets:
        (project / asset).write_bytes(content)
    include = ", ".join(f'"{asset}"' for asset, _ in package.assets)
    (project / "pietto.toml").write_bytes(
        f"schema_version = 2\n\n[sources]\ninclude = [{include}]\n".encode()
    )
    return project


def contract(
    dialect: str,
    model: str = MODEL,
    root: dict[str, tuple[tuple[str, str, bool], ...]] | None = None,
) -> str:
    """The emission contract on ``dialect`` of the two sources of the model
    mounted at ``model`` and of ``root``'s sources, declared in
    queries.pietto of the root at ``.``."""
    return sources_contract(
        dialect,
        *((f"{model}/shop.pietto", name, fields) for name, fields in _FIELDS.items()),
        *(("queries.pietto", name, fields) for name, fields in (root or {}).items()),
    )


def sources_contract(
    dialect: str, *selected: tuple[str, str, tuple[tuple[str, str, bool], ...]]
) -> str:
    """The emission contract on ``dialect`` of sources by module, name and fields."""
    if dialect in ("duckdb", "sqlite"):
        helper = duckdb if dialect == "duckdb" else sqlite
        document = helper.contract()
        sources = [helper.source_entry(name, fields) for _, name, fields in selected]
    else:
        document = {
            "format": "pietto.emission-contract.v1",
            "target": {"family": dialect, "release": forms._RELEASE[dialect]},
            "environment": [
                {"key": name, "scope": "statement", "value": value}
                for name, value in (("operator_environment", "builtin_only"),)
                + forms._ENVIRONMENT[dialect]
            ],
        }
        sources = [
            {
                "relation": {"namespace": "shop", "name": name},
                "scan": "relation_rows",
                "fields": [
                    {
                        "ordinal": ordinal,
                        "name": field,
                        "column": field,
                        "representation": {
                            "storage": copy.deepcopy(
                                forms._REPRESENTATION[dialect][kind][0]
                            ),
                            "domain": copy.deepcopy(
                                forms._REPRESENTATION[dialect][kind][1]
                            ),
                            "nullable": nullable,
                        },
                    }
                    for ordinal, (field, kind, nullable) in enumerate(fields)
                ],
                "premises": [
                    {"key": name, "scope": "source", "value": True}
                    for name in ("row_domain_matches", "read_only_object")
                ],
            }
            for _, name, fields in selected
        ]
    for source, (module, name, _) in zip(sources, selected):
        source["selector"] = {"module": module, "kind": "source", "name": name}
    document["sources"] = sources
    return json.dumps(document, sort_keys=True, separators=(",", ":"))


def _pkg_mount() -> tuple[tuple[_TreePackage, ...], str, str]:
    """A root mounted at ``pkg`` whose module imports its source by the
    package-relative path ``main.pietto``, around MySQL's paired sum form C1,
    with s03_world's MySQL contract at each module's K; an emitter that
    compares the authored target instead of K leaves it BLOCKED (PIE-B1004)."""
    with mock.patch.object(
        emission_worlds,
        "compile_case",
        lambda directory, files, document, policy: (files, document),
    ):
        # s03_world returns what compile_case does: here its files and contract.
        files, document = cast(
            tuple[dict[str, str], str],
            emission_worlds.s03_world(
                None,
                "mysql",
                {
                    "main.pietto": "export source orders\n",
                    "other.pietto": 'from "main.pietto" import source orders\n'
                    + emission_worlds.S03_FORMS["C1"],
                },
            ),
        )
    parsed = json.loads(document)
    for source in parsed["sources"]:
        source["selector"]["module"] = "pkg/" + source["selector"]["module"]
    root = _TreePackage(
        "pkg",
        "root",
        tuple((path, text.encode()) for path, text in sorted(files.items())),
    )
    return (root,), "mysql", json.dumps(parsed, sort_keys=True, separators=(",", ":"))


def _pkg_mount_cross() -> tuple[tuple[_TreePackage, ...], str, str]:
    """The ``pkg`` mount's C1 form reading its source across a package edge: ``main.pietto``
    in a dependency at ``deps/model``, imported as
    ``package:example/model/main.pietto`` by the root at ``.``; a second,
    unread dependency module gives M4 an asset order to permute."""
    (root,), dialect, document = _pkg_mount()
    files = dict(root.assets)
    other = files["other.pietto"].replace(
        b'from "main.pietto"', b'from "package:example/model/main.pietto"'
    )
    return (
        (
            _TreePackage(
                MODEL,
                "model",
                (
                    ("main.pietto", files["main.pietto"]),
                    ("unread.pietto", b"shape Unread:\n    id: Int\n"),
                ),
            ),
            _TreePackage(".", "root", (("other.pietto", other),), (MODEL,)),
        ),
        dialect,
        document.replace('"pkg/main.pietto"', f'"{MODEL}/main.pietto"'),
    )


# The corpus: each case is a tree, the dialect of its sources and its contract.
CASES: dict[str, tuple[tuple[_TreePackage, ...], str, str]] = {
    **{
        f"{name}-{dialect}": (packages, dialect, contract(dialect, packages[0].path))
        for name, case in _NEUTRAL.items()
        for dialect in DIALECTS
        for packages in (case(dialect),)
    },
    # MySQL only: C1 is MySQL's paired sum form under s03_world's MySQL contract.
    "pkg-mount-mysql": _pkg_mount(),
    "pkg-mount-cross-mysql": _pkg_mount_cross(),
    # The kinds case's contract names the root's sources too.
    **{
        f"kinds-{dialect}": (
            _kinds(dialect),
            dialect,
            contract(dialect, root=_KIND_FIELDS),
        )
        for dialect in DIALECTS
    },
}


def run(argv: list[str]) -> tuple[int, str, str]:
    """``pietto ARGV`` in process: exit code, stdout and stderr."""
    out = io.TextIOWrapper(io.BytesIO(), encoding="utf-8", newline="")
    err = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cli.main(list(argv))
    out.flush()
    return code, out.buffer.getvalue().decode("utf-8"), err.getvalue()


def check(project: Path) -> tuple[int, str, str]:
    return run(["check", "--project", str(project), "--format", "json"])


def emit(project: Path, dialect: str, *selectors: str) -> tuple[int, str, str]:
    """``emit-sql --project`` with ``selectors`` (``--all`` or one owner)."""
    return run(
        [
            "emit-sql",
            "--project",
            str(project),
            *selectors,
            "--dialect",
            dialect,
            "--emission-contract",
            CONTRACT,
            "--format",
            "json",
        ]
    )


def _respelled(text: str, table: dict[str, str]) -> str:
    """``text`` with each module spelling of ``table`` that stands as a whole
    token (never inside a longer path) replaced by its value."""
    spelled = sorted(
        (name for name, value in table.items() if name != value), key=len, reverse=True
    )
    if not spelled:
        return text
    pattern = "|".join(re.escape(name) for name in spelled)
    return re.sub(
        rf"(?<![\w./:-])(?:{pattern})(?![\w./-])", lambda m: table[m.group(0)], text
    )


def canonical(text: str) -> str:
    return json.dumps(json.loads(text))


def _sha256(content: bytes) -> str:
    return hashlib.sha256(content).hexdigest()


def normalized(text: str, packages: tuple[_TreePackage, ...]) -> str:
    """M1's normalizer of a package-side JSON document: each
    spelled target in a message or suggestion becomes its K, read as the
    package of the text's location spells it; a column after a rewritten
    target on its line moves by the rewrite's delta; and an emission
    ``sources`` entry of a module's authored bytes becomes its twin's."""
    twins = _twins(packages)
    owners = {
        key(package, asset): package
        for package in packages
        for asset, _ in package.assets
    }
    tables = {package.path: spellings(packages, package) for package in packages}

    def visit(value: Any, package: _TreePackage | None) -> Any:
        if isinstance(value, list):
            return [visit(item, package) for item in value]
        if not isinstance(value, dict):
            return value
        location = value.get("location")
        path = location.get("path") if isinstance(location, dict) else value.get("path")
        package = owners.get(path, package) if isinstance(path, str) else package
        result: dict[str, Any] = {
            name: _respelled(item, tables[package.path])
            if name in ("message", "suggestion") and isinstance(item, str) and package
            else visit(item, package)
            for name, item in value.items()
        }
        if (
            isinstance(path, str)
            and path in twins
            and "line" in result
            and "column" in result
        ):
            for line, quote, delta in twins[path][2]:
                if result["line"] == line and result["column"] > quote:
                    result["column"] -= delta
                if (
                    result.get("end_line") == line
                    and result.get("end_column", 0) > quote
                ):
                    result["end_column"] -= delta
        if (
            result.keys() == {"byte_count", "module", "sha256"}
            and result["module"] in twins
        ):
            authored, twin, _ = twins[result["module"]]
            if (result["byte_count"], result["sha256"]) == (
                len(authored),
                _sha256(authored),
            ):
                result.update(byte_count=len(twin), sha256=_sha256(twin))
        return result

    return json.dumps(visit(json.loads(text), None))


def islanded(text: str, package: _TreePackage) -> dict[str, Any]:
    """M3's view of a package-root check: the inputs and diagnostics at
    ``package``'s modules, each K mapped to its package-relative path in
    locations and texts."""
    paths = {key(package, asset): asset for asset, _ in package.assets}

    def visit(value: Any) -> Any:
        if isinstance(value, list):
            return [visit(item) for item in value]
        if isinstance(value, dict):
            return {name: visit(item) for name, item in value.items()}
        if isinstance(value, str):
            return _respelled(value, paths)
        return value

    document = json.loads(text)
    return visit(
        {
            "inputs": [item for item in document["inputs"] if item["path"] in paths],
            "diagnostics": [
                item
                for item in document["diagnostics"]
                if item["location"]["path"] in paths
            ],
        }
    )
