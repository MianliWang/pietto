from __future__ import annotations

from pathlib import Path
import json
import re

import pytest

from _pietto_semantic_expressions import emitted_sql
from scripts import server_faults

REPO_ROOT = Path(__file__).resolve().parents[1]
FAULTS = server_faults.read(server_faults.TABLE)
TAG = re.compile(r"^\s*// server fault: (.+)$", re.MULTILINE)
SINGLE_FILES, PROJECTS = {"pietto-sql"}, {"pietto-emit", "pietto-exec"}
COLUMN_TYPES = {
    "INT": "Int",
    "BIGINT": "Int",
    "DOUBLE": "Float",
    "double precision": "Float",
    "VARCHAR": "Text",
}


def test_the_code_has_a_tag_for_each_open_fault_and_for_no_other() -> None:
    """A repair whose fault the accepted release no longer has is deleted with its tag."""
    pins = json.loads(server_faults.PINS.read_text(encoding="utf-8"))["targets"]
    accepted = {
        "mysql": pins["mysql"]["package_version"],
        "postgres": pins["postgres"]["release"],
    }
    tags: dict[str, set[str]] = {}
    for path in sorted((REPO_ROOT / "rust/crates").glob("*/src/**/*.rs")):
        for names in TAG.findall(path.read_text(encoding="utf-8")):
            for name in names.split(", "):
                tags.setdefault(name, set()).add(path.relative_to(REPO_ROOT).as_posix())

    names = [fault["name"] for fault in FAULTS]
    assert len(set(names)) == len(names)
    for fault in FAULTS:
        measured = accepted[fault["server"]] in fault["wrong"] + fault["right"]
        assert measured, f"{fault['name']}: run it on the accepted release"
        assert not set(fault["wrong"]) & set(fault["right"]), fault["name"]
        is_open = accepted[fault["server"]] in fault["wrong"]
        assert bool(fault["code"]) == is_open, fault["name"]
    assert {
        fault["name"]: set(fault["code"]) for fault in FAULTS if fault["code"]
    } == tags


def test_a_repair_names_the_writer_of_each_mode_or_says_why_one_has_none() -> None:
    """A fault that is gone takes the repair of single files and of projects with it."""
    for fault in FAULTS:
        crates = {path.split("/")[2] for path in fault["code"]}
        alone = crates <= SINGLE_FILES or crates <= PROJECTS
        assert ("one_mode" in fault) == (alone and bool(crates)), fault["name"]


def test_each_fault_has_the_sql_of_a_probe_or_says_that_it_is_withheld() -> None:
    for fault in FAULTS:
        texts = [fault.get(part) for part in ("statement", "repaired", "expected")]
        if fault.get("withheld"):
            assert texts == [None] * 3, fault["name"]
            assert "connection" in fault["what"], fault["name"]
        else:
            assert None not in texts and texts[0] != texts[1], fault["name"]


@pytest.mark.parametrize(
    ("statement", "repaired", "state"),
    [
        (["2", "1"], ["1", "2"], "gone"),
        (["1"], ["1", "2"], "there"),
        (["ERROR 1112"], ["1", "2"], "there"),
        (["1", "2"], ["2"], "REPAIR FAILS"),
    ],
)
def test_a_probe_says_whether_the_fault_and_its_repair_hold(
    statement: list[str], repaired: list[str], state: str
) -> None:
    answers = {"statement": statement, "repaired": repaired, "setup": []}

    class Scripted(server_faults.Server):
        def ready(self) -> None: ...

        def sql(self, text: str, *args: str) -> list[str]:
            return answers.get(text.strip().split("\n")[-1], [])

    fault = {name: name for name in answers} | {
        "session": "one setting",
        "expected": ["1", "2"],
    }
    assert server_faults.probe(Scripted("mysql", "image"), fault)[0] == state
    answers["setup"] = ["ERROR 1064"]
    assert server_faults.probe(Scripted("mysql", "image"), fault)[0] == "SETUP FAILS"


