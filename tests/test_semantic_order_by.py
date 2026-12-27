from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

from _pietto_sql_mysql_case import mysql_lower
import pietto.cli as cli
import pietto.sql as sql_api
from _pietto_semantic_expressions import analysis, diagnostics, emitted_sql, run_json
from _pietto_sql_emission_document import MYSQL_HINT, without_alias_digest

REPO_ROOT = Path(__file__).resolve().parents[1]
POSTGRES_PREFIX = (
    "shape User:\n"
    "    id: Int\n"
    "    created_at: Int\n"
    "    email: Text\n"
    "    active: Bool\n"
    "    id_key = unique(id)\n"
    'source users: User = postgres.table("users")\n'
)
MYSQL_PREFIX = POSTGRES_PREFIX.replace("postgres.table", "mysql.table")


@pytest.mark.parametrize("direction", [None, "asc", "desc"])
@pytest.mark.parametrize("relation_kind", ["query", "table"])
def test_parser_accepts_one_order_item_and_preserves_direction(
    direction: str | None,
    relation_kind: str,
) -> None:
    suffix = "" if direction is None else f" {direction}"
    sql = _sql(
        POSTGRES_PREFIX
        + _relation_source(
            relation_kind=relation_kind,
            order_items=(f"created_at{suffix}",),
        )
    )

    # No direction sorts ascending.
    assert sql.endswith(f'ORDER BY\n    "created_at" {(direction or "asc").upper()}')


def test_parser_preserves_multiple_order_items_in_source_order() -> None:
    sql = _sql(
        POSTGRES_PREFIX
        + _relation_source(order_items=("created_at desc", "id", "lower(email) asc"))
    )

    assert sql.endswith(
        'ORDER BY\n    "created_at" DESC,\n    "id" ASC,\n    lower("email") ASC'
    )


@pytest.mark.parametrize(
    "body",
    [
        ("    from users\n    select:\n        id\n    order by:\n"),
        (
            "    from users\n"
            "    select:\n"
            "        id\n"
            "    order by:\n"
            "        id\n"
            "    order by:\n"
            "        created_at\n"
        ),
        ("    from users\n    order by:\n        id\n    select:\n        id\n"),
        (
            "    from users\n"
            "    select:\n"
            "        id\n"
            "    limit 10\n"
            "    order by:\n"
            "        id\n"
        ),
        (
            "    from users\n"
            "    select:\n"
            "        id\n"
            "    order by:\n"
            "        id sideways\n"
        ),
        ("    from users\n    select:\n        id\n    order by:\n        id nulls\n"),
        (
            "    from users\n"
            "    select:\n"
            "        id\n"
            "    order by:\n"
            "        id nulls first desc\n"
        ),
        ("    from users\n    select:\n        id\n    order by:\n        1\n"),
    ],
)
def test_invalid_order_by_shapes_are_parser_errors(body: str) -> None:
    found = diagnostics(f"query selected:\n{body}")

    assert found
    assert all(diagnostic.code == "PIE-P1000" for diagnostic in found)


def test_grammar_keeps_relation_order_surface_narrow() -> None:
    grammar = (REPO_ROOT / "grammar/Pietto.g4").read_text(encoding="utf-8")

    for token in (
        "ORDER: 'order';",
        "BY: 'by';",
        "ASC: 'asc';",
        "DESC: 'desc';",
    ):
        assert grammar.count(token) == 1
    assert grammar.count("NULLS: 'nulls';") == 1

    order_item = re.search(
        r"^orderItem\s*\n\s*:\s*(?P<body>.*?)\n\s*;$",
        grammar,
        re.MULTILINE | re.DOTALL,
    )
    identifier = re.search(
        r"^identifier\s*\n\s*:\s*(?P<body>.*?)\n\s*;$",
        grammar,
        re.MULTILINE | re.DOTALL,
    )
    assert order_item is not None
    assert identifier is not None
    assert (
        " ".join(order_item.group("body").split())
        == "expression (ASC | DESC)? (NULLS (FIRST | LAST))?"
    )
    assert "| NULLS" in identifier.group("body")


# Every place an order is written, each query with one key that may be None.
_ORDER_SITES = {
    "relation": "    from items\n    select:\n        id\n    order by {key}\n",
    "window": "    from items\n    select:\n        id\n"
    "        n = row_number() window(order by {key}, id)\n",
    "string_agg": "    from items\n    group by id\n    select:\n        id\n"
    '        n = string_agg(name, ",", order by {key})\n',
    "first": "    from items\n    group by id\n    select:\n        id\n"
    "        n = first(name, order by {key}, id)\n",
    "last": "    from items\n    group by id\n    select:\n        id\n"
    "        n = last(name, order by {key}, id)\n",
}
# None sorts after every value in either direction, or before where the key says so; a target
# gets words only where its own order does otherwise.
_NONE_PLACED = {
    "postgres": (
        '"score" ASC',
        '"score" DESC NULLS LAST',
        '"score" ASC NULLS FIRST',
        '"score" DESC',
    ),
    "mysql": (
        "`score` IS NULL, `score` ASC",
        "`score` DESC",
        "`score` ASC",
        "`score` IS NULL DESC, `score` DESC",
    ),
    "sqlite": (
        "`items`.`score` ASC NULLS LAST",
        "`items`.`score` DESC NULLS LAST",
        "`items`.`score` ASC NULLS FIRST",
        "`items`.`score` DESC NULLS FIRST",
    ),
}
_KEYS = ("asc nulls last", "desc", "nulls first", "desc nulls first")


