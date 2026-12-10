"""The installed package ships the vocabulary export (the byte check is `gen_vocabulary.py --check`)."""

from __future__ import annotations

import importlib.resources
from pathlib import Path

EXPORT = Path(__file__).resolve().parents[1] / "grammar" / "vocabulary.json"


def test_installed_package_ships_the_vocabulary_export() -> None:
    # Read as the extension reads it: the installed package's copy, from either build entry.
    shipped = importlib.resources.files("pietto").joinpath("vocabulary.json")

    assert shipped.read_bytes() == EXPORT.read_bytes()
