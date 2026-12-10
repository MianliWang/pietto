from __future__ import annotations

import pietto.sql as sql_api


def test_mysql_render_helpers_stay_out_of_the_public_sql_api() -> None:
    for name in (
        "quote_identifier",
        "quote_qualified_identifier",
        "render_literal",
    ):
        assert name not in sql_api.__all__