@pytest.mark.parametrize(
    ("dialect", "sites"),
    [
        ("postgres", ("relation", "window", "string_agg", "first", "last")),
        ("mysql", ("relation", "window")),
        ("sqlite", ("relation", "string_agg")),
    ],
)
def test_none_has_one_place_at_every_order(
    dialect: str, sites: tuple[str, ...]
) -> None:
    def emitted(field: str, where: str = "") -> dict[str, str]:
        source = (
            "shape Item:\n    id: Int\n    place: Int\n    score: Int | None\n"
            "    name: Text\n    item_key = unique(id)\n"
            f'source items: Item = {dialect}.table("items")\n'
        )
        for site in sites:
            for at, key in enumerate(_KEYS):
                body = _ORDER_SITES[site].format(key=f"{field} {key}")
                body = body.replace("    from items\n", "    from items\n" + where)
                source += f"query {site}_{at}:\n{body}"
        return emitted_sql(source, dialect)

    may_be_none, never_none = emitted("score"), emitted("place")
    # The query's own WHERE proves a key as well, itself or through a `let` name; a test that
    # keeps a row with None, or one of another field, proves nothing.
    proved = [
        emitted("score", "    where id > 0 and score is not None\n"),
        emitted(
            "score",
            "    let scored = score is not None and id > 0\n    where scored\n",
        ),
    ]
    unproved = [
        emitted("score", "    where score is not None or id > 0\n"),
        emitted("score", "    where id is not None and score is None\n"),
    ]

    placed = _NONE_PLACED[dialect]
    for site in sites:
        for at in range(len(_KEYS)):
            # `last` reads its order backwards, so None goes to the other end too.
            key = placed[3 - at] if site == "last" else placed[at]
            order = re.split(r"ORDER BY\s+", may_be_none[f"{site}_{at}"])[1]
            assert order.startswith(key) and not order.startswith(f"{key} NULLS")
            # A key that is never None keeps the plain form; SQLite's is always written.
            order = re.split(r"ORDER BY\s+", never_none[f"{site}_{at}"])[1]
            if dialect == "sqlite":
                assert order.startswith(key.replace("score", "place"))
            else:
                assert "NULL" not in order
            name = f"{site}_{at}"
            for query in proved:
                order = re.split(r"ORDER BY\s+", query[name])[1]
                if dialect == "sqlite":
                    assert order.startswith(key)
                else:
                    assert not re.search("NULLS|IS NULL", order)
            for query in unproved:
                order = re.split(r"ORDER BY\s+", query[name])[1]
                assert order.startswith(key) and not order.startswith(f"{key} NULLS")


def test_a_where_proves_the_field_that_it_reads_and_not_an_output_of_its_name() -> None:
    source = (
        "shape Item:\n    id: Int\n    score: Int | None\n    other: Int | None\n"
        'source items: Item = postgres.table("items")\n'
        "query grouped:\n    from items\n    where score is not None\n"
        "    group by other\n    select score = other, n = count()\n"
        "    order by score desc\n"
        "query renamed:\n    from items\n    where score is not None\n"
        "    group by score\n    select other = score, n = count()\n"
        "    order by other desc\n"
        "query read:\n    from proved\n    select score\n    order by score desc\n"
        "table proved:\n    from items\n    where score is not None\n    select score\n"
    )

    orders = {
        name: sql.split("ORDER BY")[1].split()
        for name, sql in emitted_sql(source, "postgres").items()
        if "ORDER BY" in sql
    }

    assert orders == {
        "grouped": ['"other"', "DESC", "NULLS", "LAST"],
        "renamed": ['"score"', "DESC"],
        # The `where` of a relation that the query reads is another query's.
        "read": ['"score"', "DESC", "NULLS", "LAST"],
    }


def test_new_order_keywords_remain_valid_in_identifier_positions() -> None:
    found = diagnostics(
        "shape Keywords:\n"
        "    order: Int\n"
        "    by: Int\n"
        "    asc: Int\n"
        "    desc: Int\n"
        'source order: Keywords = postgres.table("keywords")\n'
        "query by:\n"
        "    from order\n"
        "    select:\n"
        "        asc = asc\n"
        "        desc = desc\n"
        "    order by:\n"
        "        order\n"
    )

    assert found == ()


def test_semantic_accepts_input_fields_and_existing_expression_typing() -> None:
    script = POSTGRES_PREFIX + _relation_source(
        where="active == True",
        order_items=("created_at + id desc", "lower(email)"),
    )
    result = analysis(script)

    assert not [
        diagnostic
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def test_order_key_named_alone_reads_a_select_output() -> None:
    query = _relation_source(
        projections=("id", "sort_key = lower(email)"),
        order_items=("sort_key desc", "id"),
    )
    postgres = _emit_postgres(_compile_ir(POSTGRES_PREFIX + query))
    mysql = _emit_mysql(_compile_ir(MYSQL_PREFIX + query))

    # Before: PIE-S2102 said an ORDER BY key cannot name a SELECT output.
    # Emission restates the output, as it inlines a `let` value.
    assert postgres["artifacts"][0]["sql"].endswith(
        'ORDER BY\n    lower("email") DESC,\n    "id" ASC'
    )
    assert mysql["artifacts"][0]["sql"].endswith(
        f"ORDER BY\n    {mysql_lower('`email`')} COLLATE utf8mb4_0900_bin DESC,\n    `id` ASC"
    )


def test_projection_alias_is_not_an_order_by_name_scope() -> None:
    script = POSTGRES_PREFIX + _relation_source(
        projections=("sort_key = lower(email)",),
        order_items=("upper(sort_key)",),
    )

    result = analysis(script)

    # Only a whole key reads a SELECT output; inside a key expression an
    # output name is no field.
    assert [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == [("PIE-S2102", "Unknown field: sort_key")]


@pytest.mark.parametrize(
    ("output", "postgres_key", "mysql_key"),
    [
        ("count()", "COUNT(*)", "COUNT(*)"),
        (
            "sum(id)",
            'CAST(SUM(CAST("id" AS pg_catalog.int8)) AS pg_catalog.int8)',
            "SUM(`id`)",
        ),
    ],
    ids=("count", "sum"),
)
def test_aggregate_output_key_orders_with_or_without_group_by(
    output: str,
    postgres_key: str,
    mysql_key: str,
) -> None:
    ungrouped = _relation_source(
        projections=(f"total = {output}",), order_items=("total",)
    )
    grouped = ungrouped.replace(
        "    select:\n", "    group by:\n        email\n    select:\n"
    )

    # Before: without GROUP BY the key was PIE-S2102.
    for source in (ungrouped, grouped):
        if source == ungrouped and output == "sum(id)":  # over no rows it is 0
            keys = [f"COALESCE({key}, 0)" for key in (postgres_key, mysql_key)]
        else:
            keys = [postgres_key, mysql_key]
        postgres = _emit_postgres(_compile_ir(POSTGRES_PREFIX + source))
        mysql = _emit_mysql(_compile_ir(MYSQL_PREFIX + source))
        assert postgres["artifacts"][0]["sql"].endswith(f"ORDER BY\n    {keys[0]} ASC")
        assert mysql["artifacts"][0]["sql"].endswith(f"ORDER BY\n    {keys[1]} ASC")


@pytest.mark.parametrize(
    ("let_line", "output"),
    [(None, "1"), (None, "-1"), ('label = "x"', "label")],
    ids=("literal", "signed-literal", "let-literal"),
)
def test_output_key_whose_value_is_a_bare_constant_is_refused(
    let_line: str | None,
    output: str,
) -> None:
    source = _relation_source(
        projections=(f"total = {output}",), order_items=("total",)
    )
    if let_line is not None:
        source = source.replace("    select:\n", f"    let {let_line}\n    select:\n")

    result = analysis(POSTGRES_PREFIX + source)

    # Before: PIE-S2102 said a constant output sorts nothing. The restated
    # output is a bare constant, which SQL reads as a column position or
    # rejects.
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
        if d.location is not None
    ] == [
        (
            "PIE-S2380",
            "Constant ORDER BY key: a target reads a bare constant key as a "
            "column position or rejects it",
            13 if let_line is None else 14,
            9,
        )
    ]


_AMBIGUOUS_CREATED_AT = (
    "Ambiguous field: created_at is both the input field users.created_at and a "
    "SELECT output; write users.created_at, or give the output another name"
)


@pytest.mark.parametrize(
    "projections",
    [
        ("created_at = lower(email)",),
        ("id", "created_at = row_number() window(order by id)"),
        ("created_at = id",),
    ],
    ids=("computed", "window-result", "another-field"),
)
def test_order_key_naming_an_input_field_and_another_output_is_ambiguous(
    projections: tuple[str, ...],
) -> None:
    source = _relation_source(projections=projections, order_items=("created_at",))

    result = analysis(POSTGRES_PREFIX + source)

    # Before: the key silently sorted by the input field.
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
        if d.location is not None
    ] == [("PIE-S2102", _AMBIGUOUS_CREATED_AT, 12 + len(projections), 9)]


