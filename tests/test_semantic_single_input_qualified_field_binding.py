from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli

TEXT_NULLABLE = ("Text", "nullable")


def test_qualified_projection_resolves_type_and_field_identity(tmp_path: Path) -> None:
    relation = _relation(tmp_path, _source("postgres.table", "public.users"))

    assert _fields(relation) == {"email": TEXT_NULLABLE}
    (projection,) = relation["projections"]
    assert (
        projection["type"]["canonical_name"],
        projection["type"]["nullability"],
    ) == (TEXT_NULLABLE)
    assert _leaves(projection) == [("users", "email", ["users"])]


def test_aliased_qualified_projection_preserves_output_schema_type(
    tmp_path: Path,
) -> None:
    source = (
        _source_prefix("postgres.table", "public.users") + "table selected:\n"
        "    from users\n"
        "    select:\n"
        "        email = users.email\n"
    )
    relation = _relation(tmp_path, source)

    assert _fields(relation) == {"email": TEXT_NULLABLE}
    (projection,) = relation["projections"]
    assert projection["name"] == "email"
    assert _leaves(projection) == [("users", "email", ["users"])]


def test_downstream_relation_reads_unaliased_qualified_projection_schema(
    tmp_path: Path,
) -> None:
    source = (
        _source_prefix("postgres.table", "public.users") + "table user_emails:\n"
        "    from users\n"
        "    select:\n"
        "        users.email\n"
        "table normalized:\n"
        "    from user_emails\n"
        "    select:\n"
        "        email\n"
    )
    user_emails = _relation(tmp_path, source, "user_emails")
    normalized = _relation(tmp_path, source, "normalized")

    assert _fields(user_emails) == {"email": TEXT_NULLABLE}
    assert _fields(normalized) == {"email": TEXT_NULLABLE}
    (projection,) = normalized["projections"]
    assert _leaves(projection) == [("user_emails", "email", [])]


def test_qualified_fields_bind_in_where_and_input_scope_ordering(
    tmp_path: Path,
) -> None:
    source = (
        _source_prefix("postgres.table", "public.users") + "query selected:\n"
        "    from users\n"
        "    where users.active == True\n"
        "    select:\n"
        "        users.email\n"
        "    order by:\n"
        "        users.email desc\n"
    )

    assert _sql(tmp_path, source, "postgres") == (
        "SELECT\n"
        '    "users"."email" AS "email"\n'
        'FROM "public"."users" AS "users"\n'
        'WHERE "users"."active" = TRUE\n'
        "ORDER BY\n"
        '    "users"."email" DESC NULLS LAST'
    )


@pytest.mark.parametrize(
    ("reference", "message"),
    [
        ("orders.email", "Unknown field: orders.email"),
        ("users.missing_field", "Unknown field: users.missing_field"),
        ("users.profile.email", "Unknown field: users.profile.email"),
    ],
)
def test_invalid_qualified_references_fail_closed_with_exact_span(
    tmp_path: Path, reference: str, message: str
) -> None:
    source = (
        _source_prefix("postgres.table", "public.users") + "table selected:\n"
        "    from users\n"
        "    select:\n"
        f"        {reference}\n"
    )
    errors = _errors(tmp_path, source)

    assert [(d["code"], d["message"]) for d in errors] == [("PIE-S2102", message)]
    assert errors[0]["location"] == {
        "path": "main.pietto",
        "line": 8,
        "column": 9,
        "end_line": 8,
        "end_column": 9 + len(reference),
    }


def test_existing_relation_name_that_is_not_input_fails_as_qualifier(
    tmp_path: Path,
) -> None:
    source = (
        _source_prefix("postgres.table", "public.users")
        + 'source orders: User = postgres.table("public.orders")\n'
        "table selected:\n"
        "    from users\n"
        "    select:\n"
        "        orders.email\n"
    )

    assert [(d["code"], d["message"]) for d in _errors(tmp_path, source)] == [
        ("PIE-S2102", "Unknown field: orders.email")
    ]


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    where item.price < 10\n    select:\n        id\n",
            [("Unknown field: item.price", 4, 11)],
        ),
        (
            "    select:\n        v = items.a.b\n        w = other.a\n",
            [("Unknown field: items.a.b", 5, 13), ("Unknown field: other.a", 6, 13)],
        ),
        (
            "    group by item.cost\n    select:\n        n = count()\n",
            [("Unknown field: item.cost", 4, 14)],
        ),
        (
            "    select:\n        n = count(public.items.x)\n",
            [("Unknown field: public.items.x", 5, 19)],
        ),
        (
            "    select:\n        id\n    order by other.id\n",
            [("Unknown field: other.id", 6, 14)],
        ),
    ],
)
def test_invalid_qualified_references_fail_closed_over_a_source_without_a_shape(
    tmp_path: Path, body: str, expected: list[tuple[str, int, int]]
) -> None:
    source = 'source items = postgres.table("shop.items")\nquery q:\n    from items\n'

    # Before: a row of unknown type also hid its input's name, so check passed
    # and the SQL named a FROM entry that does not exist.
    assert [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in _errors(tmp_path, source + body)
    ] == [("PIE-S2102", message, line, column) for message, line, column in expected]


def test_connector_dotted_call_remains_static_connector_metadata(
    tmp_path: Path,
) -> None:
    source = _source("postgres.table", "public.users")
    name = cli.source(tmp_path, source).name
    run = cli.run("explain", name, "--format", "json", cwd=tmp_path)

    assert run.code == 0 and run.json["diagnostics"] == []
    assert [item["name"] for item in run.json["metadata"]["sources"]] == ["users"]
    assert 'FROM "public"."users"' in _sql(tmp_path, source, "postgres")


