"""Arrow-free Text authority/Unicode witnesses; installed probe owns real buffers."""

import pytest

import _pietto_results_product as probe


def test_external_text_oracle_discriminates_valid_substitutions():
    for bits in (32, 64):
        for column, row, value in (
            (0, 6, "é"),
            (0, 8, "x"),
            (0, 2, "a"),
            (1, 0, ""),
            (0, 1, "b"),
        ):
            expected = probe.text_expected(bits)
            probe.text_value_oracle(expected, bits)
            expected["columns"][column][row] = value
            with pytest.raises(ValueError, match="correspondence"):
                probe.text_value_oracle(expected, bits)