def test_qualified_key_reads_the_input_field_beside_an_output_of_its_name() -> None:
    query = _relation_source(
        projections=("created_at = lower(email)",),
        order_items=("users.created_at desc",),
    )

    postgres = _emit_postgres(_compile_ir(POSTGRES_PREFIX + query))
    mysql = _emit_mysql(_compile_ir(MYSQL_PREFIX + query))

    assert postgres["artifacts"][0]["sql"] == (
        'SELECT\n    lower("email") AS "created_at"\nFROM "users" AS "users"\n'
        'ORDER BY\n    "users"."created_at" DESC'
    )
    assert mysql["artifacts"][0]["sql"] == (
        f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    {mysql_lower('`email`')} AS `created_at`\nFROM `users` AS `users`\n"
        "ORDER BY\n    `users`.`created_at` DESC"
    )


def test_select_lists_a_let_name_that_order_by_reads() -> None:
    query = _relation_source(
        projections=("id", "total"), order_items=("total desc",)
    ).replace("    select:\n", "    let total = id * 2\n    select:\n")
    grouped = (
        "query selected:\n    from users\n    let g = created_at\n"
        "    group by:\n        created_at\n    select:\n        g\n        n = count()\n"
    )

    postgres = _emit_postgres(_compile_ir(POSTGRES_PREFIX + query))
    mysql = _emit_mysql(_compile_ir(MYSQL_PREFIX + query))
    grouped_result = analysis(POSTGRES_PREFIX + grouped)

    # Before: PIE-S2329 refused selecting `total` without a new output name.
    assert postgres["artifacts"][0]["sql"] == (
        'SELECT\n    "id" AS "id",\n    CAST("id" AS bigint) * 2 AS "total"\nFROM "users"\n'
        'ORDER BY\n    CAST("id" AS bigint) * 2 DESC'
    )
    assert mysql["artifacts"][0]["sql"] == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`,\n    `id` * 2 AS `total`\nFROM `users`\n"
        "ORDER BY\n    `id` * 2 DESC"
    )
    # Before: PIE-S2329 refused selecting `g`, a `let` that renames the GROUP
    # BY key's field, and said to write `created_at` instead.
    assert grouped_result.diagnostics == ()


_JOINED = (
    "shape Account:\n    id: Int\n    name: Text\n"
    "    account_key = unique(id)\n"
    "shape Event:\n    id: Int\n    account_id: Int\n"
    "    kind: Text\n"
    'source accounts: Account = postgres.table("accounts")\n'
    'source events: Event = postgres.table("events")\n'
    "query labeled:\n    from events\n"
    "    inner join accounts on events.account_id == accounts.id\n"
    "    select:\n        id = events.id\n        who = accounts.name\n"
    "        kind = lower(events.kind)\n"
    "    order by:\n"
)


def test_joined_order_key_reads_an_output_and_refuses_an_ambiguous_name() -> None:
    postgres = _emit_postgres(_compile_ir(_JOINED + "        who desc\n"))
    ambiguous = analysis(_JOINED + "        who\n        kind\n")

    # Before: `who` was PIE-S2102 and `kind` sorted by the input field.
    assert postgres["artifacts"][0]["sql"].endswith(
        'ORDER BY\n    "accounts"."name" DESC'
    )
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in ambiguous.diagnostics
        if d.location is not None
    ] == [
        (
            "PIE-S2102",
            "Ambiguous field: kind is both the input field events.kind and a "
            "SELECT output; write events.kind, or give the output another name",
            20,
            9,
        )
    ]


@pytest.mark.parametrize(
    ("source", "expected"),
    (
        # An unknown relation already has its error: no ORDER BY cascade.
        (
            "query selected:\n    from broken\n    select:\n        a = x\n"
            "    order by:\n        a asc\n",
            [("PIE-S2301", "Unknown relation: broken")],
        ),
        # A source without a shape: the unknown input row is not refused.
        (
            'source users = postgres.table("users")\n'
            "query selected:\n    from users\n    select:\n        a = lower(email)\n"
            "    order by:\n        a asc\n",
            [],
        ),
    ),
)
def test_order_by_over_an_unknown_input_row_names_no_select_output(
    source: str, expected: list[tuple[str, str]]
) -> None:
    result = analysis(source, "--check-mode", "loose")

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == expected


def test_let_key_of_an_input_field_beside_an_output_of_its_name_reads_the_field() -> (
    None
):
    script_ir = _compile_ir(
        POSTGRES_PREFIX
        + _relation_source(
            projections=("created_at = lower(email)",),
            order_items=("created_on",),
        ).replace("    select:\n", "    let created_on = created_at\n    select:\n")
    )
    sql = _emit_postgres(script_ir)["artifacts"][0]["sql"]

    # The key reads the input field, not the output of its name.
    assert (
        sql
        == 'SELECT\n    lower("email") AS "created_at"\nFROM "users"\nORDER BY\n    "users"."created_at" ASC'
    )


@pytest.mark.parametrize(
    ("body", "postgres_order", "mysql_order"),
    [
        (
            "    let created_on = created_at\n"
            "    select:\n"
            "        id\n"
            "        created_at = lower(email)\n"
            "    order by:\n"
            "        created_on desc\n"
            "        id\n"
            "    limit 3\n",
            '"users"."created_at" DESC',
            "`users`.`created_at` DESC",
        ),
        (
            "    select:\n"
            "        created_at = lower(email)\n"
            "        created = created_at\n"
            "    order by:\n"
            "        created\n",
            '"users"."created_at" ASC',
            "`users`.`created_at` ASC",
        ),
        (
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        key = id\n"
            "        id = count()\n"
            "    order by:\n"
            "        key\n",
            '"users"."id" ASC',
            "`users`.`id` ASC",
        ),
        (
            "    select:\n        Created_At = id\n    order by:\n        created_at\n",
            '"created_at" ASC',
            # The table can be a view, whose own table has its name.
            "`__pietto_input1`.`created_at` ASC",
        ),
        (
            "    let later = created_at + 1\n"
            "    select:\n"
            "        created_at = id\n"
            "    order by:\n"
            "        later\n",
            'CAST("created_at" AS bigint) + 1 ASC',
            "`users`.`created_at` + 1 ASC",
        ),
        (
            "    select:\n        id\n        lower(email)\n    order by:\n        id\n",
            '"users"."id" ASC',
            "`users`.`id` ASC",
        ),
        (
            "    group by:\n        email\n    select:\n        Email = count()\n"
            "        email\n    order by:\n        email\n",
            '"email" ASC',
            "ANY_VALUE(`users`.`email`) COLLATE utf8mb4_0900_bin ASC",
        ),
    ],
    ids=(
        "let-key",
        "restated-output",
        "grouped",
        "mysql-casefold",
        "expression-field-mysql-only",
        "unaliased-computed-item",
        "grouped-mysql-casefold",
    ),
)
def test_input_order_key_that_a_select_item_would_capture_is_qualified(
    body: str,
    postgres_order: str,
    mysql_order: str,
) -> None:
    # Before: a bare `ORDER BY "created_at"` sorted by the SELECT output.
    query = "query selected:\n    from users\n" + body
    postgres = _emit_postgres(_compile_ir(POSTGRES_PREFIX + query))
    mysql = _emit_mysql(_compile_ir(MYSQL_PREFIX + query))

    assert postgres["diagnostics"] == [] and mysql["diagnostics"] == []
    for sql, quote, order in (
        (postgres["artifacts"][0]["sql"], '"', postgres_order),
        (mysql["artifacts"][0]["sql"], "`", mysql_order),
    ):
        sql = without_alias_digest(sql)
        assert f"ORDER BY\n    {order}" in sql
        alias = " AS `__pietto_input1`" if "`__pietto_input1`" in order else ""
        assert f"\nFROM {quote}users{quote}{alias}\n" in sql


