"""Generate the vocabulary export that the VS Code extension's sync script reads.

    uv run python scripts/gen_vocabulary.py [--check]

Writes ``grammar/vocabulary.json``, and the same bytes to
``src/pietto/vocabulary.json``, the copy that both build entries ship and that
the extension reads through ``importlib.resources``. Its sources are
``pietto.generated``, which ANTLR generates from ``grammar/Pietto.g4``
(``make generate-parser``), and the semantic catalogs. ``lexer`` and
``parser`` hold the generated classes' ``symbolicNames`` and ``literalNames``,
and ``parser`` its ``ruleNames``, as they are: a token's type is its index in
``symbolicNames``, the parser's adding ``INDENT``, ``DEDENT`` and
``CONSTANT_NAME``, while the lexer's ``literalNames`` lists only the tokens of
one literal, so from ``TRUE`` on its index is not a token type. ``builtins``
holds, sorted, the scalar functions of the closed signature catalog and the
special ones, the built-in type names, the aggregates and group tests that
``semantic_aggregate_call_name`` admits, and the window functions. ``--check``
writes nothing and fails unless the tracked files have exactly the generated
bytes.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

from pietto.generated.PiettoLexer import PiettoLexer
from pietto.generated.PiettoParser import PiettoParser
from pietto.semantic import aggregates, catalog, window_semantics

REPO_ROOT = Path(__file__).resolve().parents[1]
EXPORTS = (Path("grammar/vocabulary.json"), Path("src/pietto/vocabulary.json"))


def vocabulary() -> str:
    document = {
        "schema": "pietto.vocabulary.v1",
        "lexer": {
            "symbolicNames": list(PiettoLexer.symbolicNames),
            "literalNames": list(PiettoLexer.literalNames),
        },
        "parser": {
            "symbolicNames": list(PiettoParser.symbolicNames),
            "literalNames": list(PiettoParser.literalNames),
            "ruleNames": list(PiettoParser.ruleNames),
        },
        "builtins": {
            "functions": sorted(catalog.BUILTIN_FUNCTIONS),
            "specialFunctions": sorted(catalog.SPECIAL_BUILTIN_FUNCTION_NAMES),
            "types": sorted(catalog.BUILTIN_TYPE_NAMES),
            "aggregates": sorted(aggregates.SEMANTIC_AGGREGATE_NAMES),
            "groupTestAggregates": sorted(aggregates.GROUP_TEST_AGGREGATE_NAMES),
            "windowFunctions": sorted(window_semantics.WINDOW_FUNCTION_NAMES),
        },
    }
    return json.dumps(document, indent=2) + "\n"


def main(argv: list[str]) -> int:
    if argv not in ([], ["--check"]):
        raise SystemExit("usage: gen_vocabulary.py [--check]")
    data = vocabulary().encode("utf-8")
    status = 0
    for export in EXPORTS:
        target = REPO_ROOT / export
        if not argv:
            target.write_bytes(data)
            print(f"[vocabulary] wrote {export}")
        elif not target.is_file() or target.read_bytes() != data:
            print(
                f"[vocabulary] error: {export} differs from its generation",
                file=sys.stderr,
            )
            status = 1
        else:
            print(f"[vocabulary] verified {export} byte-for-byte")
    return status


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
