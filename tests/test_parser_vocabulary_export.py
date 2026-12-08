"""The vocabulary export equals what the sync script's `0.2.x` tool contract answers."""

from __future__ import annotations

import importlib.resources
import importlib.util
import json
import re
from pathlib import Path
from typing import Any

from pietto.generated.PiettoLexer import PiettoLexer
from pietto.generated.PiettoParser import PiettoParser
from pietto.semantic import aggregates, catalog, window_semantics

REPO_ROOT = Path(__file__).resolve().parents[1]
EXPORT = REPO_ROOT / "grammar" / "vocabulary.json"
# The token types the contract names beside the keyword rules' (docs/editor-lsp.md).
LEXER_TYPES = (
    "NEWLINE",
    "LPAREN",
    "RPAREN",
    "WINDOW",
    "COLON",
    "IDENTIFIER",
    "ASSIGN",
    "STRING",
    "UNTERMINATED_STRING",
    "NUMBER",
)
PARSER_TYPES = ("INDENT", "DEDENT", "CONSTANT_NAME")
PARSER_RULES = ("script", "identifier", "softKeyword", "typeArgumentName")


def _export() -> dict[str, Any]:
    return json.loads(EXPORT.read_text(encoding="utf-8"))


def test_vocabulary_export_is_its_generation() -> None:
    spec = importlib.util.spec_from_file_location(
        "gen_vocabulary", REPO_ROOT / "scripts" / "gen_vocabulary.py"
    )
    assert spec is not None and spec.loader is not None
    generator = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(generator)

    data = generator.vocabulary().encode("utf-8")
    for export in generator.EXPORTS:
        assert (REPO_ROOT / export).read_bytes() == data, export


def test_installed_package_ships_the_vocabulary_export() -> None:
    # Read as the extension reads it: the installed package's copy, from either build entry.
    shipped = importlib.resources.files("pietto").joinpath("vocabulary.json")

    assert shipped.read_bytes() == EXPORT.read_bytes()


def test_vocabulary_export_answers_the_generated_names() -> None:
    lexer, parser = _export()["lexer"], _export()["parser"]
    grammar = (REPO_ROOT / "grammar" / "Pietto.g4").read_text(encoding="utf-8")
    # The lexer rules whose spellings are all words of letters, read as the script reads them.
    keywords = [
        name
        for name, body in re.findall(
            r"^([A-Z][A-Z_0-9]*)\s*:\s*(.*?)\s*;", grammar, re.MULTILINE | re.DOTALL
        )
        if re.fullmatch(r"'[A-Za-z]+'(\s*\|\s*'[A-Za-z]+')*", body)
    ]

    assert lexer["symbolicNames"] == list(PiettoLexer.symbolicNames)
    assert lexer["literalNames"] == list(PiettoLexer.literalNames)
    assert parser["symbolicNames"] == list(PiettoParser.symbolicNames)
    assert parser["literalNames"] == list(PiettoParser.literalNames)
    assert parser["ruleNames"] == list(PiettoParser.ruleNames)
    assert {"WINDOW", "TRUE", "NONE"} <= set(keywords)
    for name in (*keywords, *LEXER_TYPES):
        assert lexer["symbolicNames"].index(name) == getattr(PiettoLexer, name), name
    for name in PARSER_TYPES:
        assert name not in lexer["symbolicNames"], name
        assert parser["symbolicNames"].index(name) == getattr(PiettoParser, name), name
    for rule in PARSER_RULES:
        index = parser["ruleNames"].index(rule)
        context = getattr(PiettoParser, rule[0].upper() + rule[1:] + "Context")
        assert callable(getattr(PiettoParser, rule)), rule
        assert getattr(PiettoParser, f"RULE_{rule}") == index, rule
        assert context(None).getRuleIndex() == index, rule


def test_vocabulary_export_answers_the_builtin_names() -> None:
    builtins = _export()["builtins"]
    catalog_text = (REPO_ROOT / "src/pietto/semantic/catalog.py").read_text(
        encoding="utf-8"
    )

    assert builtins == {
        "functions": sorted(catalog.BUILTIN_FUNCTIONS),
        "specialFunctions": sorted(catalog.SPECIAL_BUILTIN_FUNCTION_NAMES),
        "types": sorted(catalog.BUILTIN_TYPE_NAMES),
        "aggregates": sorted(aggregates.SEMANTIC_AGGREGATE_NAMES),
        "groupTestAggregates": sorted(aggregates.GROUP_TEST_AGGREGATE_NAMES),
        "windowFunctions": sorted(window_semantics.WINDOW_FUNCTION_NAMES),
    }
    # Every `BuiltinFunction(...)` call that names its function, which the
    # script reads as text, names one of the export's functions.
    named = set(re.findall(r'BuiltinFunction\("(\w+)"', catalog_text))
    assert named == {*builtins["functions"], "now"}
    assert "now" in builtins["specialFunctions"]
