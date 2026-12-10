"""Parsing: ``parse_source(source)`` and its ``.diagnostics`` (R-L5-2)."""

from __future__ import annotations


def parse_source(source: str, *, path: object = None) -> object:
    """Parse ``source``; the result's ``diagnostics`` are the public surface."""

    # shortcut: lane l5parseapi's native entry and glue replace this module; until then a
    # parse is refused rather than run by a Python implementation.
    raise NotImplementedError("pietto.parser_api.parse_source awaits lane l5parseapi")
