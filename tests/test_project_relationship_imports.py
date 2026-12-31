"""Cross-module `relationship` imports and exports in EXPLICIT_MODULES projects.

A relationship is bound by the same exports and imports as every other
declaration, before any call is bound; its body and parameter shapes are
checked once, in the module that declares it, and a call in an importer binds
its rows as a call of a local relationship does. In a package-root project the
same holds across packages, through a `package:NAMESPACE/NAME/PATH` target:
each row binds by the declaring package's declarations.
"""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_project_check import _check, _check_packages, _package
from _pietto_project_package import _TreePackage
from _pietto_semantic_messages import aggregate_argument

SHAPES = (
    "shape Order:\n"
    "    id: Int\n"
    "    customer_id: Int\n"
    "shape Customer:\n"
    "    id: Int\n"
    "    status: Text | None\n"
)
SOURCES = (
    'source orders: Order = postgres.table("shop.orders")\n'
    'source customers: Customer = postgres.table("shop.customers")\n'
)
BODY = "    order.customer_id == customer.id\n"
DECLARED = "relationship OrderCustomer(order: Order, customer: Customer):\n" + BODY
EXPORTS = (
    "export shape Order, shape Customer, source orders, source customers, "
    "relationship OrderCustomer\n"
)
MODELS = EXPORTS + SHAPES + SOURCES + DECLARED
PRIVATE = MODELS.replace(", relationship OrderCustomer\n", "\n")
SOURCES_IMPORT = 'from "a.pietto" import source orders, source customers\n'
IMPORT = SOURCES_IMPORT.replace("\n", ", relationship OrderCustomer\n")


def _query(call: str = "OrderCustomer", where: str | None = None) -> str:
    """ON, a WHERE `any(...)` (or ``where``) and SELECT each call ``call``."""

    return (
        "query q:\n"
        "    from orders\n"
        "    let buyer = customers\n"
        f"    left join buyer on {call}(orders, buyer)\n"
        f"    where {where or f'any({call}(orders, c) for c in customers)'}\n"
        "    select:\n"
        "        order_id = orders.id\n"
        "        customer_id = buyer.id\n"
        f"        flag = {call}(orders, buyer)\n"
    )


@pytest.mark.parametrize(
    "files",
    (
        {"b.pietto": IMPORT + _query()},
        {
            "a.pietto": MODELS.replace(
                DECLARED,
                "relationship Pair(a, b: Order): a.customer_id == b.customer_id\n",
            ).replace("relationship OrderCustomer", "relationship Pair"),
            "b.pietto": 'from "a.pietto" import source orders, relationship Pair\n'
            "query pairs:\n"
            "    from orders\n"
            "    let other = orders\n"
            "    inner join other on Pair(orders, other)\n"
            "    select id = orders.id\n",
        },
        {
            "b.pietto": 'from "a.pietto" import (\n'
            "    source orders,\n"
            "    source customers,\n"
            "    relationship OrderCustomer as oc,\n"
            ")\n" + _query("oc")
        },
        # A re-export of a re-export, renamed on the way.
        {
            "m.pietto": 'from "a.pietto" import relationship OrderCustomer as Buys\n'
            "export relationship Buys\n",
            "n.pietto": 'from "m.pietto" import relationship Buys\n'
            "export (relationship Buys)\n",
            "b.pietto": SOURCES_IMPORT
            + 'from "n.pietto" import relationship Buys\n'
            + _query("Buys"),
        },
        # The body keeps the built-in `concat` of its module; the importer's
        # own text keeps its def `concat`.
        {
            "a.pietto": MODELS.replace(
                BODY,
                '    concat(customer.status, "!") == "a!" and '
                "order.customer_id == customer.id\n",
            ),
            "b.pietto": IMPORT
            + "def concat(x: Int, y: Int) -> Int:\n    return x + y\n"
            + _query(where="concat(orders.id, 1) > 2"),
        },
        # A module's own relationship never collides with an import of
        # another kind, as before relationships were imported.
        {
            "b.pietto": SOURCES_IMPORT
            + 'from "a.pietto" import shape Order, shape Customer\n'
            + DECLARED.replace("OrderCustomer", "customers")
            + _query("customers").replace("in customers", "in buyer")
        },
        # Nor when the module exports it beside that import.
        {
            "m.pietto": 'from "a.pietto" import source customers, shape Order, '
            "shape Customer\n"
            "export relationship customers, source customers\n"
            + DECLARED.replace("OrderCustomer", "customers"),
            "b.pietto": 'from "a.pietto" import source orders\n'
            'from "m.pietto" import relationship customers as oc, source customers\n'
            + _query("oc"),
        },
    ),
)
def test_an_imported_relationship_is_called_by_the_name_its_import_binds(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], files: dict[str, str]
) -> None:
    assert _check(tmp_path, capsys, {"a.pietto": MODELS, **files}) == []


