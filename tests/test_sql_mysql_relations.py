from __future__ import annotations

from pathlib import Path

import _pietto_cli_public as cli_public
import pytest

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


LOUD = """table loud:
    from users
    select:
        name = upper(email)
        mail = email
        age
"""


@pytest.mark.parametrize(
    ("before", "body", "kept"),
    [
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        name\n"
            '    select:\n        who = name\n        n = count()\n    having who == "A"\n',
            ["loud"],
            id="another label",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        name\n"
            '    select:\n        who = lower(name)\n        n = count()\n    having who == "a"\n',
            ["loud"],
            id="inside an output",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        name\n        mail\n"
            '    select:\n        who = name\n        name = mail\n        n = count()\n    having who == "A"\n',
            ["loud"],
            id="its name is another output",
        ),
        pytest.param(
            LOUD + "table again:\n    from loud\n    select:\n        who = name\n",
            "    from again\n    group by:\n        who\n"
            '    select:\n        x = who\n        n = count()\n    having x == "A"\n',
            ["again"],
            id="through a plain column",
        ),
        pytest.param(
            LOUD,
            "    from users\n    let l = loud\n    inner join l on users.age == l.age\n"
            "    group by:\n        l.name\n"
            '    select:\n        who = lower(l.name)\n        n = count()\n    having who == "a"\n',
            ["loud"],
            id="a joined input",
        ),
        pytest.param(
            LOUD,
            "    from users\n    let l = loud\n    inner join l on users.age == l.age\n"
            "    group by:\n        l.name\n"
            '    select:\n        who = l.name\n        n = count()\n    having who == "A" or n > 1\n',
            ["loud"],
            id="a joined input beside an aggregate",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        mail\n        age\n"
            "    select:\n        who = mail\n        mail = age\n        n = count()\n",
            ["loud"],
            id="a stored key whose name is another output",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    let low = lower(name)\n    group by:\n        low\n        name\n"
            '    select:\n        who = trim(low)\n        n = count()\n    having who == "a"\n',
            ["loud"],
            id="inside a key computed from that key",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    let low = lower(name)\n    group by:\n        low\n"
            '    select:\n        who = trim(low)\n        n = count()\n    having who == "a"\n',
            [],
            id="inside a computed key, which MIN reads",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        name\n"
            '    select:\n        name\n        n = count()\n    having name == "A"\n',
            [],
            id="its own label",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        mail\n"
            '    select:\n        who = mail\n        n = count()\n    having who == "a"\n',
            [],
            id="a stored column",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        name\n"
            "    select:\n        who = name\n        n = count()\n    having n > 1\n",
            [],
            id="an aggregate",
        ),
        pytest.param(
            "table sizes:\n    from users\n    group by:\n        age\n    select:\n        age\n        n = count()\n",
            "    from sizes\n    group by:\n        n\n"
            "    select:\n        size = n\n        m = count()\n    having size > 1\n",
            [],
            id="a grouped input",
        ),
    ],
)
def test_a_grouped_reader_materializes_a_cte_that_mysql_would_misread(
    tmp_path: Path, before: str, body: str, kept: list[str]
) -> None:
    """MySQL merges a CTE into its reader, where an output with the name of another group
    key replaces it in GROUP BY, and a HAVING finds a computed key only as a SELECT item
    of its name: else it refuses the key (1054) or keeps the wrong groups. A LIMIT of
    every row stops the merge; a statement that MySQL reads as authored keeps its SQL."""
    run = cli_public.emit_sql(
        tmp_path,
        SOURCE + before + "query result:\n" + body,
        "mysql",
        "--format",
        "json",
    )

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    definitions = sql.split("\n)\n")[0].split("\n),\n")
    assert [
        item.removeprefix("WITH ").split(" AS ")[0].strip("`")
        for item in definitions
        if item.endswith("\nLIMIT 18446744073709551615")
    ] == kept


@pytest.mark.parametrize("form", ("inline", "chained", "named"))
def test_one_select_has_at_most_the_windows_that_mysql_takes(
    tmp_path: Path, form: str
) -> None:
    def emit(count: int) -> cli_public.Run:
        names = range(1, count)
        if form == "inline":
            lets, uses = "", ["window(order by age)"] * count
        elif form == "chained":
            lets = "    let w0 = window(order by age)\n" + "".join(
                f"    let w{n} = window w{n - 1}\n" for n in names
            )
            uses = [f"window w{count - 1}"]
        else:
            # Each key is a CAST, whose AS is no window.
            lets = "".join(
                f"    let w{n} = window(order by Float(age))\n" for n in range(count)
            )
            uses = [f"window w{n}" for n in range(count)]
        items = "".join(
            f"        r{n} = row_number() {use}\n" for n, use in enumerate(uses)
        )
        return cli_public.emit_sql(
            tmp_path,
            f"{SOURCE}table ranked:\n    from users\n{lets}    select:\n{items}",
            "mysql",
            "--format",
            "json",
        )

    assert emit(127).code == 0
    run = emit(128)
    assert (run.code, run.codes, run.json["artifacts"]) == (1, ["PIE-B1000"], [])
    assert (
        "more than 127 windows in one SELECT" in run.json["diagnostics"][0]["message"]
    )