# A key that reads an output by its name alone sorts by the output's position
# beside an unaliased item, which PostgreSQL names by rules of its own. Before:
# PostgreSQL named `lower(email)` `lower` too and rejected `ORDER BY "lower"`
# as ambiguous.
@pytest.mark.parametrize("item", ("lower", "upper"))
@pytest.mark.parametrize(
    ("prefix", "output", "sql"),
    (
        (
            POSTGRES_PREFIX,
            "row_number() window(order by id)",
            'ROW_NUMBER() OVER (ORDER BY "id" ASC)',
        ),
        ('source users = postgres.table("users")\n', "upper(email)", 'upper("email")'),
    ),
    ids=("window", "unshaped"),
)
def test_postgres_order_by_output_key_sorts_by_its_position(
    prefix: str, output: str, sql: str, item: str
) -> None:
    result = _emit_postgres(
        _compile_ir(
            prefix + "table q:\n    from users\n    select:\n"
            f"        {item}(email)\n        lower = {output}\n    order by lower\n"
        )
    )

    assert result["diagnostics"] == []
    assert [artifact["sql"] for artifact in result["artifacts"]] == [
        f'SELECT\n    {item}("email"),\n    {sql} AS "lower"\nFROM "users"\n'
        "ORDER BY\n    2 ASC"
    ]


def test_mysql_qualifies_a_captured_field_inside_an_order_key() -> None:
    query = (
        "query restated:\n    from users\n    let later = created_at + 1\n"
        "    select:\n        id\n        created_at = id\n"
        "    order by:\n        later desc\n        lower(email)\n"
        "query grouped:\n    from users\n    group by:\n        email\n"
        "    select:\n        email\n        created_at = sum(created_at)\n"
        "    order by:\n        created_at desc\n"
    )

    postgres = _emit_postgres(_compile_ir(POSTGRES_PREFIX + query))
    mysql = _emit_mysql(_compile_ir(MYSQL_PREFIX + query))

    # PostgreSQL reads an input column for a name inside an expression.
    assert [artifact["sql"] for artifact in postgres["artifacts"]] == [
        'SELECT\n    "id" AS "id",\n    "id" AS "created_at"\nFROM "users"\n'
        'ORDER BY\n    CAST("created_at" AS bigint) + 1 DESC,\n'
        '    lower("email") ASC',
        'SELECT\n    "email" AS "email",\n'
        '    CAST(SUM(CAST("created_at" AS pg_catalog.int8)) AS pg_catalog.int8) AS "created_at"\n'
        'FROM "users"\nGROUP BY\n    "email"\nORDER BY\n'
        '    CAST(SUM(CAST("created_at" AS pg_catalog.int8)) AS pg_catalog.int8)'
        " DESC",
    ]
    # Before: MySQL emitted `created_at` + 1 and SUM(`created_at`), names that
    # MySQL documents it looks up among the SELECT aliases first.
    assert [artifact["sql"] for artifact in mysql["artifacts"]] == [
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`,\n    `id` AS `created_at`\nFROM `users`\n"
        f"ORDER BY\n    `users`.`created_at` + 1 DESC,\n    {mysql_lower('`email`')} COLLATE utf8mb4_0900_bin ASC",
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    ANY_VALUE(`email`) AS `email`,\n    SUM(`created_at`) AS `created_at`\n"
        "FROM `users`\nGROUP BY\n    `email` COLLATE utf8mb4_0900_bin\n"
        "ORDER BY\n    SUM(`users`.`created_at`) DESC",
    ]


@pytest.mark.parametrize(
    ("function", "field"),
    [("lower(email)", "lower"), ('coalesce(email, "x")', "coalesce")],
)
def test_postgresql_implicit_column_name_of_an_unaliased_item_is_not_bound(
    function: str,
    field: str,
) -> None:
    query = (
        f"shape Row:\n    email: Text\n    {field}: Int\n"
        'source rows: Row = {connector}.table("sales.rows")\n'
        "query q:\n"
        "    from rows\n"
        "    select:\n"
        f"        {function}\n"
        "    order by:\n"
        f"        {field}\n"
    )

    postgres = _emit_postgres(_compile_ir(query.format(connector="postgres")))
    mysql = _emit_mysql(_compile_ir(query.format(connector="mysql")))

    # Before: `ORDER BY "lower"` bound to PostgreSQL's implicit column name.
    assert postgres["artifacts"][0]["sql"].endswith(
        f'FROM "sales"."rows"\nORDER BY\n    "rows"."{field}" ASC'
    )
    # MySQL names the item otherwise; beside it the key is qualified all the same.
    assert mysql["artifacts"][0]["sql"].endswith(
        f"FROM `sales`.`rows`\nORDER BY\n    `rows`.`{field}` ASC"
    )


def test_mysql_unaliased_true_false_null_item_names_capture_the_key() -> None:
    query = (
        "shape Row:\n    id: Int\n    TRUE: Int\n"
        "    fAlSe: Int\n    NULL: Int\n    Amount: Int\n"
        'source rows: Row = mysql.table("sales.rows")\n'
        "query q:\n    from rows\n    select:\n        id\n        True\n"
        '        False\n        None\n        "amount"\n        1\n'
        "    order by:\n        TRUE\n        fAlSe\n        NULL\n"
        "        Amount\n        id\n"
    )

    mysql = _emit_mysql(_compile_ir(query))

    # Before: the bare `TRUE`, `fAlSe` and `NULL` keys stayed bare, and MySQL
    # bound them to the unaliased TRUE, FALSE and NULL items, which it names
    # by that text, so the rows were sorted by constants. Beside an unaliased
    # item every input key is qualified, `id` too.
    assert mysql["diagnostics"] == []
    assert mysql["artifacts"][0]["sql"] == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`,\n    TRUE,\n    FALSE,\n    NULL,\n"
        "    'amount',\n    1\n"
        "FROM `sales`.`rows`\nORDER BY\n    `rows`.`TRUE` ASC,\n"
        "    `rows`.`fAlSe` ASC,\n    `rows`.`NULL` ASC,\n"
        "    `rows`.`Amount` ASC,\n    `rows`.`id` ASC"
    )