@pytest.mark.parametrize("imported", (True, False), ids=("imported", "local"))
def test_an_aggregate_reads_a_call_of_a_relationship_as_a_bool(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], imported: bool
) -> None:
    """The refused aggregate says what it takes, not that the relationship is no function."""
    pair = "relationship Pair(a, b: Order): a.customer_id == b.customer_id\n"
    models = MODELS.replace(DECLARED, pair).replace(
        "relationship OrderCustomer", "relationship Pair"
    )
    name = "same" if imported else "Pair"
    head = (
        'from "a.pietto" import source orders, relationship Pair as same\n'
        if imported
        else SOURCES_IMPORT.replace("\n", ", shape Order\n") + pair
    )
    call = f"{name}(orders, orders)"
    line = f"    select n = count({call}), s = sum({call})"
    text = f"{head}query q:\n    from orders\n{line}\n"
    row = text.count("\n")
    assert _check(tmp_path, capsys, {"a.pietto": models, "b.pietto": text}) == [
        (
            "PIE-S2315",
            "b.pietto",
            row,
            line.index("count") + 1,
            aggregate_argument("count"),
        ),
        (
            "PIE-S2314",
            "b.pietto",
            row,
            line.index("sum") + 1,
            "Aggregate function sum expects Int, Float, Decimal, or Duration field argument, got Bool",
        ),
    ]


@pytest.mark.parametrize("imported", (True, False), ids=("imported", "local"))
@pytest.mark.parametrize("status", ("customers.status", "customers.id"))
def test_a_query_row_is_checked_by_the_field_types_of_the_declaring_module(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    imported: bool,
    status: str,
) -> None:
    head = (
        IMPORT
        if imported
        else SOURCES_IMPORT.replace("\n", ", shape Order, shape Customer\n") + DECLARED
    )
    text = head + (
        "query active:\n"
        "    from customers\n"
        f"    select id, status = {status}\n"
        "query q:\n"
        "    from orders\n"
        "    let buyer = active\n"
        "    left join buyer on OrderCustomer(orders, buyer)\n"
        "    select order_id = orders.id, customer_id = buyer.id\n"
    )
    lines = text.splitlines()
    (line,) = (n for n, item in enumerate(lines, 1) if "left join" in item)
    expected = (
        []
        if status == "customers.status"
        else [
            (
                "PIE-S2604",
                "b.pietto",
                line,
                lines[line - 1].index("buyer)") + 1,
                "Unavailable row argument for relationship OrderCustomer "
                "parameter customer: column status is Int, field status is "
                "Text | None",
            )
        ]
    )
    assert _check(tmp_path, capsys, {"a.pietto": MODELS, "b.pietto": text}) == expected


COLLISION = "Import binding collides with a local declaration: OrderCustomer"
HINT = "; import relationship OrderCustomer as <name>"


