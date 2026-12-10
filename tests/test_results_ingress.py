"""Inert ingress/delegation checks; real CPU carriers run in the installed probe."""

import _pietto_results_product as probe


def test_current_exact_manifest_and_layout_arithmetic():
    assert len(probe.CASES) == len(set(probe.CASES))
    assert probe.CASES[84:92] == probe.INGRESS_GROUPS
    assert "project_result_ingress" in probe.PRODUCTS
    assert probe.INGRESS_USAGES == {
        "values": (630, 528),
        "empty": (12, 12),
        "null": (321, 274),
        "first_null": (778, 659),
    }
    expected = probe.ingress_stream_expected(
        probe.READER_LAYOUTS["uneven"], probe.finite_expected()["rows"]
    )
    assert expected["charge"] == 1584
    assert expected["chunks"] == [1, 2, 1]
    assert expected["pre_read"] == 0