# Generated: PostgreSQL and MySQL each name an unaliased SELECT item by rules
# of their own (MySQL: a Text value without its leading spaces; PostgreSQL: a
# CASE by its ELSE, `trim` as `btrim`, a cast by its value), so beside one a
# key never binds by a name. An input key is qualified with its input and an
# output key sorts by its SELECT list position, for each name that equals, or
# differs only in case from, a name either target may give the item. Before:
# MySQL left `order by price` bare beside `" price"`, and PostgreSQL left
# `order by abs` bare beside a CASE whose ELSE is `abs(cost)`.
_UNALIASED_ITEMS = (
    ('" price"', ("price", "PRICE")),
    ('"price  "', ("price",)),
    ('"Price"', ("price",)),
    ("0 if id > 1 else price", ("price", "case")),
    ("0 if id > 1 else abs(cost)", ("abs", "ABS")),
    ("lower(name)", ("lower", "LOWER")),
    ("trim(name)", ("btrim", "trim")),
    ("Float(price)", ("price", "float8")),
    ("price + 1", ("price",)),
)
_ROW_FIELDS = ("id", "price", "cost", "name")


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("item", "name", "shaped"),
    tuple(
        (item, name, shaped)
        for item, names in _UNALIASED_ITEMS
        for name in names
        for shaped in (True, False)
        # Without a shape `price` is not known to be Int, and no target casts it.
        if shaped or not item.startswith("Float(")
    ),
)
def test_no_order_key_binds_by_the_name_of_an_unaliased_item(
    item: str, name: str, dialect: str, shaped: bool
) -> None:
    emitter = _emit_postgres if dialect == "postgres" else _emit_mysql
    quote = '"' if dialect == "postgres" else "`"

    def emit(fields: tuple[str, ...], outputs: str, key: str) -> str:
        source = f'source items = {dialect}.table("items")\n'
        if shaped:
            types = {"name": "Text"}
            source = (
                "shape Row:\n"
                + "".join(
                    f"    {field}: {types.get(field, 'Int')}\n" for field in fields
                )
                + source.replace("items =", "items: Row =")
            )
        result = emitter(
            _compile_ir(
                source + "query q:\n    from items\n    select:\n        id\n"
                f"        {item}\n{outputs}    order by {key}\n"
            )
        )
        assert result["diagnostics"] == []
        return result["artifacts"][0]["sql"]

    # A key that reads the input field of the name.
    fields = _ROW_FIELDS if name in _ROW_FIELDS else (*_ROW_FIELDS, name)
    sql = emit(fields, "", name)
    order = f"{quote}items{quote}.{quote}{name}{quote} ASC"
    if not shaped and dialect == "mysql":
        order = f"`items`.`{name}` IS NULL, {order}"
    assert sql.endswith(f"ORDER BY\n    {order}")

    # A key that reads the output of the name, which no input field has.
    if shaped and name in _ROW_FIELDS:
        return
    value = "row_number() window(order by id)" if shaped else "cost * 2"
    sql = emit(_ROW_FIELDS, f"        {name} = {value}\n", name)
    if not shaped and dialect == "mysql":
        # MySQL tests the output for None in an outer SELECT: a position is no operand, and
        # inside `IS NULL` the name may be a column's.
        assert sql.startswith(
            f"SELECT {MYSQL_HINT}\n    `id`,\n    `__pietto_order_0`,\n    `{name}`\n"
            "FROM (\nSELECT\n"
        )
        assert sql.endswith(
            f"\n) AS `__pietto_order`\nORDER BY\n    `{name}` IS NULL, `{name}` ASC"
        )
        return
    assert sql.endswith("ORDER BY\n    3 ASC")
    selected = sql.split("\nFROM ", 1)[0].split(",\n    ")
    assert selected[2].endswith(f" AS {quote}{name}{quote}")