@pytest.mark.parametrize(
    ("importer", "expected"),
    (
        (
            IMPORT + "def OrderCustomer(x: Int, y: Int) -> Bool:\n    return x == y\n",
            [("PIE-S2706", 1, 70, COLLISION + HINT)],
        ),
        (
            IMPORT + 'from "a.pietto" import shape Order, shape Customer\n' + DECLARED,
            [("PIE-S2706", 1, 70, COLLISION + HINT)],
        ),
        (
            IMPORT + "constraint OrderCustomer(x: Int) -> Bool:\n    return x > 0\n",
            [("PIE-S2706", 1, 70, COLLISION + HINT)],
        ),
        (
            SOURCES_IMPORT
            + 'from "c.pietto" import def OrderCustomer\n'
            + 'from "a.pietto" import relationship OrderCustomer\n',
            [
                (
                    "PIE-S2706",
                    2,
                    28,
                    "Import binding name is ambiguous: OrderCustomer; import def "
                    "OrderCustomer as <name>",
                )
            ],
        ),
        # The hint names the relationship item, also when it comes second.
        (
            SOURCES_IMPORT + 'from "a.pietto" import shape Order as OrderCustomer, '
            "relationship OrderCustomer\n",
            [
                (
                    "PIE-S2706",
                    2,
                    39,
                    "Import binding name is ambiguous: OrderCustomer" + HINT,
                )
            ],
        ),
        (
            SOURCES_IMPORT
            + 'from "a.pietto" import relationship OrderCustomer as concat, '
            "relationship OrderCustomer as round\n",
            [
                (
                    "PIE-S2398",
                    2,
                    column,
                    f"Import binding {name} has the name of a built-in function; a "
                    "relationship cannot shadow one",
                )
                for column, name in ((24, "concat"), (62, "round"))
            ],
        ),
        (
            SOURCES_IMPORT + 'from "a.pietto" import def OrderCustomer\n',
            [
                (
                    "PIE-S2705",
                    2,
                    28,
                    "Imported declaration has another kind: def OrderCustomer from "
                    '"a.pietto" is a relationship; write relationship OrderCustomer',
                )
            ],
        ),
    ),
)
def test_each_failed_relationship_import_is_reported_at_its_item_and_none_wins(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    importer: str,
    expected: list[tuple[str, int, int, str]],
) -> None:
    # A relationship import error stops the check before semantic analysis,
    # as a def import error does: the unknown field is not reported.
    other = "export def OrderCustomer\ndef OrderCustomer(x: Int) -> Bool:\n    return x > 0\n"
    files = {
        "a.pietto": MODELS,
        "c.pietto": other,
        "b.pietto": importer + _query(where="missing > 0"),
    }
    assert _check(tmp_path, capsys, files) == [
        (code, "b.pietto", line, column, message)
        for code, line, column, message in expected
    ]


@pytest.mark.parametrize(
    ("models", "expected"),
    (
        (
            PRIVATE,
            (
                "PIE-S2705",
                "b.pietto",
                1,
                70,
                "Imported declaration is private or not exported: relationship "
                'OrderCustomer from "a.pietto"',
            ),
        ),
        (
            MODELS.replace("OrderCustomer\n", "OrderCustomer, relationship Nope\n", 1),
            (
                "PIE-S2704",
                "a.pietto",
                1,
                111,
                "Unknown export binding: relationship Nope",
            ),
        ),
        (
            MODELS + DECLARED,
            (
                "PIE-S2704",
                "a.pietto",
                1,
                83,
                "Ambiguous local export declaration: relationship OrderCustomer",
            ),
        ),
    ),
)
def test_an_export_or_import_the_declaring_module_does_not_offer_is_refused(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    models: str,
    expected: tuple[str, str, int, int, str],
) -> None:
    files = {"a.pietto": models, "b.pietto": IMPORT + _query()}
    assert _check(tmp_path, capsys, files) == [expected]


