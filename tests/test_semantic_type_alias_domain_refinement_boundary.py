from __future__ import annotations

from pathlib import Path

import _pietto_cli_public as cli

ALIAS_SOURCE = (
    "type Email = Text\n"
    "type WorkEmail = Email\n"
    "shape User:\n"
    "    email: WorkEmail | None\n"
    'source users: User = postgres.table("users")\n'
    "table projected:\n"
    "    from users\n"
    "    select:\n"
    "        email\n"
    "        alias_email = email\n"
)


def _error_codes(tmp_path: Path, source: str) -> list[str]:
    diagnostics = cli.check(tmp_path, source).json["diagnostics"]
    return [d["code"] for d in diagnostics if d["severity"] == "error"]


def _metadata(tmp_path: Path, source: str) -> dict:
    cli.source(tmp_path, source)
    document = cli.run("explain", "main.pietto", "--format", "json", cwd=tmp_path).json
    assert document["ok"], document["diagnostics"]
    return document["metadata"]


def _type(field: dict) -> tuple[str, str, str, str]:
    kind = field["type"]
    return (kind["name"], kind["kind"], kind["canonical_name"], field["nullability"])


def test_alias_declaration_chain_and_nullability_preserve_current_facts(
    tmp_path: Path,
) -> None:
    assert _error_codes(tmp_path, ALIAS_SOURCE) == []
    metadata = _metadata(tmp_path, ALIAS_SOURCE)
    (source,) = metadata["sources"]
    (relation,) = metadata["relations"]

    assert [_type(field) for field in source["schema"]["fields"]] == [
        ("WorkEmail", "type_alias", "Text", "nullable")
    ]
    assert [
        (field["name"], *_type(field)) for field in relation["output_schema"]["fields"]
    ] == [
        ("email", "WorkEmail", "type_alias", "Text", "nullable"),
        ("alias_email", "WorkEmail", "type_alias", "WorkEmail", "nullable"),
    ]


def test_alias_cycles_remain_fail_closed_with_pie_s2003(tmp_path: Path) -> None:
    diagnostics = cli.check(tmp_path, "type A = A\n").json["diagnostics"]

    assert [
        (d["code"], d["message"]) for d in diagnostics if d["severity"] == "error"
    ] == [("PIE-S2003", "Type alias cycle involving A")]


def test_type_ensure_remains_parse_ast_only_not_domain_validation(
    tmp_path: Path,
) -> None:
    source = (
        "type Percent = Float ensure 0 <= self <= 1\n"
        "shape Metric:\n"
        "    score: Percent\n"
        'source metrics: Metric = postgres.table("metrics")\n'
        "table projected:\n"
        "    from metrics\n"
        "    select:\n"
        "        score\n"
    )

    assert _error_codes(tmp_path, source) == []
    types = _metadata(tmp_path, source)["types"]
    assert types
    for forbidden in (
        "ensures",
        "domain_constraints",
        "validation_rules",
        "units",
        "currency",
        "money",
        "native_domain",
        "domain_metadata",
        "runtime_validation",
        "coercion_rule",
    ):
        assert all(forbidden not in item for item in types)


def test_domain_refinement_and_currency_money_remain_deferred(tmp_path: Path) -> None:
    for type_name in ("Currency", "Money"):
        source = f"shape Price:\n    amount: {type_name}\n"

        assert _error_codes(tmp_path, source) == ["PIE-S2002"]
