"""Check the integer arithmetic, windows and filtering against synthetic rows in local SQLite."""

from __future__ import annotations

import argparse
from contextlib import closing, redirect_stdout
import io
from itertools import product
import json
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory

from pietto import compiler
from pietto.cli import main as cli

EXAMPLE = Path(__file__).resolve().parents[1] / "examples" / "projects" / "bigquery"
STORAGE = {
    "bigquery": ("INT64", "STRING", "BOOL"),
    "snowflake": ("NUMBER(19,0)", "VARCHAR", "BOOLEAN"),
    "trino": ("BIGINT", "VARCHAR", "BOOLEAN"),
    "redshift": ("BIGINT", "VARCHAR", "BOOLEAN"),
}
QUERIES = """
query totals:
    from sales
    select positive = sum(1 if active else 0), weighted = sum(7 if active else -2)

table sample_rows:
    from sales
    select id, amount, active
    order by id
    limit 5

query positions:
    from sample_rows
    select:
        id
        filled = coalesce(amount, -33)
        scaled = (1 if active else -2) * 2147483647 - 5 + 2
        seq = row_number() window(partition by active order by amount desc nulls first, id)
        place = rank() window(partition by active order by amount desc nulls first)
        dense = dense_rank() window(partition by active order by amount desc nulls first)
    order by id

query neighbors:
    from sample_rows
    let w = window(partition by active order by id)
    let around = window(partition by active order by id rows between 1 preceding and 1 following)
    select:
        id
        seq = row_number() window w
        bucket = ntile(2) window w
        prior = lag(amount, 1, 11) window w
        ahead = lead(amount, 2, 22) window w
        start_value = first_value(amount) window around
        end_value = last_value(amount) window around
        second = nth_value(amount, 2) window around
        n = count(amount) window around
        total = sum(amount) window around
        low = min(amount) window around
        high = max(amount) window around
    qualify seq <= 3
    order by id

query winners:
    from sample_rows
    select id
    qualify row_number() window(partition by active order by amount desc, id) == 1
    order by amount nulls first, id
    limit 1
"""


def statements(target: str, root: Path) -> dict[str, str]:
    """One generated project, compiled both ways. SQL is used unchanged."""
    (root / "pietto.toml").write_bytes((EXAMPLE / "pietto.toml").read_bytes())
    source = root / "sales.pietto"
    header = (
        (EXAMPLE / source.name).read_text(encoding="utf-8").split("query recent:")[0]
    )
    header = header.replace("bigquery.table", target + ".table").replace(
        "example-project.shop", "main"
    )
    header = header.replace(
        "    active: Bool", "    active: Bool\n    sale_key = unique(id)"
    )
    source.write_text(header + QUERIES, encoding="utf-8")
    contract = json.loads((EXAMPLE / "contract.json").read_bytes())
    contract["target"]["family"] = target
    [table] = contract["sources"]
    table["relation"]["namespace"] = "main"
    types = dict(zip(("int64", "utf8", "boolean"), STORAGE[target], strict=True))
    for field in table["fields"]:
        info = field["representation"]
        info["storage"]["kind"] = types[info["domain"]["kind"]]
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")

    with io.TextIOWrapper(io.BytesIO(), encoding="utf-8") as out, redirect_stdout(out):
        status = cli(["emit-sql", str(source), "--dialect", target, "--format", "json"])
        out.flush()
        response = json.loads(out.buffer.getvalue())
    if status:
        raise ValueError(response["diagnostics"])
    batch = compiler.compile_all_sql(
        root, dialect=target, emission_contract="contract.json"
    )
    if batch.status != "VERIFIED":
        raise ValueError(batch.document)
    docs = json.loads(batch.document)["items"]
    names = ("totals", "sample_rows", "positions", "neighbors", "winners")
    sql_by_name = {}
    for name, file, project in zip(names, response["artifacts"], docs, strict=True):
        doc = project["document"]
        if file["name"] != name or project["owner"]["name"] != name:
            raise ValueError(
                f"{target} expected one statement for {name} in source order"
            )
        if doc["target"] != dict(
            family=target, release="offline", environment=[]
        ) or doc["requirements"] != [{"kind": "offline_only"}]:
            raise ValueError(f"{target} {name} lacks the offline profile")
        if file["sql"] != doc["sql"]:
            raise ValueError(f"{target} {name} file and project SQL disagree")
        sql_by_name[name] = file["sql"]
    return sql_by_name