def test_a_relationship_imported_along_an_import_cycle_is_blocked(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # The cycle is reported; no call is bound, and none adds an unknown
    # function or row argument error.
    declaring = MODELS + 'from "b.pietto" import source extra\n'
    importer = (
        IMPORT + 'export source extra\nsource extra: Order = postgres.table("x")\n'
    )
    files = {"a.pietto": declaring, "b.pietto": importer + _query()}
    assert _check(tmp_path, capsys, files) == [
        (
            "PIE-S2703",
            "b.pietto",
            1,
            6,
            "Module import cycle detected: a.pietto -> b.pietto -> a.pietto",
        )
    ]


@pytest.mark.parametrize(
    ("models", "importer", "expected"),
    (
        # The parameter shape is the declaring module's: a source of the
        # importer's own `Order` has another shape identity.
        (
            MODELS,
            IMPORT
            + "shape Order:\n    id: Int\n    customer_id: Int\n"
            + 'source own: Order = postgres.table("own")\n'
            + "query q:\n"
            + "    from own\n"
            + "    let buyer = customers\n"
            + "    left join buyer on OrderCustomer(own, buyer)\n"
            + "    select:\n"
            + "        id = own.id\n",
            [
                (
                    "PIE-S2604",
                    "b.pietto",
                    9,
                    38,
                    "Relationship OrderCustomer parameter order requires declared "
                    "shape Order; the actual row has a different shape identity",
                )
            ],
        ),
        # A body error is reported once, at the declaration; the calls are
        # told what calls of the same local relationship are told.
        (
            MODELS.replace(BODY, "    order.customer_id == customer.nope\n"),
            IMPORT + _query(where="orders.id > 0"),
            [
                (
                    "PIE-S2604",
                    "a.pietto",
                    11,
                    26,
                    "Unknown relationship parameter field: customer.nope",
                ),
                (
                    "PIE-S2604",
                    "b.pietto",
                    5,
                    24,
                    "Relationship predicate OrderCustomer has no unambiguous "
                    "checked declaration",
                ),
            ],
        ),
        (
            MODELS,
            IMPORT
            + _query(where="orders.id > 0").replace(
                "flag = OrderCustomer(orders, buyer)", "flag = OrderCustomer(orders)"
            ),
            [
                (
                    "PIE-S2604",
                    "b.pietto",
                    10,
                    16,
                    "Invalid arguments for relationship OrderCustomer: expected 2, "
                    "got 1",
                )
            ],
        ),
    ),
)
def test_call_errors_are_at_the_call_and_template_errors_at_the_declaration_once(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    models: str,
    importer: str,
    expected: list[tuple[str, str, int, int, str]],
) -> None:
    files = {"a.pietto": models, "b.pietto": importer}
    assert _check(tmp_path, capsys, files) == expected


def test_a_call_of_a_relationship_whose_shape_import_failed_follows_that_error(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # The declaring module's failed shape import is the only error: neither
    # the declaration nor a call in the importer adds one.
    models = (
        'from "c.pietto" import shape Order\n'
        "export relationship OrderCustomer\n"
        "shape Customer:\n    id: Int\n    status: Text | None\n" + DECLARED
    )
    importer = (
        'from "a.pietto" import relationship OrderCustomer\n'
        + SHAPES
        + SOURCES
        + _query(where="orders.id > 0")
    )
    files = {"c.pietto": SHAPES, "a.pietto": models, "b.pietto": importer}
    assert _check(tmp_path, capsys, files) == [
        (
            "PIE-S2705",
            "a.pietto",
            1,
            30,
            'Imported declaration is private or not exported: shape Order from "c.pietto"',
        )
    ]


@pytest.mark.parametrize(
    ("models", "call", "expected"),
    (
        (
            MODELS,
            "OrderCustomer",
            "Unknown function: OrderCustomer; OrderCustomer is a relationship "
            'exported by a.pietto: import it with from "a.pietto" import '
            "relationship OrderCustomer",
        ),
        (
            PRIVATE,
            "OrderCustomer",
            "Unknown function: OrderCustomer; OrderCustomer is a relationship "
            "declared but not exported by a.pietto: export it there with export "
            'relationship OrderCustomer, then import it with from "a.pietto" import '
            "relationship OrderCustomer",
        ),
        # A qualified call is told to call the imported name.
        (
            MODELS,
            "a.OrderCustomer",
            "Unknown function: a.OrderCustomer; OrderCustomer is a relationship "
            'exported by a.pietto: import it with from "a.pietto" import '
            "relationship OrderCustomer, then call OrderCustomer(...)",
        ),
    ),
)
def test_an_unknown_function_says_how_to_import_the_relationship_of_another_module(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    models: str,
    call: str,
    expected: str,
) -> None:
    importer = SOURCES_IMPORT + _query(call, where="orders.id > 0")
    assert _check(tmp_path, capsys, {"a.pietto": models, "b.pietto": importer}) == [
        ("PIE-S2103", "b.pietto", 5, 24, expected)
    ]


POS = "export def pos\ndef pos(x: Int) -> Bool:\n    return x > 0\n"
POS_QUERY = (
    _query(where="pos(orders.id)")
    .replace("left join buyer on OrderCustomer(orders, buyer)", "cross join buyer")
    .replace("        flag = OrderCustomer(orders, buyer)\n", "")
)
RENAMED = (
    "Unknown function: OrderCustomer; OrderCustomer is a relationship exported "
    "by a.pietto, a name this module already declares or imports: import it "
    'with from "a.pietto" import relationship OrderCustomer as <name>, then call '
    "<name>(...)"
)
POS_RENAMED = (
    "Unknown function: pos; pos is a def exported by a.pietto, a name this "
    'module already declares or imports: import it with from "a.pietto" import '
    "def pos as <name>, then call <name>(...)"
)


@pytest.mark.parametrize(
    ("files", "expected"),
    (
        # The only declaring module imports the module of the call, so an
        # import back would close a cycle.
        (
            {
                "a.pietto": MODELS + 'from "b.pietto" import source extra\n',
                "b.pietto": SHAPES
                + SOURCES
                + 'export source extra\nsource extra: Order = postgres.table("x")\n'
                + _query(where="orders.id > 0"),
            },
            [
                (
                    "PIE-S2103",
                    "b.pietto",
                    14,
                    24,
                    "Unknown function: OrderCustomer; OrderCustomer is a "
                    "relationship of a.pietto, which imports this module: move it "
                    "to a module that both import",
                )
            ],
        ),
        # The module of the call declares the name itself.
        (
            {
                "a.pietto": MODELS,
                "b.pietto": SOURCES_IMPORT
                + "shape OrderCustomer:\n    id: Int\n"
                + _query(where="orders.id > 0"),
            },
            [("PIE-S2103", "b.pietto", 7, 24, RENAMED)],
        ),
        # ... or imports it.
        (
            {
                "a.pietto": MODELS,
                "b.pietto": SOURCES_IMPORT
                + 'from "c.pietto" import shape OrderCustomer\n'
                + _query(where="orders.id > 0"),
                "c.pietto": "export shape OrderCustomer\n"
                "shape OrderCustomer:\n    id: Int\n",
            },
            [("PIE-S2103", "b.pietto", 6, 24, RENAMED)],
        ),
        (
            {
                "a.pietto": MODELS + POS,
                "b.pietto": SOURCES_IMPORT + "shape pos:\n    id: Int\n" + POS_QUERY,
            },
            [("PIE-S2103", "b.pietto", 8, 11, POS_RENAMED)],
        ),
        # An import of another kind that the declaring module exports too
        # binds that declaration, so its kind stays.
        (
            {
                "a.pietto": MODELS
                + POS
                + "export query pos\nquery pos:\n    from orders\n    select:\n"
                "        id = orders.id\n",
                "b.pietto": SOURCES_IMPORT.replace("\n", ", query pos\n") + POS_QUERY,
            },
            [("PIE-S2103", "b.pietto", 6, 11, POS_RENAMED)],
        ),
        # A qualified call after an import of another kind fixes the import
        # first.
        (
            {
                "a.pietto": MODELS,
                "b.pietto": SOURCES_IMPORT.replace("\n", ", source OrderCustomer\n")
                + _query("a.OrderCustomer"),
            },
            [
                (
                    "PIE-S2705",
                    "b.pietto",
                    1,
                    64,
                    'Imported declaration has another kind: source OrderCustomer from "a.pietto"'
                    " is a relationship; write relationship OrderCustomer",
                ),
                (
                    "PIE-S2103",
                    "b.pietto",
                    5,
                    24,
                    "Unknown function: a.OrderCustomer; OrderCustomer is a relationship "
                    "exported by a.pietto, but this module imports it as a source: write "
                    "relationship OrderCustomer, then call OrderCustomer(...)",
                ),
            ],
        ),
    ),
)
def test_a_call_that_no_plain_import_can_bind_is_told_its_remedy(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    files: dict[str, str],
    expected: list[tuple[str, str, int, int, str]],
) -> None:
    assert _check(tmp_path, capsys, files) == expected


@pytest.mark.parametrize("kind", ("type", "enum", "shape", "source", "table", "query"))
def test_a_relationship_imported_as_another_kind_is_told_its_kind(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str
) -> None:
    """The import names the relationship's kind, and its call the import to
    fix, never a second declaration."""

    imports = SOURCES_IMPORT.replace("\n", f", {kind} OrderCustomer\n")
    article = "an" if kind == "enum" else "a"
    assert _check(
        tmp_path, capsys, {"a.pietto": MODELS, "b.pietto": imports + _query()}
    ) == [
        (
            "PIE-S2705",
            "b.pietto",
            1,
            imports.index("OrderCustomer") + 1,
            f'Imported declaration has another kind: {kind} OrderCustomer from "a.pietto"'
            " is a relationship; write relationship OrderCustomer",
        ),
        (
            "PIE-S2103",
            "b.pietto",
            5,
            24,
            "Unknown function: OrderCustomer; OrderCustomer is a relationship "
            f"exported by a.pietto, but this module imports it as {article} {kind}: "
            "write relationship OrderCustomer",
        ),
    ]


@pytest.mark.parametrize("exported", (True, False), ids=("exported", "private"))
def test_a_def_imported_as_another_kind_is_told_its_kind(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], exported: bool
) -> None:
    """A def gets the relationship's texts, with ``def``."""

    models = MODELS + (POS if exported else POS.removeprefix("export def pos\n"))
    imports = SOURCES_IMPORT.replace("\n", ", query pos\n")
    assert _check(
        tmp_path, capsys, {"a.pietto": models, "b.pietto": imports + POS_QUERY}
    ) == [
        (
            "PIE-S2705",
            "b.pietto",
            1,
            imports.rindex("pos") + 1,
            'Imported declaration has another kind: query pos from "a.pietto" is a def'
            + ("; write def pos" if exported else ""),
        ),
        (
            "PIE-S2103",
            "b.pietto",
            6,
            11,
            "Unknown function: pos; pos is a def "
            + ("exported by" if exported else "declared but not exported by")
            + " a.pietto, but this module imports it as a query: "
            + ("" if exported else "export it there with export def pos, then ")
            + "write def pos",
        ),
    ]


RULE_ROWS = (
    "export source rows, relationship Paid, relationship Large, relationship Due, "
    "relationship Same, relationship Unread\n"
    "shape Row:\n    id: Int\n    paid: Bool\n    amount: Int\n"
    'source rows: Row = postgres.table("rows")\n'
    "relationship Paid(r: Row): r.paid\n"
    "relationship Large(r: Row): r.amount > 10 and r.amount < 100\n"
    "relationship Due(r: Row): Paid(r) and Large(r)\n"
    "relationship Same(a, b: Row): a.id == b.id\n"
    "relationship Unread(r: Row): r.paid\n"
)
RULE_IMPORT = (
    'from "a.pietto" import (\n'
    "    source rows,\n"
    "    relationship Paid,\n"
    "    relationship Large as large,\n"
    "    relationship Due,\n"
    "    relationship Same,\n"
    ")\n"
    "def twice(x: Bool) -> Bool:\n    return x and x\n"
)


def _rules(*bodies: str) -> str:
    return "".join(f"check c{at}:\n{body}" for at, body in enumerate(bodies))


# The analysis adds queries to a check that hold copies of its calls, and a `def` can hold two of one.
COPIED = _rules(
    "    from rows\n    where Paid(rows)\n    ensure amount > 0\n",
    "    from rows\n    where large(rows)\n    select id, amount\n    ensure amount > 0\n",
    "    from rows\n    where Due(rows)\n    group by paid\n    ensure count() > 0\n",
    "    from rows\n    select due = Due(rows)\n    ensure due or not due\n",
    "    from rows\n    let due = Due(rows)\n    where due\n    ensure Paid(rows)\n",
    "    from rows\n    where any(Same(rows, r) and large(r) for r in rows)\n"
    "    ensure amount > 0\n",
    "    let other = rows\n    from rows\n    inner join other on Same(rows, other)\n"
    "    where other.amount > 1\n    ensure large(other)\n",
    "    from rows\n    where twice(Due(rows))\n    ensure amount > 0\n",
) + ("query q:\n    from rows\n    where twice(Due(rows))\n    select id\n")


@pytest.mark.parametrize("package", (False, True), ids=("module", "package"))
def test_a_copy_of_a_call_reads_the_imported_relationship_too(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], package: bool
) -> None:
    if package:
        text = RULE_IMPORT.replace('"a.pietto"', f'"{MODEL_TARGET}"') + COPIED
        packages = _model({"a.pietto": RULE_ROWS}), _root({"b.pietto": text})
        found = _check_packages(tmp_path, capsys, *packages)
    else:
        files = {"a.pietto": RULE_ROWS, "b.pietto": RULE_IMPORT + COPIED}
        found = _check(tmp_path, capsys, files)
    assert found == []


