"""Bounded table-function inputs of explicit-module projects: admission and identity.

`from generate_series(start, stop, step) as n` is its own zero-input relation.
Its call, binding, one-column row schema, closed function identity and effects
evidence are kept apart: `n` names the rows and their only `Int`
column inside the body that wrote it and is never looked up as a relation name.
The three arguments are fixed int64 literals, the step is not zero and the
static row count is at most 1,048,576; every rejected shape has its own
deterministic diagnostic at the authored span.
"""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path

import pytest

from pietto import cli

HEAD = """shape Row:
    id: Int
source lhs: Row = postgres.table("lhs")
"""
NOT_A_FIXED_INTEGER = (
    "generate_series arguments are fixed non-null Int literals within the signed "
    "64-bit range, not parameters or expressions."
)
NOT_ADMITTED = "Only generate_series(Int, Int, Int) is an admitted table function."
CONFIG = 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
# A PostgreSQL emission contract with no sources: selection fails before any source is read.
SOURCELESS_CONTRACT = {
    "environment": [
        {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
        {"key": "operator_environment", "scope": "statement", "value": "builtin_only"},
        {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"},
    ],
    "format": "pietto.emission-contract.v1",
    "sources": [],
    "target": {"family": "postgres", "release": "18.6"},
}


def _write(tmp_path: Path, body: str, config: str = CONFIG) -> Path:
    tmp_path.mkdir(parents=True, exist_ok=True)
    (tmp_path / "pietto.toml").write_text(config)
    (tmp_path / "main.pietto").write_text(HEAD + body)
    return tmp_path


def _cli(*arguments: str) -> tuple[int, dict]:
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = cli.main([*arguments, "--format", "json"])
    return code, json.loads(out.getvalue())


def _diagnostics(document: dict) -> list[tuple[str, str, int, int, int, int]]:
    return [
        (
            d["code"],
            d["message"],
            d["location"]["line"],
            d["location"]["column"],
            d["location"]["end_line"],
            d["location"]["end_column"],
        )
        for d in document["diagnostics"]
    ]


def _check(tmp_path: Path, body: str, *, config: str = CONFIG):
    code, document = _cli("check", "--project", str(_write(tmp_path, body, config)))
    return code, _diagnostics(document)


def _series(arguments: str, binding: str = "n") -> str:
    return (
        f"query q:\n    from generate_series({arguments}) as {binding}\n"
        f"    select:\n        {binding}\n"
    )


# A body's own error is reported alone: the query that reads it follows it.
# A body that the query cannot read yet is the query's own PIE-S2333.
FOLLOW_ON = ("PIE-S2333", "Project relation semantic completion is unavailable: q")
DIAGNOSTICS = {
    "other_function": (
        _series("1, 3, 1").replace("generate_series", "generate_seriez"),
        [("PIE-S2373", NOT_ADMITTED, 5, 10, 5, 25)],
    ),
    "too_few_arguments": (
        _series("1, 3"),
        [
            (
                "PIE-S2374",
                "generate_series takes exactly 3 arguments, not 2.",
                5,
                10,
                5,
                31,
            ),
        ],
    ),
    "no_arguments": (
        _series(""),
        [
            (
                "PIE-S2374",
                "generate_series takes exactly 3 arguments, not 0.",
                5,
                10,
                5,
                27,
            ),
        ],
    ),
    # NULL, a Float overload, a name or parameter: each argument at its span.
    "null_float_name": (
        _series("None, 1.5, x"),
        [
            ("PIE-S2375", NOT_A_FIXED_INTEGER, 5, 26, 5, 30),
            ("PIE-S2375", NOT_A_FIXED_INTEGER, 5, 32, 5, 35),
            ("PIE-S2375", NOT_A_FIXED_INTEGER, 5, 37, 5, 38),
        ],
    ),
    "expressions": (
        _series('1 + 1, True, "3"'),
        [
            ("PIE-S2375", NOT_A_FIXED_INTEGER, 5, 26, 5, 31),
            ("PIE-S2375", NOT_A_FIXED_INTEGER, 5, 33, 5, 37),
            ("PIE-S2375", NOT_A_FIXED_INTEGER, 5, 39, 5, 42),
        ],
    ),
    "int64_overflow": (
        _series("9223372036854775808, 1, 1"),
        [
            ("PIE-S2375", NOT_A_FIXED_INTEGER, 5, 26, 5, 45),
        ],
    ),
    # The step and the bound are derived only from three valid arguments.
    "invalid_argument_and_zero_step": (
        _series("None, 3, 0"),
        [
            ("PIE-S2375", NOT_A_FIXED_INTEGER, 5, 26, 5, 30),
        ],
    ),
    # As for a VALUES upstream, aggregating directly over the input waits.
    "aggregated": (
        "query q:\n    from generate_series(1, 3, 1) as n\n    select:\n"
        "        c = count()\n",
        [(*FOLLOW_ON, 4, 1, 7, 20)],
    ),
    "grouped": (
        "query q:\n    from generate_series(1, 3, 1) as n\n    group by:\n"
        "        n\n    select:\n        n\n        c = count()\n",
        [(*FOLLOW_ON, 4, 1, 10, 20)],
    ),
    "zero_step": (
        _series("1, 3, 0"),
        [
            ("PIE-S2376", "generate_series step cannot be zero.", 5, 32, 5, 33),
        ],
    ),
    "above_the_bound": (
        _series("1, 1048577, 1"),
        [
            (
                "PIE-S2377",
                "generate_series produces 1048577 rows; at most 1048576 are allowed.",
                5,
                10,
                5,
                40,
            ),
        ],
    ),
    "descending_above_the_bound": (
        _series("0, -1048576, -1"),
        [
            (
                "PIE-S2377",
                "generate_series produces 1048577 rows; at most 1048576 are allowed.",
                5,
                10,
                5,
                42,
            ),
        ],
    ),
    # Every body is analyzed on its own, in source order.
    "two_bodies": (
        _series("1, 3, 0")
        + "query r:\n    from generate_seriez(1) as m\n    select:\n        m\n",
        [
            ("PIE-S2376", "generate_series step cannot be zero.", 5, 32, 5, 33),
            ("PIE-S2373", NOT_ADMITTED, 9, 10, 9, 25),
        ],
    ),
    # A let named like a body's function binding shares its scope, as with a
    # JOIN binding: no winner, and the let then resolves to nothing.
    "let_named_like_the_binding": (
        "query q:\n    let n:\n        from lhs\n        select:\n            id\n"
        "    from generate_series(1, 3, 1) as n\n    select:\n        n\n",
        [
            (
                "PIE-S2001",
                "Duplicate symbol name in relation namespace: n",
                5,
                5,
                8,
                15,
            )
        ],
    ),
    "unknown_field": (
        _series("1, 3, 1").replace("        n\n", "        m\n"),
        [("PIE-S2102", "Unknown field: m", 7, 9, 7, 10)],
    ),
}


@pytest.mark.parametrize("case", sorted(DIAGNOSTICS))
def test_each_rejected_table_function_shape_has_its_own_diagnostic(
    tmp_path: Path, case: str
) -> None:
    body, expected = DIAGNOSTICS[case]
    assert _check(tmp_path, body) == (1, expected)


@pytest.mark.parametrize(
    ("name", "expected"),
    (
        ("q", (0, "VERIFIED", None, [])),
        # A binding names rows inside its body only; it is never an owner.
        (
            "k",
            (
                2,
                "INPUT_REJECTED",
                [
                    {
                        "kind": "emission_selector",
                        "message": "main.pietto declares no query named by --name;"
                        " its queries: q.",
                        "path": None,
                    }
                ],
                [],
            ),
        ),
    ),
)
def test_only_declarations_are_selectable(
    tmp_path: Path, name: str, expected: tuple[object, ...]
) -> None:
    root = _write(tmp_path, _series("1, 3, 1", "k"))
    (root / "contract.json").write_text(json.dumps(SOURCELESS_CONTRACT))
    code, document = _cli(
        "emit-sql",
        "--project",
        str(root),
        "--module",
        "main.pietto",
        "--kind",
        "query",
        "--name",
        name,
        "--dialect",
        "postgres",
        "--emission-contract",
        "contract.json",
    )
    assert (
        code,
        document["status"],
        document.get("cli_errors"),
        _diagnostics(document),
    ) == expected


@pytest.mark.parametrize("schema_version", (1, 2))
def test_table_functions_are_available_only_in_explicit_module_projects(
    tmp_path: Path, schema_version: int
) -> None:
    config = CONFIG.replace("schema_version = 2", f"schema_version = {schema_version}")
    code, diagnostics = _check(tmp_path, _series("1, 3, 1"), config=config)
    if schema_version == 2:
        assert (code, diagnostics) == (0, [])
    else:
        assert (code, diagnostics) == (
            1,
            [
                (
                    "PIE-S2352",
                    "Table-function FROM inputs are available only in "
                    "EXPLICIT_MODULES projects (schema version 2).",
                    5,
                    5,
                    5,
                    39,
                )
            ],
        )


@pytest.mark.parametrize(
    "command", (("check",), ("emit-sql", "--dialect", "postgres"), ("explain",))
)
def test_single_file_commands_keep_the_pre_admission_gate(
    tmp_path: Path, command: tuple[str, ...]
) -> None:
    path = tmp_path / "single.pietto"
    path.write_text(HEAD + _series("1, 3, 1"))
    code, document = _cli(command[0], str(path), *command[1:])
    assert (code, _diagnostics(document)) == (
        1,
        [
            (
                "PIE-S2352",
                "Table-function FROM inputs are available only in "
                "EXPLICIT_MODULES projects (schema version 2).",
                5,
                5,
                5,
                39,
            )
        ],
    )
