from __future__ import annotations

import json
from pathlib import Path

import pytest

import pietto.cli as cli


@pytest.mark.parametrize("schema_version", (1, 2))
def test_a_legacy_flat_join_on_names_the_schema_version_that_checks_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], schema_version: int
) -> None:
    """A schema_version = 1 project has no JOIN in the current syntax: each
    JOIN `on`, a relationship call or another condition, is PIE-S2334 at the
    `on`, once, naming the way out; schema_version = 2 checks the file."""
    root = _project_root(tmp_path, include=("*.pietto",))
    config = root / "pietto.toml"
    config.write_text(
        config.read_text(encoding="utf-8").replace(
            "schema_version = 1", f"schema_version = {schema_version}"
        ),
        encoding="utf-8",
    )
    _write(
        root,
        "joins.pietto",
        "shape Order:\n    id: Int\n    customer_id: Int | None\n"
        "shape Customer:\n    id: Int\n    name: Text\n"
        'source orders: Order = postgres.table("orders")\n'
        'source customers: Customer = postgres.table("customers")\n'
        "relationship order_customer(o: Order, c: Customer): o.customer_id == c.id\n"
        "query by_call:\n    from orders\n    let customer = customers\n"
        "    inner join customer on order_customer(orders, customer)\n"
        "    select:\n        name = customer.name\n"
        "query by_condition:\n    from orders\n"
        "    left join customers on orders.customer_id == customers.id\n"
        "    select:\n        name = customers.name\n",
    )

    code = cli.main(["check", "--project", str(root), "--format", "json"])

    diagnostics = [
        (d["code"], d["message"], d["location"])
        for d in json.loads(capsys.readouterr().out)["diagnostics"]
    ]
    if schema_version == 2:
        assert (code, diagnostics) == (0, [])
        return
    tail = ": a schema_version = 1 project has no JOIN in the current syntax; "
    tail += "set schema_version = 2 to check it."
    assert (code, diagnostics) == (
        1,
        [
            (
                "PIE-S2334",
                f"JOIN {binding}{tail}",
                {
                    "path": "joins.pietto",
                    "line": line,
                    "column": 25,
                    "end_line": line,
                    "end_column": end_column,
                },
            )
            for binding, line, end_column in (
                ("customer", 13, 60),
                ("customers", 18, 62),
            )
        ],
    )


def _project_root(
    tmp_path: Path,
    *,
    include: tuple[str, ...],
    exclude: tuple[str, ...] = (),
) -> Path:
    root = tmp_path / "project"
    root.mkdir(parents=True)
    config_text = (
        "schema_version = 1\n\n"
        "[sources]\n"
        f"include = {_toml_array(include)}\n"
        f"exclude = {_toml_array(exclude)}\n"
    )
    (root / "pietto.toml").write_text(config_text, encoding="utf-8")
    return root


def _toml_array(values: tuple[str, ...]) -> str:
    return "[" + ", ".join(json.dumps(value) for value in values) + "]"


def _write(root: Path, relative_path: str, source: str) -> Path:
    path = root / relative_path
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(source, encoding="utf-8")
    return path