def test_a_wrong_call_in_a_check_is_reported_once_at_its_place(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    calls = (
        "Unread(rows)",
        "nothing(rows)",
        "Paid(rows, rows)",
        "Paid(id)",
        "Paid(rows) and id",
    )
    text = RULE_IMPORT + _rules(
        *(f"    from rows\n    where {call}\n    ensure id > 0\n" for call in calls)
    )
    first = RULE_IMPORT.count("\n") + 3
    found = _check(tmp_path, capsys, {"a.pietto": RULE_ROWS, "b.pietto": text})
    assert [(code, path, line, column) for code, path, line, column, _ in found] == [
        ("PIE-S2103", "b.pietto", first, 11),
        ("PIE-S2103", "b.pietto", first + 4, 11),
        ("PIE-S2604", "b.pietto", first + 8, 11),
        ("PIE-S2604", "b.pietto", first + 12, 16),
        ("PIE-S2105", "b.pietto", first + 16, 11),
    ]
    assert "import it with" in found[0][4]


MODEL = "deps/model"
MODEL_TARGET = "package:example/model/a.pietto"
PACKAGE_IMPORT = IMPORT.replace('"a.pietto"', f'"{MODEL_TARGET}"')
# The target grew by this many characters, so every item after it moved right.
SHIFT = len(MODEL_TARGET) - len("a.pietto")
TIERED = (
    MODELS.replace("export shape Order,", "export enum Tier, shape Order,")
    .replace("shape Order:", "enum Tier: gold, silver\nshape Order:", 1)
    .replace("    status: Text | None\n", "    status: Text | None\n    tier: Tier\n")
)


def _model(files: dict[str, str]) -> _TreePackage:
    return _package(MODEL, "model", files)


def _root(files: dict[str, str], dependency: str = MODEL) -> _TreePackage:
    return _package(".", "app", files, (dependency,))


def _rows(head: str, select: str = "id, status") -> str:
    """``head``, then a query of ``buyers``' rows (or another relation of
    ``head``) joined through ``OrderCustomer``."""

    return head + (
        "query active:\n"
        "    from buyers\n"
        f"    select {select}\n"
        "query q:\n"
        "    from orders\n"
        "    let buyer = active\n"
        "    left join buyer on OrderCustomer(orders, buyer)\n"
        "    select order_id = orders.id, customer_id = buyer.id\n"
    )


def _tiered(enum: str) -> str:
    """A root module whose ``buyers`` have a ``tier`` of ``enum``'s Tier."""

    return _rows(
        PACKAGE_IMPORT
        + enum
        + "shape Buyer:\n    id: Int\n    status: Text | None\n    tier: Tier\n"
        'source buyers: Buyer = postgres.table("shop.buyers")\n',
        "id, status, tier",
    )


@pytest.mark.parametrize(
    "packages",
    (
        (_model({"a.pietto": MODELS}), _root({"b.pietto": PACKAGE_IMPORT + _query()})),
        # A query row binds by its columns.
        (
            _model({"a.pietto": MODELS}),
            _root(
                {
                    "b.pietto": _rows(PACKAGE_IMPORT).replace(
                        "from buyers", "from customers"
                    )
                }
            ),
        ),
        # And a table row.
        (
            _model({"a.pietto": MODELS}),
            _root(
                {
                    "b.pietto": _rows(PACKAGE_IMPORT)
                    .replace("from buyers", "from customers")
                    .replace("query active:", "table active:")
                }
            ),
        ),
        # An enum column binds the field of the enum it is declared with.
        (
            _model({"a.pietto": TIERED}),
            _root({"b.pietto": _tiered(f'from "{MODEL_TARGET}" import enum Tier\n')}),
        ),
        # A re-export through a middle package, renamed on the way.
        (
            _model({"a.pietto": MODELS}),
            _package(
                "deps/mid",
                "mid",
                {
                    "m.pietto": f'from "{MODEL_TARGET}" import relationship '
                    "OrderCustomer as Buys, source orders, source customers\n"
                    "export relationship Buys, source orders, source customers\n"
                },
                (MODEL,),
            ),
            _root(
                {
                    "b.pietto": 'from "package:example/mid/m.pietto" import source '
                    "orders, source customers, relationship Buys\n" + _query("Buys")
                },
                "deps/mid",
            ),
        ),
        # Each package's `shop.pietto` keeps its own relationship and shapes.
        (
            _model({"shop.pietto": MODELS}),
            _root(
                {
                    "shop.pietto": "export relationship OrderCustomer\n"
                    + SHAPES
                    + DECLARED,
                    "b.pietto": 'from "shop.pietto" import relationship OrderCustomer '
                    "as Local\n"
                    + PACKAGE_IMPORT.replace("/a.pietto", "/shop.pietto")
                    + _query(),
                }
            ),
        ),
    ),
    ids=("source-rows", "query-rows", "table-rows", "enum", "re-export", "two-shops"),
)
def test_a_relationship_crosses_packages_by_its_package_target(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    packages: tuple[_TreePackage, ...],
) -> None:
    assert _check_packages(tmp_path, capsys, *packages) == []


@pytest.mark.parametrize(
    ("models", "importer", "expected"),
    (
        # A source of the importer's own `Order` has another shape identity.
        (
            MODELS,
            PACKAGE_IMPORT
            + "shape Order:\n    id: Int\n    customer_id: Int\n"
            + 'source own: Order = postgres.table("own")\n'
            + "query q:\n"
            + "    from own\n"
            + "    let buyer = customers\n"
            + "    left join buyer on OrderCustomer(own, buyer)\n"
            + "    select:\n"
            + "        id = own.id\n",
            (
                9,
                38,
                "Relationship OrderCustomer parameter order requires declared "
                "shape Order; the actual row has a different shape identity",
            ),
        ),
        (
            MODELS,
            _rows(PACKAGE_IMPORT, "id, status = customers.id").replace(
                "from buyers", "from customers"
            ),
            (
                8,
                46,
                "Unavailable row argument for relationship OrderCustomer "
                "parameter customer: column status is Int, field status is "
                "Text | None",
            ),
        ),
        # The importer's own `Tier` is another enum.
        (
            TIERED,
            _tiered("enum Tier: gold, silver\n"),
            (
                14,
                46,
                "Unavailable row argument for relationship OrderCustomer "
                'parameter customer: column tier is Tier from "b.pietto", field '
                'tier is Tier from "deps/model/a.pietto"',
            ),
        ),
    ),
    ids=("own-shape", "query-column", "own-enum"),
)
def test_a_row_binds_by_the_declarations_of_the_relationships_package(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    models: str,
    importer: str,
    expected: tuple[int, int, str],
) -> None:
    assert _check_packages(
        tmp_path, capsys, _model({"a.pietto": models}), _root({"b.pietto": importer})
    ) == [("PIE-S2604", "b.pietto", *expected)]


@pytest.mark.parametrize(
    ("importer", "expected"),
    (
        (
            PACKAGE_IMPORT
            + "def OrderCustomer(x: Int, y: Int) -> Bool:\n    return x == y\n",
            [("PIE-S2706", 1, 70 + SHIFT, COLLISION + HINT)],
        ),
        (
            f'from "{MODEL_TARGET}" import source orders, source customers\n'
            f'from "{MODEL_TARGET}" import relationship OrderCustomer as concat, '
            "relationship OrderCustomer as round\n",
            [
                (
                    "PIE-S2398",
                    2,
                    column + SHIFT,
                    f"Import binding {name} has the name of a built-in function; a "
                    "relationship cannot shadow one",
                )
                for column, name in ((24, "concat"), (62, "round"))
            ],
        ),
        (
            f'from "{MODEL_TARGET}" import source orders, source customers\n'
            f'from "{MODEL_TARGET}" import def OrderCustomer\n',
            [
                (
                    "PIE-S2705",
                    2,
                    28 + SHIFT,
                    "Imported declaration has another kind: def OrderCustomer from "
                    f'"{MODEL_TARGET}" is a relationship; write relationship '
                    "OrderCustomer",
                )
            ],
        ),
    ),
    ids=("collision", "builtin", "kind"),
)
def test_each_failed_cross_package_relationship_import_is_reported_at_its_item(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    importer: str,
    expected: list[tuple[str, int, int, str]],
) -> None:
    # As inside a project, a failed import stops the check before semantic
    # analysis: the unknown field is not reported.
    assert _check_packages(
        tmp_path,
        capsys,
        _model({"a.pietto": MODELS}),
        _root({"b.pietto": importer + _query(where="missing > 0")}),
    ) == [
        (code, "b.pietto", line, column, message)
        for code, line, column, message in expected
    ]


def test_composed_relationship_keeps_its_defining_scope(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert (
        _check(
            tmp_path,
            capsys,
            {
                "a.pietto": MODELS,
                "m.pietto": 'from "a.pietto" import relationship OrderCustomer as Buys\n'
                "export relationship Buys\n",
                "n.pietto": 'from "m.pietto" import relationship Buys\n'
                "export relationship Buys\n",
                "wrapper.pietto": 'from "a.pietto" import shape Order as O, shape Customer as C\n'
                'from "n.pietto" import relationship Buys as buyer_of\n'
                "export relationship Active\n"
                'relationship Active(x: O, y: C): buyer_of(x, y) and y.status == "active"\n',
                "b.pietto": SOURCES_IMPORT
                + 'from "wrapper.pietto" import relationship Active\n'
                + "shape Other:\n    id: Int\nrelationship buyer_of(x: Other): x.id == 0\n"
                + _query("Active"),
            },
        )
        == []
    )


def test_composed_package_relationship_compares_shape_identity(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    imports = (
        f'from "{MODEL_TARGET}" import relationship OrderCustomer, shape Customer\n'
    )
    wrapper = "relationship Match(x: Order, y: Customer): OrderCustomer(x, y)\n"
    found = _check_packages(
        tmp_path,
        capsys,
        _model({"a.pietto": MODELS}),
        _root({"b.pietto": imports + SHAPES.split("shape Customer")[0] + wrapper}),
    )
    assert found[0][:3] == ("PIE-S2604", "b.pietto", 5)
    assert "different shape identity" in found[0][-1]