def test_captured_key_uses_the_name_from_already_gives_the_input() -> None:
    def source(connector: str, name: str, first: str) -> str:
        return (
            "shape Row:\n    id: Int\n    amount: Int\n"
            "    other: Int\n"
            f'source {name}: Row = {connector}.table("sales.orders")\n'
            f"query q:\n    from {name}\n    let total = amount\n"
            f"    select:\n        {first}\n"
            "        amount = other\n    order by:\n        total\n"
        )

    long_name = "s" * 70
    for connector, emitter, quote in (
        ("postgres", _emit_postgres, '"'),
        ("mysql", _emit_mysql, "`"),
    ):
        unaliased = emitter(_compile_ir(source(connector, long_name, "id")))
        aliased = emitter(_compile_ir(source(connector, "o", "id = o.id")))

        def q(name: str) -> str:
            return f"{quote}{name}{quote}"

        # Before: FROM gained `AS <70-character source name>`, which both
        # targets refused as an identifier over their limit.
        # On MySQL the table can be a view, whose own table has its name.
        mysql = connector == "mysql"
        alias = q("__pietto_input1" if mysql else "orders")
        named = f" AS {alias}" if mysql else ""
        assert without_alias_digest(unaliased["artifacts"][0]["sql"]).endswith(
            f"FROM {q('sales')}.{q('orders')}{named}\n"
            f"ORDER BY\n    {alias}.{q('amount')} ASC"
        )
        # An authored qualified field already aliases FROM; the key reuses it.
        alias = alias if mysql else q("o")
        assert without_alias_digest(aliased["artifacts"][0]["sql"]).endswith(
            f"FROM {q('sales')}.{q('orders')} AS {alias}\n"
            f"ORDER BY\n    {alias}.{q('amount')} ASC"
        )


# Generated collisions: a key that reads an input field, directly or through
# a `let`, is never left where a SELECT item would capture it. A known
# Int widens only for arithmetic on PostgreSQL. Before: over a source
# without a shape the key stayed bare and the target sorted by the output.
@pytest.mark.parametrize("shaped", (True, False), ids=("shape", "no-shape"))
@pytest.mark.parametrize(
    ("let", "item", "key", "postgres", "mysql"),
    (
        (
            "p = price",
            "price = 0 - price",
            "p",
            ('0 - "price" AS "price"', '"items"."price"'),
            ("0 - `price` AS `price`", "`items`.`price`"),
        ),
        (
            None,
            "Price = 0 - price",
            "price",
            ('0 - "price" AS "Price"', '"price"'),
            ("0 - `price` AS `Price`", "`items`.`price`"),
        ),
        (
            "p = price + 1",
            "Price = 0 - price",
            "p",
            ('0 - "price" AS "Price"', '"price" + 1'),
            ("0 - `price` AS `Price`", "`items`.`price` + 1"),
        ),
        (
            None,
            "lower(email)",
            "lower",
            ('lower("email")', '"items"."lower"'),
            (mysql_lower("`email`"), "`items`.`lower`"),
        ),
        (
            None,
            '"price"',
            "price",
            ("'price'", '"items"."price"'),
            ("'price'", "`items`.`price`"),
        ),
    ),
    ids=("let-same-name", "case-only", "let-in-expression", "implicit", "literal"),
)
def test_input_key_is_never_captured_with_or_without_a_shape(
    shaped: bool,
    let: str | None,
    item: str,
    key: str,
    postgres: tuple[str, str],
    mysql: tuple[str, str],
) -> None:
    for connector, emitter, quote, (projection, order) in (
        ("postgres", _emit_postgres, '"', postgres),
        ("mysql", _emit_mysql, "`", mysql),
    ):
        source = (
            (
                "shape Item:\n    id: Int\n    price: Int\n    email: Text\n"
                "    lower: Int\n"
                "    id_key = unique(id)\n"
                f'source items: Item = {connector}.table("items")\n'
            )
            if shaped
            else f'source items = {connector}.table("items")\n'
        )
        source += "query q:\n    from items\n" + (f"    let {let}\n" if let else "")
        source += f"    select:\n        id\n        {item}\n    order by {key}\n"
        computed = order.endswith("+ 1")

        emitted = emitter(_compile_ir(source))

        if shaped and connector == "postgres":
            projection = projection.replace(
                '0 - "price"', 'CAST(0 AS bigint) - "price"'
            )
            if order == '"price" + 1':
                order = 'CAST("price" AS bigint) + 1'
        # Nothing says that a field without a shape, or an addition over one, is never None.
        if connector == "mysql" and not shaped:
            order = (
                f"({order}) IS NULL, {order}"
                if computed
                else f"{order} IS NULL, {order}"
            )
        assert emitted["diagnostics"] == []
        select = f"SELECT {MYSQL_HINT}" if connector == "mysql" else "SELECT"
        assert [artifact["sql"] for artifact in emitted["artifacts"]] == [
            f"{select}\n    {quote}id{quote} AS {quote}id{quote},\n    {projection}\n"
            f"FROM {quote}items{quote}\nORDER BY\n    {order} ASC"
        ]


@pytest.mark.parametrize(
    ("select_items", "expected"),
    [
        (
            ("amount = count()", "n = count()"),
            (
                "PIE-S2102",
                "Ambiguous field: amount is both the input field orders.amount and "
                "a SELECT output; write orders.amount, or give the output another "
                "name",
            ),
        ),
        (
            ("m = count()", "n = count()"),
            (
                "PIE-S2380",
                "ORDER BY key reads an input field outside an aggregate in a query "
                "with aggregates and no GROUP BY, which SQL targets reject",
            ),
        ),
    ],
    ids=("colliding-output", "no-collision"),
)
def test_input_field_key_of_an_ungrouped_aggregate_query_is_refused(
    select_items: tuple[str, ...],
    expected: tuple[str, str],
) -> None:
    source = (
        "shape Row:\n    amount: Int\n    other: Int\n"
        'source orders: Row = postgres.table("orders")\n'
        "query q:\n"
        "    from orders\n"
        "    select:\n"
        + "".join(f"        {item}\n" for item in select_items)
        + "    order by:\n"
        "        amount\n"
    )

    result = analysis(source)

    # Before: check passed and PostgreSQL rejects the ungrouped ORDER BY column;
    # a key that also names an output of another value is ambiguous.
    assert [(d.code, d.message) for d in result.diagnostics] == [expected]


@pytest.mark.parametrize(
    ("let_lines", "key", "line"),
    [
        ((), "amount", 6),
        ((), "n", 6),
        (("k = amount + 1",), "k", 7),
        ((), "raw.amount desc", 6),
    ],
)
def test_input_field_key_of_an_ungrouped_aggregate_query_without_a_shape_fails(
    let_lines: tuple[str, ...],
    key: str,
    line: int,
) -> None:
    let_clause = "".join(f"    let {item}\n" for item in let_lines)
    source = (
        'source raw = postgres.table("raw")\n'
        "query q:\n"
        "    from raw\n" + let_clause + "    select:\n"
        "        n = count()\n"
        f"    order by {key}\n"
    )

    result = analysis(source)

    # Before: the key went unchecked over a row of unknown type; there any
    # name no `let:` binds is an input field.
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
        if d.severity == "error"
    ] == [
        (
            "PIE-S2380",
            "ORDER BY key reads an input field outside an aggregate in a query "
            "with aggregates and no GROUP BY, which SQL targets reject",
            line,
            14,
        )
    ]