@pytest.mark.parametrize("setting", ["one setting", "big_tables", "tmp_table_size"])
def test_a_statement_that_loses_its_connection_is_withheld(setting: str) -> None:
    class Scripted(server_faults.Server):
        def ready(self) -> None: ...

        def sql(self, text: str, *args: str) -> list[str]:
            if text.endswith("statement"):
                return ["ERROR 2013" if setting in text else "1"]
            return ["2"] if text.endswith("repaired") else []

    fault = {part: part for part in ("setup", "statement", "repaired")} | {
        "session": "one setting",
        "expected": ["2"],
    }
    server = Scripted("mysql", "image")
    assert server_faults.probe(server, fault)[0] == "WITHHOLD"
    assert server_faults.probe(server, fault | {"withheld": True})[0] == "there"


@pytest.mark.parametrize(
    ("state", "code"),
    [("there", 0), ("SETUP FAILS", 2), ("REPAIR FAILS", 1), ("WITHHOLD", 1)],
)
def test_the_exit_code_tells_a_wrong_row_from_a_run_that_failed(
    state: str, code: int, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(server_faults.Server, "docker", lambda *_, **__: (True, "1\n"))
    monkeypatch.setattr(server_faults, "probe", lambda *_: (state, []))
    assert server_faults.main(["mysql", "text-cut-at-a-longer-letter"]) == code

    monkeypatch.setattr(
        server_faults.Server, "docker", lambda *_, **__: (False, "no such image")
    )
    with pytest.raises(SystemExit) as stopped:
        server_faults.main(["mysql", "text-cut-at-a-longer-letter"])
    assert stopped.value.code == 2


# A program over the tables of a row, and what stands in its SQL and in the row's `repaired`.
FORMS = {
    "lookup-from-one-arm-of-an-or": (
        """
    from c
    inner join a on c.z == a.z
    inner join b on (c.n == a.x and b.n == a.x + 0) or (b.n == a.x + 0 and b.z > 2)
    select total = count()
""",
        "n = COALESCE x, x",
    ),
    "rounded-index-key": (
        """
    let y = t
    from t
    left join y on y.a == t.b
    where t.b == 1.50
    select t.id, k = y.id
""",
        "a = b AND a <= b AND a >= b",
    ),
    "clamped-hash-join-key": (
        """
    from t
    inner join u on t.a == u.b
    select t.a, u.b
""",
        "a = b AND a <= b AND a >= b",
    ),
    "equality-beside-a-null-safe-one": (
        """
    from t
    inner join u on same_value(t.a, u.a) and t.a == u.a
    select t.id, k = u.id
""",
        "COALESCE a, a <=> a AND a <=> COALESCE a, a AND a = a",
    ),
    "extreme-by-another-collation": (
        """
    from t
    where s == "open"
    select last = max(id)
""",
        "MAX COALESCE id",
    ),
    "constants-compared-by-the-collation-of-a-column": (
        """
    from t
    where (id < 5 and s == "open" or id == 7) and s == "Open"
    select n = count()
""",
        "COLLATE utf8mb4_0900_bin AND COALESCE s =",
    ),
    "pushed-null-test-of-a-day": (
        """
    from u
    where d is None
    select n = count()

table u:
    union all a, b
""",
        "WHERE d <=> NULL",
    ),
    "other-zero-missed-in-an-index": (
        """
    from t
    where x == 0.0
    select last = max(id), n = count()
""",
        "x >= 0.0e0 AND x <= 0.0e0",
    ),
    "two-zeros-as-keys": (
        """
    from t
    group by x, s
    select x, s, n = count()
""",
        "GROUP BY x + 0, s",
    ),
    "two-zeros-in-a-lookup": (
        """
    from o
    where any(r.x == o.x and r.s == o.s for r in a)
    select id
""",
        "WHERE x + 0 = x + 0 AND s",
    ),
    "output-computed-before-its-filter": (
        """
    from g
    where v > 0
    select id

table g:
    from t
    where b != 0
    select id, v = a / b
""",
        "CASE WHEN b <> 0 THEN CASE WHEN b = 0 AND a IS NOT NULL THEN",
    ),
    "test-moved-to-an-equal-column": (
        """
    from u
    inner join t on t.s == u.s
    where u.s < 50 and u.a / u.b > 0
    select u.id
""",
        "CASE WHEN s < 50 THEN CASE WHEN b = 0 AND a IS NOT NULL THEN",
    ),
    "distinct-count-beside-a-window": (
        """
    from t
    group by a
    select a, n = count_distinct(b), m = count() window(order by a)
""",
        "GROUP BY a, COALESCE a, a",
    ),
    "float-sum-past-the-largest": (
        """
    from t
    select s = sum(x)
""",
        "CASE WHEN ABS SUM x < 1e300 THEN SUM x + 0e0 ELSE SUM x * 0.5e0 * 2e0 END",
    ),
    "average-fails-by-its-squares": (
        """
    from t
    select m = avg(x)
""",
        "SUM x + 0.0 / COUNT x",
    ),
    "any-value-of-a-later-group-under-rollup": (
        """
    from t
    inner join u on t.a == u.id
    group by rollup(t.k)
    select k = t.k, n = count()
""",
        "k COLLATE utf8mb4_0900_bin AS k, COUNT * AS n",
    ),
    "rollup-of-one-row-in-a-derived-table": (
        """
    from t
    where id == 2
    group by rollup(a)
    select a, s = sum(v)
""",
        "WITH ROLLUP UNION ALL SELECT NULL, NULL HAVING COUNT * = 0",
    ),
    "self-joined-key-in-a-total": (
        """
    let u = t
    from t
    inner join u on u.id == t.id
    group by rollup(t.x, u.x)
    select x = t.x, y = u.x, n = count()
""",
        "SELECT x + 0 AS x, y + 0 AS y, n AS n FROM SELECT",
    ),
    "constant-key-in-a-total": (
        """
    from t
    let c = Float(2.5)
    group by rollup(id, c)
    select id, c, n = count()
""",
        "SELECT id AS id, c + 0 AS c, n AS n FROM SELECT id AS id, COALESCE CAST '2.5' "
        "AS float8, CAST '2.5' AS float8 AS c, COUNT * AS n",
    ),
    "key-of-a-merged-table-taken-for-another": (
        """
    from p
    inner join b on b.id == p.boss
    group by rollup(p.x, b.x)
    select y = b.x, n = count()

table b:
    from p
    select p.id, p.x
""",
        "GROUP BY x + 0, COALESCE x, x + 0 WITH ROLLUP",
    ),
    "literal-taken-for-a-key-under-rollup": (
        """
    from x
    group by rollup(b, k, n)
    select b, y = any(o.b > 0 for o in group)

table x:
    from t
    select b, k = 0, n = 0.0
""",
        "GROUP BY b, COALESCE k, k, COALESCE n, n WITH ROLLUP",
    ),
    "two-keys-of-one-item-under-rollup": (
        """
    from w
    group by rollup(a, b)
    select a, b, f = grouping(b), n = count()

table w:
    from t
    select a = k, b = k
""",
        "GROUP BY a, COALESCE b, b WITH ROLLUP",
    ),
    "tested-key-known-under-rollup": (
        """
    from d
    where any(x.o == d.id and x.k == d.k for x in r)
    group by rollup(k)
    select k, f = grouping(k), n = count()

table d:
    from o
    select id, k = 1 if a is None else 2
""",
        "CASE WHEN a <=> NULL THEN 1 ELSE 2 END AS k",
    ),
}


@pytest.mark.parametrize("name", FORMS)
def test_a_repaired_text_has_the_form_that_pietto_writes(name: str) -> None:
    query, form = FORMS[name]
    [fault] = [fault for fault in FAULTS if fault["name"] == name]
    program = ""
    for table, columns in re.findall(r"CREATE TABLE (\w+) \((.*)\);", fault["setup"]):
        program += f"shape {table.title()}Row:\n"
        for column, kind in re.findall(
            r"(\w+) (DECIMAL\(\d+, \d+\)|double precision|[A-Z]+)", columns
        ):
            if kind not in ("KEY", "NULL"):
                kind = COLUMN_TYPES.get(kind, kind.title())
                program += f"    {column}: {kind} | None\n"
        connector = f'{fault["server"]}.table("{table}")'
        program += f"source {table}: {table.title()}Row = {connector}\n\n"

    written = emitted_sql(program + "query q:" + query, fault["server"])["q"]

    # The historical repair shows just the overflow guard. Only this query
    # additionally needs the new zero for an empty sum in the emitted SQL.
    emitted_form = (
        f"COALESCE {form}, 0e0" if name == "float-sum-past-the-largest" else form
    )
    for sql, expected in ((written, emitted_form), (fault["repaired"], form)):
        bare = re.sub(r'\b[a-z_]\w*\.(?=[a-z])|[()";]', " ", sql.replace("`", ""))
        text = f" {' '.join(bare.split())} ".replace(" ,", ",")
        assert f" {expected} " in text, sql
