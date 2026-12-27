from __future__ import annotations

from _pietto_semantic_expressions import diagnostics, expression_facts, run_json


def test_expression_nullability_rules_preserve_current_behavior() -> None:
    for expression, type_name, nullability in (
        ("True", "Bool", "non_null"),
        ('"text"', "Text", "non_null"),
        ("1", "Int", "non_null"),
        ("1.5", "Decimal", "non_null"),
        ("Float(1.5)", "Float", "non_null"),
        ("+amount", "Int", "non_null"),
        ("-weight", "Float", "nullable"),
        ("amount + tax", "Int", "non_null"),
        ("amount - tax", "Int", "non_null"),
        ("amount * tax", "Int", "non_null"),
        ("amount % tax", "Int", "nullable"),
        ("active and active", "Bool", "non_null"),
        ("active or active", "Bool", "non_null"),
        ("amount > tax", "Bool", "non_null"),
        ("1 <= amount <= 10", "Bool", "non_null"),
        ("amount is None", "Bool", "non_null"),
        ("amount is not None", "Bool", "non_null"),
        ("lower(status)", "Text", "non_null"),
        ("len(status)", "Int", "non_null"),
        ('matches(status, "ok")', "Bool", "unknown"),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "known"
        assert value.resolved_type.kind == "builtin"
        assert value.resolved_type.name == type_name
        assert value.nullability == nullability
        assert diagnostics == ()


def test_declared_types_have_two_states_and_only_shapeless_fields_stay_unknown() -> (
    None
):
    source = (
        "shape Order:\n"
        "    id: Int\n"
        "    customer_id: Int\n"
        "shape Customer:\n"
        "    id: Int\n"
        "    name: Text\n"
        "    note: Text | None\n"
        'source orders: Order = postgres.table("orders")\n'
        'source customers: Customer = postgres.table("customers")\n'
        'source raw = postgres.table("raw")\n'
        "query joined:\n"
        "    from orders\n"
        "    let buyer = customers\n"
        "    left join buyer on buyer.id == orders.customer_id\n"
        "    select:\n"
        "        order_id = orders.id\n"
        "        name = buyer.name\n"
        "        note = buyer.note\n"
        "query unshaped:\n"
        "    from raw\n"
        "    select:\n"
        "        x = raw.x\n"
    )
    found = diagnostics(source, "--check-mode", "strict")
    # Explain needs IR, which neither a shapeless source (PIE-I1000) nor a
    # single-file JOIN relation has: it reads the shaped sources through a plain
    # query. The LEFT JOIN's null-extension of a bare field is public as
    # PIE-S2383 (test_semantic_null_warnings).
    shaped = source[: source.index("source raw = ")] + (
        "query listed:\n"
        "    from customers\n"
        "    select:\n"
        "        name = customers.name\n"
        "        note = customers.note\n"
    )
    metadata = run_json("explain", shaped)["metadata"]

    # Bare types report no implicit-nullability diagnostic in any mode.
    assert [(item.code, item.location.line) for item in found] == [("PIE-S2303", 10)]
    sources = {
        entry["name"]: {
            field["name"]: field["nullability"] for field in entry["schema"]["fields"]
        }
        for entry in metadata["sources"]
    }
    assert sources == {
        "orders": {
            "id": "non_null",
            "customer_id": "non_null",
        },
        "customers": {
            "id": "non_null",
            "name": "non_null",
            "note": "nullable",
        },
    }
    relations = {
        entry["name"]: {
            field["name"]: field["nullability"]
            for field in entry["output_schema"]["fields"]
        }
        for entry in metadata["relations"]
    }
    assert relations == {"listed": {"name": "non_null", "note": "nullable"}}