@pytest.mark.parametrize("value", ["users.created_at", "created"])
def test_output_alias_reading_the_same_input_field_keeps_a_bare_order_key(
    value: str,
) -> None:
    # The same field, also through a `let` name, is no ambiguity.
    query = _relation_source(
        projections=("id", f"created_at = {value}"),
        order_items=("created_at",),
    ).replace("    select:\n", "    let created = created_at\n    select:\n")
    postgres = _emit_postgres(_compile_ir(POSTGRES_PREFIX + query))
    mysql = _emit_mysql(_compile_ir(MYSQL_PREFIX + query))

    assert postgres["artifacts"][0]["sql"].endswith('ORDER BY\n    "created_at" ASC')
    assert mysql["artifacts"][0]["sql"].endswith("ORDER BY\n    `created_at` ASC")


def _keyed_body(key: str, let_lines: tuple[str, ...] = ()) -> str:
    let_clause = "".join(f"    let {line}\n" for line in let_lines)
    return (
        "query selected:\n"
        "    from users\n" + let_clause + "    select:\n"
        "        id\n"
        "    order by:\n"
        f"        {key} asc\n"
        "        id\n"
    )


@pytest.mark.parametrize(
    ("let_lines", "key"),
    [
        ((), '"x"'),
        ((), "-1"),
        ((), "+2"),
        ((), "2.5"),
        ((), "True"),
        ((), "None"),
        (("position = 2",), "position"),
        (("position = -2",), "position"),
        (("base = 2",), "-base"),
    ],
)
def test_bare_constant_order_key_is_refused_at_check(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    let_lines: tuple[str, ...],
    key: str,
) -> None:
    body = _keyed_body(key, let_lines)
    result = analysis(POSTGRES_PREFIX + body)

    key_line = 13 + len(let_lines)
    assert [
        (diagnostic.code, diagnostic.location and diagnostic.location.line)
        for diagnostic in result.diagnostics
    ] == [("PIE-S2380", key_line)]
    # Before: `let: position = 2` emitted the ordinal `ORDER BY 2 ASC`.
    for prefix, dialect in ((POSTGRES_PREFIX, "postgres"), (MYSQL_PREFIX, "mysql")):
        path = tmp_path / f"{dialect}.pietto"
        path.write_text(prefix + body, encoding="utf-8")
        assert cli.main(["emit-sql", str(path), "--dialect", dialect]) == 1
        assert "PIE-S2380" in capsys.readouterr().err


@pytest.mark.parametrize("connector", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("let_lines", "key", "accepted"),
    [
        (("k = 2",), "k", False),
        ((), '"x"', False),
        ((), "-1", False),
        (("k = id + 1",), "k", True),
        ((), "1 + 1", True),
    ],
)
def test_bare_constant_key_is_refused_from_a_source_without_a_shape(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    connector: str,
    let_lines: tuple[str, ...],
    key: str,
    accepted: bool,
) -> None:
    let_clause = "".join(f"    let {line}\n" for line in let_lines)
    path = tmp_path / "loose.pietto"
    path.write_text(
        f'source raw = {connector}.table("raw")\n'
        "query selected:\n"
        "    from raw\n" + let_clause + "    select:\n        id\n        amount\n"
        f"    order by:\n        {key}\n",
        encoding="utf-8",
    )

    checked = cli.main(["check", "--check-mode", "loose", str(path)])
    check_err = capsys.readouterr().err
    emitted = cli.main(
        ["emit-sql", "--check-mode", "loose", str(path), "--dialect", connector]
    )
    emit_out, emit_err = capsys.readouterr()

    # Before: with no shape the key went unchecked; `let: k = 2` emitted the
    # column position `ORDER BY 2 ASC`. Emission inlines `k` as the let.
    if accepted:
        assert (checked, emitted, check_err) == (0, 0, "")
        assert "ORDER BY" in emit_out
    else:
        assert (checked, emitted) == (1, 1)
        assert "PIE-S2380" in check_err and "PIE-S2380" in emit_err


def test_key_over_the_let_inline_limit_reports_only_that_error() -> None:
    # 400 `+ 1` steps weigh more than the 768-level inline limit.
    lets = "".join(f"    let l{i} = l{i - 1} + 1\n" for i in range(1, 401))
    source = (
        "shape Row:\n    amount: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n"
        "    from rows\n"
        "    let l0 = amount\n" + lets + "    select:\n"
        "        n = count()\n"
        "    order by:\n"
        "        l400\n"
    )

    # Before: PIE-S2380 joined the key's own PIE-S2328.
    assert [diagnostic.code for diagnostic in analysis(source).diagnostics] == [
        "PIE-S2328"
    ]


@pytest.mark.parametrize(
    ("let_lines", "key", "postgres_key", "mysql_key"),
    [
        ((), "1 + 1", "CAST(1 AS bigint) + 1", "1 + 1"),
        (
            (),
            'lower("x")',
            "lower('x')",
            "LOWER('x') COLLATE utf8mb4_0900_bin",
        ),
        (
            ("base = 2", "next = base + 1"),
            "next",
            "CAST(2 AS bigint) + 1",
            "2 + 1",
        ),
        ((), "id in ()", "COALESCE(FALSE, FALSE)", "COALESCE(FALSE, FALSE)"),
    ],
)
def test_computed_constant_order_key_still_emits_as_a_no_op_sort(
    let_lines: tuple[str, ...],
    key: str,
    postgres_key: str,
    mysql_key: str,
) -> None:
    body = _keyed_body(key, let_lines)
    postgres = _emit_postgres(_compile_ir(POSTGRES_PREFIX + body))
    mysql = _emit_mysql(_compile_ir(MYSQL_PREFIX + body))

    assert f"ORDER BY\n    {postgres_key} ASC," in postgres["artifacts"][0]["sql"]
    assert f"ORDER BY\n    {mysql_key} ASC," in mysql["artifacts"][0]["sql"]


