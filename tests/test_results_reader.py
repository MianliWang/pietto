"""Arrow-free declaration/inventory checks; real pulls run in installed consumers."""

import _pietto_results_product as probe


def test_frozen_reader_manifests_and_independent_layout_arithmetic():
    assert len(probe.CASES) == len(set(probe.CASES))
    assert tuple(probe.CASES[64:74]) == probe.READER_GROUPS
    assert "project_result_reader" in probe.PRODUCTS
    assert probe.reader_expected(probe.READER_LAYOUTS["whole"])["charge"] == 630
    assert probe.reader_expected(probe.READER_LAYOUTS["uneven"])["charge"] == 1584
    assert (
        probe.reader_expected(probe.READER_LAYOUTS["empty_interleaved"])["charge"]
        == 1620
    )
