from __future__ import annotations

from pathlib import Path

import _pietto_cli_public as cli_public

SOURCE = (
    "shape User:\n"
    "    email: Text | None\n"
    "    age: Int\n"
    "    deleted_at: Timestamp | None\n"
    'source users: User = mysql.table("app.users")\n'
)


def test_matches_relation_fails_closed_without_approximation(tmp_path: Path) -> None:
    run = cli_public.emit_sql(
        tmp_path,
        SOURCE + "table matching:\n"
        "    from users\n"
        '    where matches(email, "@")\n'
        "    select:\n"
        "        email\n",
        "mysql",
        "--format",
        "json",
    )

    assert run.code == 1
    assert run.json["artifacts"] == []
    assert [(d["code"], d["message"]) for d in run.json["diagnostics"]] == [
        (
            "PIE-B1000",
            "MySQL SQL emission is not implemented for RelationIR: matching."
            " Unsupported MySQL function call: matches",
        )
    ]