def test_dotted_function_call_remains_call_not_qualified_field(tmp_path: Path) -> None:
    source = (
        _source_prefix("postgres.table", "public.users") + "table selected:\n"
        "    from users\n"
        "    select:\n"
        "        email_call = users.email()\n"
    )

    assert [(d["code"], d["message"]) for d in _errors(tmp_path, source)] == [
        ("PIE-S2103", "Unknown function: users.email")
    ]


def test_projection_alias_order_by_key_reads_the_qualified_output(
    tmp_path: Path,
) -> None:
    source = (
        _source_prefix("postgres.table", "public.users") + "table selected:\n"
        "    from users\n"
        "    select:\n"
        "        sort_key = users.email\n"
        "    order by:\n"
        "        sort_key\n"
    )

    # Before: PIE-S2102 said an ORDER BY key outside a grouped query cannot
    # name a SELECT output. The key now reads the output's qualified field.
    assert cli.check(tmp_path, source).json["diagnostics"] == []
    (projection,) = _relation(tmp_path, source)["projections"]
    assert _leaves(projection) == [("users", "email", ["users"])]
    assert _sql(tmp_path, source, "postgres").endswith(
        'ORDER BY\n    "users"."email" ASC'
    )


def test_relationship_metadata_does_not_participate_in_qualified_lookup(
    tmp_path: Path,
) -> None:
    source = (
        _source_prefix("postgres.table", "public.users")
        + "relationship membership(member: User, group: User):\n"
        "    member.email == group.email\n"
        "table selected:\n"
        "    from users\n"
        "    select:\n"
        "        users.email\n"
    )
    (projection,) = _relation(tmp_path, source)["projections"]
    assert _leaves(projection) == [("users", "email", ["users"])]


@pytest.mark.parametrize(
    ("connector", "physical_name", "expected"),
    [
        (
            "postgres.table",
            "public.users",
            "SELECT\n"
            '    "users"."email" AS "email"\n'
            'FROM "public"."users" AS "users"\n'
            'WHERE "users"."active" = TRUE\n'
            "ORDER BY\n"
            '    "users"."email" DESC NULLS LAST',
        ),
        (
            "mysql.table",
            "app_users",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            "    `users`.`email` AS `email`\n"
            "FROM `app_users` AS `users`\n"
            "WHERE `users`.`active` = TRUE\n"
            "ORDER BY\n"
            "    `users`.`email` COLLATE utf8mb4_0900_bin DESC",
        ),
    ],
    ids=["postgres", "mysql"],
)
def test_qualified_sql_uses_narrow_logical_input_alias(
    tmp_path: Path, connector: str, physical_name: str, expected: str
) -> None:
    source = _source(connector, physical_name, include_where_order=True)

    assert _sql(tmp_path, source, connector.partition(".")[0]) == expected


@pytest.mark.parametrize(
    ("connector", "physical_name", "expected"),
    [
        (
            "postgres.table",
            "public.users",
            'SELECT\n    "email" AS "email"\nFROM "public"."users"',
        ),
        (
            "mysql.table",
            "app_users",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `email` AS `email`\nFROM `app_users`",
        ),
    ],
    ids=["postgres", "mysql"],
)
def test_unqualified_sql_keeps_existing_from_bytes(
    tmp_path: Path, connector: str, physical_name: str, expected: str
) -> None:
    source = (
        _source_prefix(connector, physical_name) + "table selected:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
    )

    assert _sql(tmp_path, source, connector.partition(".")[0]) == expected


def _source(
    connector: str,
    physical_name: str,
    *,
    include_where_order: bool = False,
) -> str:
    body = "table selected:\n    from users\n"
    if include_where_order:
        body += "    where users.active == True\n"
    body += "    select:\n        users.email\n"
    if include_where_order:
        body += "    order by:\n        users.email desc\n"
    return _source_prefix(connector, physical_name) + body


def _source_prefix(connector: str, physical_name: str) -> str:
    return (
        "shape User:\n"
        "    email: Text | None\n"
        "    active: Bool\n"
        f'source users: User = {connector}("{physical_name}")\n'
    )


def _relation(tmp_path: Path, source: str, name: str | None = None) -> dict[str, Any]:
    run = cli.run(
        "explain", cli.source(tmp_path, source).name, "--format", "json", cwd=tmp_path
    )
    assert run.code == 0 and run.json["diagnostics"] == []
    relations = run.json["metadata"]["relations"]
    if name is None:
        return relations[-1]
    (found,) = (item for item in relations if item["name"] == name)
    return found


def _fields(relation: dict[str, Any]) -> dict[str, tuple[str, str]]:
    return {
        field["name"]: (field["type"]["canonical_name"], field["nullability"])
        for field in relation["output_schema"]["fields"]
    }


def _leaves(projection: dict[str, Any]) -> list[tuple[str, str, list[str]]]:
    return [
        (leaf["relation"], leaf["field"], leaf["qualifier"])
        for leaf in projection["field_leaves"]
    ]


def _sql(tmp_path: Path, source: str, dialect: str) -> str:
    run = cli.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert run.code == 0 and run.json["diagnostics"] == []
    (artifact,) = run.json["artifacts"]
    return artifact["sql"]


def _errors(tmp_path: Path, source: str) -> list[dict[str, Any]]:
    return [
        d
        for d in cli.check(tmp_path, source).json["diagnostics"]
        if d["severity"] == "error"
    ]
