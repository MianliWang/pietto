from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli


def _configured_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in sources.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
    return root


def test_unknown_names_say_which_modules_export_them_and_how_to_import_them(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _configured_project(
        tmp_path,
        {
            "a.pietto": (
                "type Money = Int\n"
                "enum Status:\n"
                "    active\n"
                "    closed\n"
                "shape Customer:\n"
                "    id: Int\n"
                'source customers: Customer = postgres.table("customers")\n'
                "def twice(x: Int) -> Int:\n"
                "    return x * 2\n"
                "export (\n"
                "    type Money,\n"
                "    enum Status,\n"
                "    shape Customer,\n"
                "    source customers)\n"
            ),
            "c.pietto": "shape Customer:\n    id: Int\nexport (\n    shape Customer)\n",
            "b.pietto": (
                "shape Row:\n"
                "    amount: Money\n"
                "    status: Status\n"
                'source rows: Customer = postgres.table("rows")\n'
                "relationship Same(left: Customer, right: Customer): left.id == right.id\n"
                "shape Local:\n"
                "    id: Int\n"
                'source locals: Local = postgres.table("locals")\n'
                "query q:\n"
                "    from customers\n"
                "    select:\n"
                "        id\n"
                "query p:\n"
                "    from locals\n"
                "    select:\n"
                "        doubled = twice(id)\n"
            ),
        },
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    customer = (
        "Customer is a shape exported by a.pietto and c.pietto: import it with "
        'from "a.pietto" import (shape Customer) or from "c.pietto" import '
        "(shape Customer)"
    )
    # Every exporter is named, in path order; none is chosen. A def that is
    # not exported is named with the export to add. The source whose shape
    # does not resolve gets no completion fallback beside that error.
    assert [
        (item["code"], item["message"], item["location"]["line"])
        for item in diagnostics
    ] == [
        (
            "PIE-S2002",
            "Unknown type: Money; Money is a type exported by a.pietto: import it "
            'with from "a.pietto" import (type Money)',
            2,
        ),
        (
            "PIE-S2002",
            "Unknown type: Status; Status is an enum exported by a.pietto: import "
            'it with from "a.pietto" import (enum Status)',
            3,
        ),
        ("PIE-S2303", f"Unknown source shape: Customer; {customer}", 4),
        (
            "PIE-S2301",
            "Unknown relation: customers; customers is a source exported by "
            'a.pietto: import it with from "a.pietto" import (source customers)',
            10,
        ),
        # A relationship declaration's errors precede the relations' own.
        ("PIE-S2604", f"Unknown relationship parameter shape: Customer; {customer}", 5),
        ("PIE-S2604", f"Unknown relationship parameter shape: Customer; {customer}", 5),
        (
            "PIE-S2103",
            "Unknown function: twice; twice is a def declared but not exported "
            "by a.pietto: export it there with export def twice, then import it "
            'with from "a.pietto" import def twice',
            16,
        ),
    ]
    assert {item["location"]["path"] for item in diagnostics} == {"b.pietto"}
    # The hint that ends each message is also its JSON suggestion.
    assert [item["suggestion"] for item in diagnostics] == [
        item["message"].partition("; ")[2] for item in diagnostics
    ]


def test_an_import_hint_names_a_declaration_that_is_not_exported(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # A module that exports its sources but not their shapes: the hint says to
    # export each shape there and import it, and doing both checks.
    types = (
        "export (source orders, source customers)\n"
        "shape Customer:\n    id: Int\n    customer_key = unique(id)\n"
        "shape Order:\n    id: Int\n    customer_id: Int\n    order_key = unique(id)\n"
        'source orders: Order = postgres.table("orders")\n'
        'source customers: Customer = postgres.table("customers")\n'
    )
    query = (
        'from "types.pietto" import (source orders, source customers)\n'
        "relationship PlacedBy(order: Order, customer: Customer): "
        "order.customer_id == customer.id\n"
    )
    root = _configured_project(
        tmp_path / "private", {"types.pietto": types, "q.pietto": query}
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    hints = {
        name: f"{name} is a shape declared but not exported by types.pietto: "
        f"export it there with export (shape {name}), then import it with "
        f'from "types.pietto" import (shape {name})'
        for name in ("Order", "Customer")
    }
    assert [
        (item["code"], item["message"], item["suggestion"]) for item in diagnostics
    ] == [
        (
            "PIE-S2604",
            f"Unknown relationship parameter shape: {name}; {hint}",
            hint,
        )
        for name, hint in hints.items()
    ]
    followed = _configured_project(
        tmp_path / "followed",
        {
            "types.pietto": types + "export (shape Order, shape Customer)\n",
            "q.pietto": 'from "types.pietto" import (shape Order, shape Customer)\n'
            + query,
        },
    )
    assert cli.main(["check", "--project", str(followed), "--format", "json"]) == 0
    capsys.readouterr()
    # Every declaring module is named in path order, with the kind it declares.
    mixed = _configured_project(
        tmp_path / "mixed",
        {
            "a.pietto": "type Money = Int\n",
            "b.pietto": "shape Money:\n    id: Int\n",
            "m.pietto": "shape Row:\n    m: Money\n",
        },
    )
    assert cli.main(["check", "--project", str(mixed), "--format", "json"]) == 1
    assert [
        item["message"] for item in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        "Unknown type: Money; Money is declared but not exported by a.pietto "
        "(a type) and b.pietto (a shape): export it there with export (type "
        "Money) or export (shape Money), then import it with from "
        '"a.pietto" import (type Money) or from "b.pietto" import (shape Money)'
    ]


def test_a_collect_read_gets_no_import_hint(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # Collect reads only a relation let of its own body (PIE-S2803), so no
    # import gives its relation, whether another module exports the name or
    # only declares it; a scalar read of the same name gets the hint.
    ghost = (
        "shape S:\n    id: Int\n    k = unique(id)\n"
        'source src: S = postgres.table("t")\n'
        "query ghost:\n    from src\n    select:\n        id\n"
    )

    def main(read: str) -> str:
        return (
            "shape Customer:\n    id: Int\n    k2 = unique(id)\n"
            'source customers: Customer = postgres.table("customers")\n'
            f"query p:\n    from customers\n    select:\n        id\n        {read}\n"
        )

    hinted = (
        "ghost is a query declared but not exported by a.pietto: export it "
        'there with export (query ghost), then import it with from "a.pietto" '
        "import (query ghost)"
    )
    for case, a, read, expected in (
        ("declared", ghost, "c = collect ghost", None),
        ("exported", "export (query ghost)\n" + ghost, "c = collect ghost", None),
        ("scalar", ghost, "c = scalar ghost.id", hinted),
    ):
        root = _configured_project(
            tmp_path / case, {"a.pietto": a, "main.pietto": main(read)}
        )
        assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
        assert [
            (item["code"], item["message"], item["suggestion"])
            for item in json.loads(capsys.readouterr().out)["diagnostics"]
        ] == [
            (
                "PIE-S2301",
                "Unknown relation: ghost"
                + ("" if expected is None else f"; {expected}"),
                expected,
            )
        ], case


def test_an_import_hint_names_no_module_that_imports_the_module(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # types.pietto imports q.pietto, and u.pietto imports types.pietto: an
    # import of either into q.pietto would close a cycle (PIE-S2703).
    sources = {
        "q.pietto": "export (shape Item)\nshape Item:\n    id: Int\n"
        "relationship Same(a: Order, b: Order): a.id == b.id\n",
        "types.pietto": 'from "q.pietto" import (shape Item)\n'
        "export (shape Order)\nshape Order:\n    id: Int\n",
        "u.pietto": 'from "types.pietto" import (shape Order)\nexport (shape Order)\n',
    }
    root = _configured_project(tmp_path / "cyclic", sources)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    assert [
        (item["code"], item["message"], item["suggestion"])
        for item in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [("PIE-S2604", "Unknown relationship parameter shape: Order", None)] * 2
    root = _configured_project(
        tmp_path / "acyclic",
        {**sources, "v.pietto": "shape Order:\n    id: Int\nexport (shape Order)\n"},
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    hint = (
        'Order is a shape exported by v.pietto: import it with from "v.pietto" '
        "import (shape Order)"
    )
    assert [
        (item["code"], item["message"], item["suggestion"])
        for item in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        (
            "PIE-S2604",
            f"Unknown relationship parameter shape: Order; {hint}",
            hint,
        )
    ] * 2


def test_an_import_hint_names_only_resolved_exports(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # An export that is refused, or a re-export whose own import fails, is no
    # export to import from, and a module that asks to export the name is not
    # told to export it.
    root = _configured_project(
        tmp_path,
        {
            "a.pietto": "shape Customer:\n    id: Int\nexport type Customer\n",
            "c.pietto": 'from "a.pietto" import (shape Customer)\nexport shape Customer\n',
            "b.pietto": "shape Row:\n    id: Int\n    c: Customer\n",
        },
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert [
        (item["code"], item["message"], item["location"]["path"])
        for item in diagnostics
    ] == [
        (
            "PIE-S2704",
            "Unknown export binding: type Customer; Customer is a shape",
            "a.pietto",
        ),
        (
            "PIE-S2705",
            'Imported declaration is private or not exported: shape Customer from "a.pietto"',
            "c.pietto",
        ),
        ("PIE-S2002", "Unknown type: Customer", "b.pietto"),
    ]


@pytest.mark.parametrize(
    ("sources", "expected"),
    (
        pytest.param(
            {
                # A duplicate export request is refused (PIE-S2704): only the
                # export that resolves is named.
                "t.pietto": "shape X:\n    id: Int\nexport shape X\nexport shape X\n",
                "u.pietto": "shape X:\n    id: Int\nexport shape X\n",
                "main.pietto": 'source s: X = postgres.table("s")\n',
            },
            [
                ("PIE-S2704", "Duplicate export request: shape X", "t.pietto"),
                (
                    "PIE-S2303",
                    "Unknown source shape: X; X is a shape exported by u.pietto:"
                    ' import it with from "u.pietto" import (shape X)',
                    "main.pietto",
                ),
            ],
            id="duplicate_export_request",
        ),
        pytest.param(
            {
                # The module declares the name as a relation: an import of the
                # shape would collide with it (PIE-S2706), so none is hinted.
                "u.pietto": "shape Customer:\n    id: Int\nexport shape Customer\n",
                "main.pietto": "shape L:\n    id: Int\n"
                'source Customer: L = postgres.table("c")\n'
                'source orders: Customer = postgres.table("o")\n',
            },
            [("PIE-S2303", "Unknown source shape: Customer", "main.pietto")],
            id="local_relation_of_the_name",
        ),
        pytest.param(
            {
                "u.pietto": "shape L:\n    id: Int\n"
                'source customers: L = postgres.table("c")\nexport source customers\n',
                "main.pietto": "shape customers:\n    id: Int\n"
                "query q:\n    from customers\n    select:\n        id\n",
            },
            [("PIE-S2301", "Unknown relation: customers", "main.pietto")],
            id="local_shape_of_the_name",
        ),
        pytest.param(
            {
                # The module imports a relation under the name: an import of
                # the shape would collide with that binding (PIE-S2706).
                "t.pietto": "shape Customer:\n    id: Int\nshape L:\n    id: Int\n"
                'source X: L = postgres.table("x")\n'
                "export (\n    shape Customer,\n    source X)\n",
                "main.pietto": 'from "t.pietto" import (source X as Customer)\n'
                'source s: Customer = postgres.table("s")\n',
            },
            [("PIE-S2303", "Unknown source shape: Customer", "main.pietto")],
            id="imported_relation_of_the_name",
        ),
        pytest.param(
            {
                "t.pietto": "shape R:\n    id: Int\nexport shape R\n",
                "u.pietto": "shape L:\n    id: Int\n"
                'source Customers: L = postgres.table("c")\n'
                "export source Customers\n",
                "main.pietto": 'from "t.pietto" import (shape R as Customers)\n'
                "query q:\n    from Customers\n    select:\n        id\n",
            },
            [("PIE-S2301", "Unknown relation: Customers", "main.pietto")],
            id="imported_shape_of_the_name",
        ),
    ),
)
def test_an_import_hint_names_only_an_import_that_binds(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    sources: dict[str, str],
    expected: list[tuple[str, str, str]],
) -> None:
    root = _configured_project(tmp_path, sources)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert [
        (item["code"], item["message"], item["location"]["path"])
        for item in diagnostics
    ] == expected


@pytest.mark.parametrize(
    ("sources", "expected"),
    (
        pytest.param(
            {
                "a.pietto": "shape Row:\n    id: Int\n    k: Missing\nexport shape Row\n",
                "b.pietto": 'from "a.pietto" import (shape Row)\n'
                'source s: Row = postgres.table("s")\n'
                "query q:\n    from s\n    select:\n        id\n",
            },
            [("PIE-S2002", "Unknown type: Missing", "a.pietto")],
            id="field_of_the_imported_shape",
        ),
        pytest.param(
            {
                "a.pietto": "shape Row:\n    id: Int\nexport (\n    shape Row,\n"
                "    shape Row)\n",
                "b.pietto": 'from "a.pietto" import (shape Row)\n'
                'source s: Row = postgres.table("s")\n'
                "query q:\n    from s\n    select:\n        id\n",
            },
            [("PIE-S2704", "Duplicate export request: shape Row", "a.pietto")],
            id="refused_export_of_the_shape",
        ),
        pytest.param(
            {
                "t.pietto": "shape X:\n    id: Int\nexport source X\n",
                "main.pietto": 'from "t.pietto" import (source X)\n'
                'source us: X = postgres.table("u")\n',
            },
            [
                (
                    "PIE-S2704",
                    "Unknown export binding: source X; X is a shape",
                    "t.pietto",
                )
            ],
            id="refused_relation_export_of_a_shape",
        ),
        pytest.param(
            {
                "t.pietto": "shape X:\n    id: Int\nexport source X\n",
                "main.pietto": 'from "t.pietto" import (source X)\n'
                "shape U:\n    v: X\n"
                'source su: U = postgres.table("u")\n'
                "query q:\n    from su\n    select:\n        v\n",
            },
            [
                (
                    "PIE-S2704",
                    "Unknown export binding: source X; X is a shape",
                    "t.pietto",
                )
            ],
            id="refused_export_of_a_field_type",
        ),
    ),
)
def test_a_source_stopped_by_an_error_of_another_module_adds_no_fallback(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    sources: dict[str, str],
    expected: list[tuple[str, str, str]],
) -> None:
    # As in one module: the source and its reader add no PIE-S2333 beside
    # the error that another module reports for the source's shape.
    root = _configured_project(tmp_path, sources)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert [
        (item["code"], item["message"], item["location"]["path"])
        for item in diagnostics
    ] == expected


def test_text_json_cli_remains_exact(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _configured_project(
        tmp_path,
        {
            "a.pietto": (
                'from "missing.pietto" import (\n'
                "    type Missing as Blocked)\n"
                "shape Bad:\n"
                "    value: Unknown\n"
                'source rows: MissingShape = postgres.table("rows")\n'
            )
        },
    )
    assert cli.main(["check", "--project", str(root)]) == 1
    text_result = capsys.readouterr()
    assert text_result.out == ""
    codes = ("PIE-S2701", "PIE-S2002", "PIE-S2303")
    assert [text_result.err.index(code) for code in codes] == sorted(
        text_result.err.index(code) for code in codes
    )
    # The source whose shape does not resolve reports only that.
    assert "PIE-S2333" not in text_result.err

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    document = json.loads(capsys.readouterr().out)
    assert tuple(document) == (
        "schema_version",
        "command",
        "mode",
        "ok",
        "project",
        "inputs",
        "diagnostics",
        "cli_errors",
        "result",
    )
    diagnostics = cast(list[dict[str, object]], document["diagnostics"])
    assert [item["code"] for item in diagnostics] == [
        "PIE-S2701",
        "PIE-S2002",
        "PIE-S2303",
    ]
    assert "module_type_source_resolutions" not in json.dumps(document)


def test_project_def_body_keeps_its_module_derive_named_concat(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A def body is inlined with its module's own callables in view: its
    `concat` call names the module's derive, at the call in the body, as in
    0.1.7."""
    root = _configured_project(
        tmp_path,
        {
            "m.pietto": (
                "shape Row:\n    id: Int\n    a: Text\n    b: Text\n"
                'source rows: Row = postgres.table("rows")\n'
                "derive concat(x: Text, y: Text) -> Text:\n    return x\n"
                "def wrap(x: Text) -> Text: return concat(x, x)\n"
                "query q:\n    from rows\n    select:\n        v = wrap(a)\n"
            ),
        },
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    assert [
        (
            item["code"],
            item["message"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        (
            "PIE-S2103",
            "Unknown function: concat; concat is a derive, which cannot be called; "
            "write a `def` instead",
            "m.pietto",
            8,
            35,
        )
    ]


_PRIVATE_SOURCES = (
    "shape S:\n    id: Int\n\n"
    'source customers: S = postgres.table("customers")\n'
    'source orders: S = postgres.table("orders")\n'
)
_PRIVATE_IMPORTS = (
    'from "a.pietto" import (\n    source customers,\n    source orders,\n)\n'
)
_PRIVATE = 'Imported declaration is private or not exported: source {} from "a.pietto"'


@pytest.mark.parametrize(
    ("sources", "expected"),
    (
        pytest.param(
            {
                "sources.pietto": (
                    'from "types.pietto" import (\n    shape Row,\n)\n'
                    'source rows: Row = postgres.table("rows")\n'
                    "export source rows\n"
                ),
                "queries.pietto": (
                    'from "sources.pietto" import (\n    source rows,\n)\n'
                    "query read:\n    from rows\n    select:\n        id\n"
                ),
            },
            [
                (
                    "PIE-S2701",
                    'Unresolved module import target: "types.pietto"',
                    "sources.pietto",
                    1,
                    6,
                )
            ],
            id="unresolved_import_then_readers",
        ),
        pytest.param(
            {
                "d.pietto": "shape X:\n    id: Int\nexport shape X\n",
                "b.pietto": 'from "d.pietto" import (\n    shape X,\n)\nexport shape X\n',
                "c.pietto": 'from "d.pietto" import (\n    shape X,\n)\nexport shape X\n',
                "a.pietto": (
                    'from "b.pietto" import (\n    shape X,\n)\n'
                    'from "c.pietto" import (\n    shape X,\n)\n'
                    'source s: X = postgres.table("s")\n'
                ),
            },
            [
                (
                    "PIE-S2706",
                    "Import binding name is ambiguous: X",
                    "a.pietto",
                    2,
                    11,
                )
            ],
            id="ambiguous_shape_import",
        ),
        pytest.param(
            {
                "a.pietto": _PRIVATE_SOURCES,
                "b.pietto": _PRIVATE_IMPORTS + "query q:\n    from orders\n"
                "    inner join customers on customers.id == orders.id\n"
                "    select:\n        orders.id\n",
            },
            [
                ("PIE-S2705", _PRIVATE.format("customers"), "b.pietto", 2, 12),
                ("PIE-S2705", _PRIVATE.format("orders"), "b.pietto", 3, 12),
            ],
            id="private_join_inputs",
        ),
        pytest.param(
            {
                "a.pietto": _PRIVATE_SOURCES,
                "b.pietto": _PRIVATE_IMPORTS
                + "query q:\n    union all customers, orders\n",
            },
            [
                ("PIE-S2705", _PRIVATE.format("customers"), "b.pietto", 2, 12),
                ("PIE-S2705", _PRIVATE.format("orders"), "b.pietto", 3, 12),
            ],
            id="private_set_operands",
        ),
        pytest.param(
            {
                "a.pietto": _PRIVATE_SOURCES,
                "b.pietto": 'from "a.pietto" import (\n    source customers,\n)\n'
                'shape T:\n    id: Int\nsource orders: T = postgres.table("o")\n'
                "query q_any:\n    from orders\n"
                "    where any(c.id == orders.id for c in customers)\n"
                "    select:\n        id\n"
                "query q_scalar:\n    let mx:\n        from customers\n"
                "        select:\n            m = max(id)\n    from orders\n"
                "    select:\n        id\n        top = scalar mx.m\n",
            },
            [("PIE-S2705", _PRIVATE.format("customers"), "b.pietto", 2, 12)],
            id="private_any_and_scalar_inputs",
        ),
        pytest.param(
            {
                "a.pietto": _PRIVATE_SOURCES + "export (\n    shape S,\n"
                "    source customers,\n    source orders)\n",
                "b.pietto": 'from "a.pietto" import (\n    shape S,\n'
                "    source orders,\n    source customers,\n)\n"
                'source customers: S = postgres.table("c2")\n'
                "relationship R(o: S, c: S): o.id == c.id\n"
                "query q:\n    from orders\n    let c = customers\n"
                "    inner join c on R(orders, c)\n    select:\n        orders.id\n",
            },
            [
                (
                    "PIE-S2706",
                    "Import binding collides with a local declaration: customers",
                    "b.pietto",
                    4,
                    12,
                )
            ],
            id="colliding_relationship_row_argument",
        ),
        pytest.param(
            {
                "a.pietto": _PRIVATE_SOURCES
                + "export (\n    shape S,\n    source customers,\n    source orders)\n",
                "b.pietto": 'from "a.pietto" import (\n    shape customers,\n'
                "    source orders,\n)\n"
                "query q:\n    from orders\n    let c = customers\n"
                "    inner join c on c.id == orders.id\n    select:\n        orders.id\n",
                "z.pietto": "type Money = Decimal(70, 2)\n",
            },
            [
                (
                    "PIE-S2705",
                    "Imported declaration has another kind: shape customers from "
                    '"a.pietto" is a source; write source customers',
                    "b.pietto",
                    2,
                    11,
                ),
                (
                    "PIE-S2004",
                    "Decimal precision must be an integer from 1 to 65",
                    "z.pietto",
                    1,
                    14,
                ),
            ],
            id="relation_imported_with_another_kind",
        ),
        pytest.param(
            {
                "a.pietto": _PRIVATE_SOURCES
                + "export (\n    source customers,\n    source orders)\n",
                "b.pietto": 'from "a.pietto" import (\n    shape S,\n'
                "    source customers,\n    source orders,\n)\n"
                "relationship R(o: S, c: S): o.id == c.id\n"
                "query q_join:\n    from orders\n    let c = customers\n"
                "    inner join c on R(orders, c)\n    select:\n        orders.id\n"
                "query q_any:\n    from orders\n"
                "    where any(R(orders, c) for c in customers)\n"
                "    select:\n        id\n",
            },
            [
                (
                    "PIE-S2705",
                    'Imported declaration is private or not exported: shape S from "a.pietto"',
                    "b.pietto",
                    2,
                    11,
                )
            ],
            id="relationship_shape_import_fails",
        ),
        pytest.param(
            {
                # The target also has the requested kind, privately: the
                # module never imported the relation, whose read is unknown.
                # An import of the source would collide with the failing
                # import's binding (PIE-S2706), so none is hinted.
                "a.pietto": "shape customers:\n    id: Int\n"
                'source customers: customers = postgres.table("customers")\n'
                "export source customers\n",
                "b.pietto": 'from "a.pietto" import (shape customers)\n'
                "query q:\n    from customers\n    select:\n        id\n",
            },
            [
                (
                    "PIE-S2705",
                    "Imported declaration is private or not exported: shape customers "
                    'from "a.pietto"',
                    "b.pietto",
                    1,
                    31,
                ),
                ("PIE-S2301", "Unknown relation: customers", "b.pietto", 3, 5),
            ],
            id="private_kind_import_beside_an_exported_relation",
        ),
        pytest.param(
            {
                # The target has the name as another type kind and as a
                # relation: the import asked for a type, not the relation,
                # and binds the name, so no second import is hinted.
                "a.pietto": "shape customers:\n    id: Int\n"
                'source customers: customers = postgres.table("customers")\n'
                "export (\n    shape customers,\n    source customers)\n",
                "b.pietto": 'from "a.pietto" import (type customers)\n'
                "query q:\n    from customers\n    select:\n        id\n",
            },
            [
                (
                    "PIE-S2705",
                    "Imported declaration has another kind: type customers from "
                    '"a.pietto" is a shape and a source',
                    "b.pietto",
                    1,
                    30,
                ),
                ("PIE-S2301", "Unknown relation: customers", "b.pietto", 3, 5),
            ],
            id="type_import_of_another_type_kind_beside_a_relation",
        ),
        pytest.param(
            {
                # The target has each name only as a type: every type use of
                # it follows the import's error, at a shape field, a source
                # shape and a constraint or derive signature alike.
                "a.pietto": "enum Status:\n    active\n    closed\n"
                "type Money = Decimal(10, 2)\n"
                "export (\n    enum Status,\n    type Money)\n",
                "b.pietto": 'from "a.pietto" import (source Status, query Money)\n'
                "constraint Act(s: Status) -> Bool:\n    return s == Status.active\n"
                "derive Dbl(m: Money) -> Money:\n    return m + m\n"
                "shape T:\n    id: Int\n    st: Status\n    m: Money\n"
                'source ts: Status = postgres.table("ts")\n',
            },
            [
                (
                    "PIE-S2705",
                    "Imported declaration has another kind: source Status from "
                    '"a.pietto" is an enum; write enum Status',
                    "b.pietto",
                    1,
                    32,
                ),
                (
                    "PIE-S2705",
                    "Imported declaration has another kind: query Money from "
                    '"a.pietto" is a type; write type Money',
                    "b.pietto",
                    1,
                    46,
                ),
            ],
            id="relation_kind_import_of_a_type",
        ),
        pytest.param(
            {
                # The import fails in the relation namespace only: no type of
                # that name is imported, and each type use of the name is
                # unknown, at a shape field and a constraint signature alike,
                # as in a single file.
                "a.pietto": _PRIVATE_SOURCES + "export (\n    shape S)\n",
                "b.pietto": 'from "a.pietto" import (source customers)\n'
                "constraint Act(c: customers) -> Bool:\n    return c == c\n"
                "shape T:\n    id: Int\n    c: customers\n",
            },
            [
                (
                    "PIE-S2705",
                    _PRIVATE.format("customers"),
                    "b.pietto",
                    1,
                    32,
                ),
                ("PIE-S2002", "Unknown type: customers", "b.pietto", 6, 8),
                ("PIE-S2002", "Unknown type: customers", "b.pietto", 2, 19),
            ],
            id="failed_relation_import_beside_an_unknown_type",
        ),
        *(
            pytest.param(
                {
                    # The relation-kind import of a shape also collides: the
                    # collision is reported in place of its own error, and the
                    # type use of the name follows it.
                    "a.pietto": "shape Customer:\n    id: Int\nexport (\n"
                    "    shape Customer)\n",
                    "b.pietto": imports + "shape T:\n    c: Customer\n" + local,
                },
                [("PIE-S2706", message, "b.pietto", 1, column)],
                id=f"relation_kind_import_of_a_type_that_collides_{case}",
            )
            for case, imports, local, message, column in (
                (
                    "in_one_statement",
                    'from "a.pietto" import (source Customer, source Customer)\n',
                    "",
                    "Import binding name is ambiguous: Customer",
                    32,
                ),
                (
                    "across_statements",
                    'from "a.pietto" import (source Customer)\n'
                    'from "a.pietto" import (query Customer)\n',
                    "",
                    "Import binding name is ambiguous: Customer",
                    32,
                ),
                (
                    "with_a_local_relation",
                    'from "a.pietto" import (table Customer)\n',
                    "query Customer:\n    from ts\n    select:\n        c\n"
                    'source ts: T = postgres.table("ts")\n',
                    "Import binding collides with a local declaration: Customer",
                    31,
                ),
            )
        ),
    ),
)
def test_a_module_error_is_reported_without_follow_on_completion_diagnostics(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    sources: dict[str, str],
    expected: list[tuple[str, str, str, int, int]],
) -> None:
    # A relation that a reported module error stops reports nothing more: no
    # PIE-S2333 at a source, its reader or a downstream module, no JOIN that
    # says its input is unavailable and no temporary admission text that asks
    # for the EXPLICIT_MODULES project this already is.
    root = _configured_project(tmp_path, sources)
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert [
        (
            item["code"],
            item["message"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in diagnostics
    ] == expected