def positions(rows: list[tuple[int, int | None, bool]]) -> list[tuple[int, ...]]:
    """Count predecessors and distinct better scores, with NULL ahead of all scores."""
    result = []
    for key, amount, active in rows:
        better = [
            n
            for _, n, flag in rows
            if flag == active and amount is not None and (n is None or n > amount)
        ]
        tied = sum(k < key and n == amount and flag == active for k, n, flag in rows)
        result.append(
            (
                key,
                -33 if amount is None else amount,
                2147483644 if active else -4294967297,
                1 + len(better) + tied,
                1 + len(better),
                1 + len(set(better)),
            )
        )
    return result


def neighbors(rows: list[tuple[int, int | None, bool]]) -> list[tuple[int | None, ...]]:
    """Read each partition before restricting its rows. NULL is a value for navigation."""
    result = []
    for key, _, active in rows:
        peers = [(k, n) for k, n, flag in rows if flag == active]
        i = sum(k < key for k, _ in peers)
        if i >= 3:
            continue
        values = [n for _, n in peers]
        around = values[max(0, i - 1) : i + 2]
        present = [n for n in around if n is not None]
        result.append(
            (
                key,
                i + 1,
                1 if i < (len(values) + 1) // 2 else 2,
                values[i - 1] if i else 11,
                values[i + 2] if i + 2 < len(values) else 22,
                around[0],
                around[-1],
                around[1] if len(around) > 1 else None,
                len(present),
                sum(present),
                min(present, default=None),
                max(present, default=None),
            )
        )
    return result


def winners(rows: list[tuple[int, int | None, bool]]) -> list[tuple[int]]:
    """Rank descending within each partition, then page the winners ascending."""
    if not rows:
        return []
    first = [
        min(group, key=lambda r: (r[1] is None, -(r[1] or 0), r[0]))
        for flag in (False, True)
        if (group := [row for row in rows if row[2] == flag])
    ]
    result = min(first, key=lambda r: (r[1] is not None, r[1] or 0, r[0]))
    return [(result[0],)]


def verify(target: str, maximum: int) -> int:
    with TemporaryDirectory() as tmp:
        sql = statements(target, Path(tmp))
    count = 0
    with closing(sqlite3.connect(":memory:")) as db:
        # GoogleSQL quotes the full path as one identifier.
        table = '"main.sales"' if target == "bigquery" else '"sales"'
        db.execute(f"CREATE TABLE {table} (id INTEGER, amount INTEGER, active INTEGER)")
        inputs = list(product((None, -1, 0, 1), (True, False)))
        for size in range(maximum + 1):
            for values in product(inputs, repeat=size):
                rows = [(i, n, flag) for i, (n, flag) in enumerate(values, 1)]
                db.execute(f"DELETE FROM {table}")
                db.executemany(f"INSERT INTO {table} VALUES (?,?,?)", reversed(rows))
                positive = sum(flag for _, _, flag in rows)
                expected = {
                    "totals": [(positive, 9 * positive - 2 * size)],
                    "sample_rows": rows[:5],
                    "positions": positions(rows[:5]),
                    "neighbors": neighbors(rows[:5]),
                    "winners": winners(rows[:5]),
                }
                for name, wanted in expected.items():
                    got = db.execute(sql[name]).fetchall()
                    # SQLite can silently promote overflowing integers to REAL.
                    if got != wanted or any(
                        v is not None and not isinstance(v, int)
                        for row in got
                        for v in row
                    ):
                        raise AssertionError((target, name, rows, wanted, got))
                count += 1
    return count


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dialect", choices=STORAGE)
    parser.add_argument("--max-rows", type=int, choices=range(7), default=4)
    args = parser.parse_args()
    targets = [args.dialect] if args.dialect else list(STORAGE)
    counts = {target: verify(target, args.max_rows) for target in targets}
    print(
        json.dumps(
            {"local_sqlite": sqlite3.sqlite_version, "datasets": counts}, sort_keys=True
        )
    )


if __name__ == "__main__":
    main()
