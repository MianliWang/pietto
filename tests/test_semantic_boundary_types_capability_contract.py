from __future__ import annotations

from _pietto_semantic_public import check, output_types


def test_boundary_type_count_capabilities_remain_fail_closed() -> None:
    for type_name, field_name, expected_code in (
        ("Any", "anything", "PIE-S2314"),
        ("Json", "payload", None),
        ("Bytes", "raw", None),
        ("UUID", "identifier", None),
    ):
        source = (
            "shape Row:\n"
            f"    {field_name}: {type_name} | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table totals:\n"
            "    from rows\n"
            "    select:\n"
            f"        total = count({field_name})\n"
        )
        diagnostics = check(source)

        if expected_code is None:
            assert diagnostics == ()
            assert output_types(source, "totals")["total"] == ("Int", "non_null")
        else:
            assert [
                diagnostic.code
                for diagnostic in diagnostics
                if diagnostic.severity == "error"
            ] == [expected_code]