@pytest.mark.parametrize(
    ("let_lines", "key", "code"),
    [
        ((), "foo()", "PIE-S2103"),
        ((), '-"x"', "PIE-S2105"),
        (("a = a + 1",), "a", "PIE-S2330"),
    ],
)
def test_order_key_with_its_own_error_gets_no_constant_key_error(
    let_lines: tuple[str, ...],
    key: str,
    code: str,
) -> None:
    result = analysis(POSTGRES_PREFIX + _keyed_body(key, let_lines))

    assert [diagnostic.code for diagnostic in result.diagnostics] == [code]


def test_order_keys_reading_fields_lets_or_windows_are_not_constant() -> None:
    body = (
        "query selected:\n"
        "    from users\n"
        "    let bucket = id + 1\n"
        "    select:\n"
        "        id\n"
        "        position = row_number() window(order by id)\n"
        "    order by:\n"
        "        bucket\n"
        "        position\n"
        "        lower(email) desc\n"
    )

    assert analysis(POSTGRES_PREFIX + body).diagnostics == ()


def test_ir_defaults_and_normalized_order_items_are_stable() -> None:
    no_order = _sql(POSTGRES_PREFIX + _relation_source())
    ordered = _sql(
        POSTGRES_PREFIX + _relation_source(order_items=("created_at desc", "id"))
    )

    assert "ORDER BY" not in no_order
    assert ordered == no_order + '\nORDER BY\n    "created_at" DESC,\n    "id" ASC'


def test_postgres_and_mysql_render_exact_multiline_order_by() -> None:
    postgres = _emit_postgres(
        _compile_ir(
            POSTGRES_PREFIX + _relation_source(order_items=("created_at desc", "id"))
        )
    )
    mysql = _emit_mysql(
        _compile_ir(
            MYSQL_PREFIX + _relation_source(order_items=("created_at desc", "id"))
        )
    )

    assert postgres["diagnostics"] == []
    assert postgres["artifacts"][0]["sql"] == (
        "SELECT\n"
        '    "id" AS "id"\n'
        'FROM "users"\n'
        "ORDER BY\n"
        '    "created_at" DESC,\n'
        '    "id" ASC'
    )
    assert mysql["diagnostics"] == []
    assert mysql["artifacts"][0]["sql"] == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
        "    `id` AS `id`\n"
        "FROM `users`\n"
        "ORDER BY\n"
        "    `created_at` DESC,\n"
        "    `id` ASC"
    )
    assert not postgres["artifacts"][0]["sql"].endswith("\n")
    assert not mysql["artifacts"][0]["sql"].endswith("\n")


def test_both_backends_render_order_by_before_existing_limit() -> None:
    for prefix, emitter, quote in (
        (POSTGRES_PREFIX, _emit_postgres, '"'),
        (MYSQL_PREFIX, _emit_mysql, "`"),
    ):
        result = emitter(
            _compile_ir(
                prefix
                + _relation_source(
                    order_items=("created_at desc", "id"),
                    limit="100",
                )
            )
        )

        assert result["diagnostics"] == []
        assert result["artifacts"][0]["sql"].endswith(
            "ORDER BY\n"
            f"    {quote}created_at{quote} DESC,\n"
            f"    {quote}id{quote} ASC\n"
            "LIMIT 100"
        )


def test_cli_text_and_json_v1_carry_order_sql_without_new_options(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    postgres_path = tmp_path / "postgres-order.pietto"
    postgres_path.write_text(
        POSTGRES_PREFIX + _relation_source(order_items=("created_at desc", "id")),
        encoding="utf-8",
    )
    mysql_path = tmp_path / "mysql-order.pietto"
    mysql_path.write_text(
        MYSQL_PREFIX + _relation_source(order_items=("created_at desc", "id")),
        encoding="utf-8",
    )

    assert cli.main(["emit-sql", str(postgres_path), "--dialect", "postgres"]) == 0
    text = capsys.readouterr()
    assert text.err == ""
    assert text.out.endswith('ORDER BY\n    "created_at" DESC,\n    "id" ASC;\n')

    assert (
        cli.main(
            [
                "emit-sql",
                str(mysql_path),
                "--dialect",
                "mysql",
                "--format",
                "json",
            ]
        )
        == 0
    )
    json_output = capsys.readouterr()
    document = json.loads(json_output.out)
    assert json_output.err == ""
    assert document["schema_version"] == 1
    assert document["artifacts"][0]["sql"].endswith(
        "ORDER BY\n    `created_at` DESC,\n    `id` ASC"
    )


def test_internal_order_ir_types_are_not_public_exports() -> None:
    assert not hasattr(sql_api, "OrderItemIR")
    assert not hasattr(sql_api, "OrderDirectionIR")


def test_suffix_and_diagnostic_code_contracts_remain_canonical() -> None:
    repository_text = "\n".join(
        path.read_text(encoding="utf-8")
        for root in ("src", "tests", "docs", "examples", "grammar")
        for path in sorted((REPO_ROOT / root).rglob("*"))
        if path.is_file()
        and "__pycache__" not in path.parts
        and path.suffix in {".py", ".md", ".pietto", ".g4"}
    )

    assert re.search(r"\." + "pie" + r"\b", repository_text) is None
    assert re.search(r"(?<!PIE-)\b[PSIB][0-9]{4}\b", repository_text) is None


def _relation_source(
    *,
    relation_kind: str = "query",
    where: str | None = None,
    projections: tuple[str, ...] = ("id",),
    order_items: tuple[str, ...] = (),
    limit: str | None = None,
) -> str:
    where_clause = "" if where is None else f"    where {where}\n"
    order_clause = ""
    if order_items:
        order_clause = "    order by:\n" + "".join(
            f"        {item}\n" for item in order_items
        )
    limit_clause = "" if limit is None else f"    limit {limit}\n"
    return (
        f"{relation_kind} selected:\n"
        "    from users\n"
        f"{where_clause}"
        "    select:\n"
        + "".join(f"        {projection}\n" for projection in projections)
        + order_clause
        + limit_clause
    )


def _compile_ir(source: str) -> str:
    """The source, once `check` reports no error in it."""
    assert not [item for item in diagnostics(source) if item.severity == "error"]
    return source


def _emit_postgres(source: str) -> dict:
    return _emit(source, "postgres")


def _emit_mysql(source: str) -> dict:
    return _emit(source, "mysql")


def _emit(source: str, dialect: str) -> dict:
    """`emit-sql --format=json`, with only its errors: check's warnings are
    no emission diagnostics."""
    document = run_json("emit-sql", source, "--dialect", dialect)
    document["diagnostics"] = [
        item for item in document["diagnostics"] if item["severity"] == "error"
    ]
    return document


def _sql(source: str) -> str:
    (sql,) = emitted_sql(source).values()
    return sql
