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


def test_matches_relation_uses_case_sensitive_native_regexp(tmp_path: Path) -> None:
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

    assert run.code == 0, run.json
    assert run.json["diagnostics"] == []
    (artifact,) = run.json["artifacts"]
    assert "WHERE REGEXP_LIKE(`email`, '@', 'c')" in artifact["sql"]
