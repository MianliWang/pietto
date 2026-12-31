"""Public project SQL compile entry: compile_sql / compile_all_sql.

Each document is compared with the stdout bytes and exit code of
``pietto emit-sql --project ... --format json`` run through ``cli.main`` with
independently spelled argv (and once in a real child process) by the same
interpreter. Faults injected with monkeypatch are labelled as stubs.
"""

from __future__ import annotations

import contextlib
import dataclasses
import inspect
import io
import json
import re
import sqlite3
import subprocess
import sys
from collections import Counter, deque
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_check_project as checked
import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission as probe
import _pietto_sql_sqlite as sqlite
from pietto import cli, compiler, execution
from pietto.compiler import SqlEmission, compile_all_sql, compile_sql
import _pietto_project_package as package_tree
import _pietto_cli_public as cli_public
from _pietto_semantic_join_asof import CANONICAL, project_contract

TARGETS = ("postgres", "mysql")
POLICIES = {"preserve_literals": "preserve", "bind_safe_literals": "bind-safe"}
EXITS = {"VERIFIED": 0, "BLOCKED": 1, "INPUT_REJECTED": 2}


def run(argv: list[str]) -> tuple[int, bytes, str]:
    out = io.TextIOWrapper(io.BytesIO(), encoding="utf-8", newline="")
    err = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cli.main(["emit-sql", *argv])
    out.flush()
    return code, out.buffer.getvalue(), err.getvalue()


def project(
    tmp_path: Path,
    target: str,
    case: str = "G_emission_table_bag",
    variant: str = "bag",
    extra: str = "",
) -> tuple[Path, str]:
    item = probe.fixture(target, case, variant)
    root = tmp_path / f"{target}-{case}-{variant}"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content + extra, encoding="utf-8")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    return root, POLICIES[item["policy"]]


def single(target: str, **change: str) -> dict[str, Any]:
    arguments = {
        "module": "main.pietto",
        "kind": "table",
        "name": "result",
        "dialect": target,
        "emission_contract": "contract.json",
    }
    return {**arguments, **change}


def space_argv(root: Path | str, values: dict[str, str], *, batch: bool) -> list[str]:
    argv = ["--project", str(root), *(["--all"] if batch else [])]
    for key, value in values.items():
        argv += ["--" + key.replace("_", "-"), value]
    return [*argv, "--format", "json"]


def same(emission: SqlEmission, argv: list[str]) -> dict[str, Any]:
    """The emission is the command's stdout, status and exit code."""
    code, out, err = run(argv)
    assert (emission.document, err) == (out, "")
    assert type(emission.document) is bytes and emission.document.endswith(b"\n")
    document = json.loads(emission.document)
    assert emission.status == document["status"] and code == EXITS[emission.status]
    return document


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "duckdb", "sqlite"))
def test_recursive_let_preserves_rows_and_source_checks(
    tmp_path: Path, dialect: str
) -> None:
    if dialect in TARGETS:
        fixture = probe.fixture(dialect, "Q_values_rows", "top")
        header = fixture["source"].split("query result:", 1)[0]
        contract = json.loads(fixture["contract"])
        table = "rows"
    else:
        target = duckdb if dialect == "duckdb" else sqlite
        header, contract, table = target.HEADER, target.contract(), "orders"

    (tmp_path / "pietto.toml").write_text(probe.CONFIG)
    options = single(dialect, kind="query")

    def compile_report(text: str, *, physical: bool = False) -> dict[str, Any]:
        inputs = contract if physical else contract | {"sources": []}
        (tmp_path / "contract.json").write_text(json.dumps(inputs))
        (tmp_path / "main.pietto").write_text(text)
        return same(
            compile_sql(tmp_path, **options),
            space_argv(tmp_path, options, batch=False),
        )

    # Two parallel edges reach 2. Both paths continue to NULL and back
    # to 1, but neither can follow the edge starting at NULL.
    for mode, types, suffix, rows in [
        ("distinct", "", "", ["1", "2", "None"]),
        (
            "all limit 2",
            ", depth: Int",
            ", depth",
            ["1, 0", "2, 1", "2, 1", "None, 2", "1, 2", "None, 2", "1, 2"],
        ),
    ]:
        start = "query result:\n    let walk:\n        "
        end = f"    from walk\n    select vertex{suffix}\n"
        graph = compile_report(
            start
            + f"""recursive union {mode}:
            anchor 1
            step 1, 2
            step 1, 2
            step 2, None
            step 2, 1
            step None, 9
"""
            + end
        )
        explicit = compile_report(
            start
            + f"values(vertex: Int | None{types}):\n"
            + "".join(f"            {row}\n" for row in rows)
            + end
        )
        assert graph["status"] == explicit["status"] == "VERIFIED"
        assert graph["sql"] == explicit["sql"]
        assert graph["columns"][0]["nullable"] is True
        assert graph["request"]["contract"]["sources"] == []

    walk = (
        header
        + f"""query result:
    let walk:
        recursive union all limit 2:
            anchor {table}.id
            step {table}.id, {table}.id
    from walk
    select vertex, depth
"""
    )
    assert compile_report(walk)["status"] != "VERIFIED"
    result = compile_report(walk, physical=True)
    assert result["status"] == "VERIFIED"
    assert result["sql"].count("UNION ALL") == 2
    assert result["sql"].count("INNER JOIN") == 2
    assert [c["label"] for c in result["columns"]] == ["vertex", "depth"]

    closure = walk.replace("all limit 2", "distinct").replace("vertex, depth", "vertex")
    assert compile_report(closure)["status"] != "VERIFIED"
    result = compile_report(closure, physical=True)
    assert result["status"] == "VERIFIED", result
    assert "WITH RECURSIVE " in result["sql"]
    assert "UNION ALL" not in result["sql"]
    assert [c["label"] for c in result["columns"]] == ["vertex"]
    if dialect in TARGETS:
        requirements = result["requirements"]
        assert any(r["kind"] == "recursive_with_bytes" for r in requirements)
        (operation,) = [r for r in requirements if r["kind"] == "set_operation"]
        assert operation["evidence"][0]["kind"] == "recursive_union"
        assert operation["evidence"][0]["quantifier"] == "distinct"
        assert operation["evidence"][0]["operands"] == 2
    for column in ("depth", "edge_key"):
        hidden = closure.replace("select vertex", f"select {column}")
        assert compile_report(hidden, physical=True)["status"] != "VERIFIED"


@pytest.mark.parametrize("dialect", checked.TARGETS)
def test_composite_walk_preserves_the_key_and_types_the_padded_path(
    tmp_path: Path, dialect: str
) -> None:
    connector = checked.CONNECTORS[dialect]
    seeds = checked.source(
        dialect, "main.pietto", "seeds", {"name": "Text?", "id": "Int"}
    )
    edges = checked.source(
        dialect,
        "main.pietto",
        "edges",
        {"src": "Text?", "src_id": "Int", "dst": "Text?", "dst_id": "Int"},
    )
    contract = checked.contract(dialect, seeds, edges)
    options = single(dialect, kind="query")

    def report(mode: str, suffix: str = "") -> dict[str, Any]:
        text = f"""shape Seed:
    name: Text | None
    id: Int
shape Edge:
    src: Text | None
    src_id: Int
    dst: Text | None
    dst_id: Int
source seeds: Seed = {connector.format("seeds")}
source edges: Edge = {connector.format("edges")}
query result:
    let walk:
        recursive union {mode}:
            anchor (seeds.name, seeds.id)
            step (edges.src, edges.src_id), (edges.dst, edges.dst_id)
    from walk
    select vertex_1, vertex_2{suffix}
"""
        checked.write(tmp_path, {"main.pietto": text}, contract)
        return same(
            compile_sql(tmp_path, **options),
            space_argv(tmp_path, options, batch=False),
        )

    vertex = [("vertex_1", "Text", True), ("vertex_2", "Int", False)]
    path = [
        ("depth", "Int", False),
        ("path_0_1", "Text", True),
        ("path_0_2", "Int", False),
        ("path_1_1", "Text", True),
        ("path_1_2", "Int", True),
        ("path_2_1", "Text", True),
        ("path_2_2", "Int", True),
    ]
    for mode, extra in (
        ("distinct", []),
        ("distinct as distances", [("distance", "Int", True)]),
        ("all limit 2 as paths", path),
        ("all limit 0 as distances", [("distance", "Int", True)]),
    ):
        doc = report(mode, "".join(f", {name}" for name, _, _ in extra))
        assert doc["status"] == "VERIFIED", doc
        assert [
            (c["label"], c["logical_type"]["name"], c["nullable"])
            for c in doc["columns"]
        ] == vertex + extra
        if mode.startswith("distinct") and dialect in TARGETS:
            sql = doc["sql"].encode()
            roles = ("walk_equal", "walk_and", "walk_bound", "walk_increment")
            compared = [b" = ", b" AND ", b" = "]
            if mode.endswith("distances"):
                # The first walk only counts the vertices that it reaches.
                compared = [*compared, b" + 1", *compared, b" AND ", b" < "]
            assert [
                sql[r["start"] : r["end"]] for r in doc["ranges"] if r["role"] in roles
            ] == compared

    contract["sources"].pop()
    missing = report("all limit 0 as distances", ", distance")
    assert missing["status"] == "BLOCKED" and "sql" not in missing
    assert missing["blockers"][0]["subject"]["detail"] == "source_mapping_missing"
    contract["sources"].append(edges)
    contract["target"]["release"] = "0.0.0"
    mismatch = report("distinct")
    assert mismatch["status"] == "BLOCKED" and "sql" not in mismatch
    assert mismatch["blockers"][0]["subject"]["detail"] == "target_release_mismatch"


@pytest.mark.parametrize("dialect", TARGETS)
@pytest.mark.parametrize(
    ("mode", "column"),
    (
        ("distinct as distances", "distance"),
        ("all limit 0", "depth"),
        ("all limit 2 as distances", "distance"),
        ("all limit 2 as paths", "path_1"),
    ),
)
def test_table_walk_keeps_structural_literals_out_of_the_slots(
    tmp_path: Path, dialect: str, mode: str, column: str
) -> None:
    body = f"""query result:
    let walk:
        recursive union {mode}:
            anchor rows.id
            step rows.id, rows.id
    from walk
    where False
    select {column}, extra = 7
"""
    item = probe.parameterized_fixture(dialect, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    options = single(dialect, kind="query", literal_policy="bind-safe")
    document = same(
        compile_sql(tmp_path, **options), space_argv(tmp_path, options, batch=False)
    )
    assert document["status"] == "VERIFIED", document
    # A zero-step walk has another false predicate inside its generated SQL.
    assert [slot["value"] for slot in document["fixed_values"]] == [False, "7"]


@pytest.mark.parametrize("dialect", ("duckdb", "sqlite"))
def test_table_closure_visits_vertices_once_across_cycles(
    tmp_path: Path, dialect: str
) -> None:
    """Compare both embedded renderers to an independent graph traversal."""
    target = duckdb if dialect == "duckdb" else sqlite
    read = "duckdb.arrow" if target is duckdb else "sqlite.table"
    header = f"""shape Seed:
    node: Int | None
shape Edge:
    src: Int | None
    dst: Int | None
source seeds: Seed = {read}("seeds")
source edges: Edge = {read}("edges")
"""
    body = """query result:
    let walk:
        recursive union distinct:
            anchor seeds.node
            step edges.src, edges.dst
    from walk
    select vertex

query direct:
    from seeds
    inner join edges on seeds.node == edges.src
    select edges.dst
"""
    contract = target.contract(
        target.source_entry("seeds", (("node", "Int", True),)),
        target.source_entry("edges", (("src", "Int", True), ("dst", "Int", True))),
    )
    root = target.write(tmp_path / "graph", body, contract, header)
    options = single(dialect, kind="query")
    doc = same(compile_sql(root, **options), space_argv(root, options, batch=False))
    assert doc["status"] == "VERIFIED"
    (column,) = doc["columns"]
    assert column["label"] == "vertex" and column["nullable"] is True
    distances = body.replace("distinct:", "distinct as distances:").replace(
        "select vertex", "select vertex, distance"
    )
    graph = target.write(tmp_path / "distances", distances, contract, header)
    shortest = same(
        compile_sql(graph, **options), space_argv(graph, options, batch=False)
    )
    assert shortest["status"] == "VERIFIED", shortest
    if target is duckdb:
        db = pytest.importorskip("duckdb").connect(config={"temp_directory": ""})
        seeds, edges = "pietto_arrow_0", "pietto_arrow_1"
        fields = "c0 BIGINT", "c1 BIGINT, c2 BIGINT"
    else:
        db = sqlite3.connect(":memory:")
        seeds, edges = "seeds", "edges"
        fields = "node INTEGER", "src INTEGER, dst INTEGER"
    with contextlib.closing(db):
        db.execute(
            f"CREATE {'TEMP ' if target is duckdb else ''}TABLE {seeds}({fields[0]})"
        )
        db.execute(
            f"CREATE {'TEMP ' if target is duckdb else ''}TABLE {edges}({fields[1]})"
        )
        assert db.execute(doc["sql"]).fetchall() == []
        assert db.execute(shortest["sql"]).fetchall() == []
        roots = [0, 0, -(2**63)]
        links = [
            *((i, i + 1) for i in range(20)),
            (0, 1),
            (1, 1),
            (2, 1),
            (20, 0),
            (20, None),
            (None, 42),
            (42, 43),
            (43, 42),
            (-(2**63), 2**63 - 1),
        ]
        db.executemany(f"INSERT INTO {seeds} VALUES (?)", [(v,) for v in roots])
        db.executemany(f"INSERT INTO {edges} VALUES (?, ?)", links)
        distance: dict[int | None, int] = dict.fromkeys(roots, 0)
        todo = deque(distance)
        while todo:
            v = todo.popleft()
            for src, dst in links:
                if v is not None and src == v and dst not in distance:
                    distance[dst] = distance[v] + 1
                    todo.append(dst)
        rows = db.execute(doc["sql"]).fetchall()
        assert Counter(rows) == Counter((v,) for v in distance)
        assert Counter(db.execute(shortest["sql"]).fetchall()) == Counter(
            distance.items()
        )

        # A new physical name must reach both plans in a warm batch.
        session = compiler.ProjectSession(root)
        batch: dict[str, Any] = dict(dialect=dialect, emission_contract="contract.json")
        original = compile_all_sql(session, **batch)
        assert original.status == "VERIFIED"
        if target is sqlite:  # DuckDB reads registered Arrow columns by ordinal.
            db.execute("ALTER TABLE edges RENAME COLUMN dst TO next_node")
        contract["sources"][1]["fields"][1]["column"] = "next_node"
        (root / "contract.json").write_bytes(json.dumps(contract).encode())
        rebound = compile_all_sql(session, **batch)
        assert rebound.status == "VERIFIED" and rebound != original
        assert rebound == compile_all_sql(root, **batch)
        walk, direct = json.loads(rebound.document)["items"]
        assert Counter(db.execute(walk["document"]["sql"]).fetchall()) == Counter(rows)
        assert Counter(db.execute(direct["document"]["sql"]).fetchall()) == Counter(
            (dst,)
            for seed in roots
            for src, dst in links
            if seed is not None and seed == src
        )


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "duckdb", "sqlite"))
def test_a_package_root_is_compiled_as_the_command_compiles_it(
    tmp_path: Path, dialect: str
) -> None:
    """PC6: a schema-4 root is compiled with its whole package tree. Its
    package at mount ``.`` keeps each module's path, so each document equals
    the one of the schema-2 project with the same modules, the dependency's
    at its K; the dependency emits nothing."""
    if dialect == "duckdb":
        root = duckdb.write(
            tmp_path / dialect, duckdb.filtered(">="), duckdb.contract()
        )
    elif dialect == "sqlite":
        root = sqlite.write(tmp_path / dialect, sqlite.PROJECTION, sqlite.contract())
    else:
        root, _ = project(tmp_path, dialect)
    dependency = package_tree._TreePackage("deps/model", "model")
    for asset, content in dependency.assets:
        (root / dependency.path).mkdir(parents=True, exist_ok=True)
        (root / dependency.path / asset).write_bytes(content)
    (root / "pietto.toml").write_bytes(
        b'schema_version = 2\n[sources]\ninclude = ["*.pietto", "deps/model/*.pietto"]\n'
    )
    values = single(dialect, kind="query" if dialect == "duckdb" else "table")
    batch: dict[str, Any] = {"dialect": dialect, "emission_contract": "contract.json"}
    expected = compile_sql(root, **values), compile_all_sql(root, **batch)
    assert [emission.status for emission in expected] == ["VERIFIED", "VERIFIED"]
    session = compiler.ProjectSession(root)
    assert compile_sql(session, **values) == expected[0]
    package_tree._write_package_tree(
        root,
        dependency,
        package_tree._TreePackage(
            ".",
            "shop",
            assets=(("main.pietto", (root / "main.pietto").read_bytes()),),
            dependencies=("deps/model",),
        ),
    )
    emission = compile_sql(root, **values)
    same(emission, space_argv(root, values, batch=False))
    everything = compile_all_sql(root, **batch)
    same(everything, space_argv(root, batch, batch=True))
    assert (emission, everything) == expected
    assert compile_all_sql(session, **batch) == everything
    current = compile_sql(session, **values)
    assert current == compile_sql(session, **values) == emission
    # Revalidate both manifests, even when every selected source is unchanged.
    for path in (root, root / dependency.path):
        manifest = path / "pietto-package.toml"
        original = manifest.read_bytes()
        manifest.write_bytes(original + b"# changed\n" if path != root else b"")
        refusal = compile_sql(session, **values)
        assert refusal.status != "VERIFIED"
        assert refusal == compile_sql(root, **values)
        manifest.write_bytes(original)
        assert compile_sql(session, **values) == emission
    asset, content = dependency.assets[0]
    path = root / dependency.path / asset
    assert compile_all_sql(session, **batch) == everything
    path.write_bytes(content + b"\n")
    blocked_batch = compile_all_sql(session, **batch)
    assert blocked_batch.status != "VERIFIED"
    assert blocked_batch == compile_all_sql(root, **batch)
    rejected = compile_sql(session, **values)
    assert rejected.status != "VERIFIED"
    assert rejected == compile_sql(root, **values)
    path.write_bytes(content)
    assert compile_sql(session, **values) == emission


@pytest.mark.parametrize("target", TARGETS)
def test_project_left_join_warning_preserves_verified_sql(
    tmp_path: Path, target: str
) -> None:
    source = (
        CANONICAL.replace("postgres.table", f"{target}.table")
        .replace("asof left join", "left join")
        .replace(
            "    select order_id",
            "    where price.amount_cents > 0 and price.amount_cents < 42\n"
            "    select order_id",
        )
    )
    root = cli_public.project(
        tmp_path, {"main.pietto": source, "contract.json": project_contract(target)}
    )
    checked = cli_public.run("check", "main.pietto", "--format", "json", cwd=root)
    assert checked.codes == ["PIE-S2383"]
    values = single(target, kind="query", name="order_prices")
    emission = compile_sql(root, **values)
    document = same(emission, space_argv(root, values, batch=False))
    assert document["status"] == "VERIFIED"
    assert document["diagnostics"] == checked.json["diagnostics"]
    sql = document["sql"]
    assert sql.index(" LEFT JOIN ") < sql.index(" WHERE ")
    assert " INNER JOIN " not in sql
    batch: dict[str, Any] = {"dialect": target, "emission_contract": "contract.json"}
    result = same(compile_all_sql(root, **batch), space_argv(root, batch, batch=True))
    assert [item["document"] for item in result["items"]] == [document]

    # The existing artifact limit counts the full document, including warnings.
    def limited(limit: int) -> SqlEmission:
        contract = json.loads(project_contract(target))
        contract["environment"].append(
            {
                "key": "resource_limits",
                "scope": "statement",
                "value": {"artifact_bytes": limit},
            }
        )
        (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
        return compile_sql(root, **values)

    # Setting a limit adds a premise to the document itself, with the limit's digits.
    size = len(limited(len(emission.document) * 2).document)
    size = len(limited(size).document)
    exact = limited(size)
    assert exact.status == "VERIFIED" and len(exact.document) == size
    assert json.loads(exact.document)["sql"] == sql
    short = limited(size - 1)
    assert short.status == "BLOCKED"
    blocked = json.loads(short.document)
    assert blocked["diagnostics"] == document["diagnostics"]
    assert [(b["code"], b["subject"]["detail"]) for b in blocked["blockers"]] == [
        ("PIE-B1007", "artifact_byte_limit_exceeded")
    ]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "case,variant,kind,status,form",
    (
        ("G_emission_table_bag", "bag", "table", "VERIFIED", "v1"),
        ("Q_query_parameters", "preserve", "query", "VERIFIED", "v2"),
        ("L_emission_blocked", "bool_domain", "query", "BLOCKED", "v1"),
        ("K_emission_rejected", "duplicate_selector", "query", "INPUT_REJECTED", "v1"),
    ),
)
def test_single_emission_is_the_command_document(
    tmp_path: Path, target, case, variant, kind, status, form
) -> None:
    root, policy = project(tmp_path, target, case, variant)
    values = single(target, kind=kind, literal_policy=policy)
    emission = compile_sql(root, **values)
    document = same(emission, space_argv(root, values, batch=False))
    assert (emission.status, document["format"]) == (
        status,
        f"pietto.sql-emission.{form}",
    )
    # The guide reads the statement as the document's top-level "sql".
    assert ("sql" in document) == (status == "VERIFIED")


def test_duckdb_emission_is_the_command_document(tmp_path: Path) -> None:
    """AD78.03: the DuckDB adapter's documents are the command's bytes."""
    root = duckdb.write(tmp_path / "duckdb", duckdb.filtered(">="), duckdb.contract())
    values = single("duckdb", kind="query")
    document = same(compile_sql(root, **values), space_argv(root, values, batch=False))
    assert (document["status"], document["format"]) == (
        "VERIFIED",
        "pietto.sql-emission.v2",
    )
    batch: dict[str, Any] = {"dialect": "duckdb", "emission_contract": "contract.json"}
    emission = compile_all_sql(root, **batch)
    assert same(emission, space_argv(root, batch, batch=True))["status"] == "VERIFIED"
    blocked = compile_sql(root, **values, literal_policy="bind-safe")
    assert (
        same(
            blocked,
            space_argv(root, values | {"literal_policy": "bind-safe"}, batch=False),
        )["status"]
        == "BLOCKED"
    )


def test_sqlite_emission_is_the_command_document(tmp_path: Path) -> None:
    """PL.47: the SQLite adapter's documents are the command's bytes."""
    root = sqlite.write(tmp_path / "sqlite", sqlite.PROJECTION, sqlite.contract())
    values = single("sqlite", kind="table")
    document = same(compile_sql(root, **values), space_argv(root, values, batch=False))
    assert (document["status"], document["sql"]) == ("VERIFIED", sqlite.PROJECTION_SQL)
    batch: dict[str, Any] = {"dialect": "sqlite", "emission_contract": "contract.json"}
    emission = compile_all_sql(root, **batch)
    assert same(emission, space_argv(root, batch, batch=True))["status"] == "VERIFIED"
    blocked = compile_sql(root, **values, literal_policy="bind-safe")
    assert (
        same(
            blocked,
            space_argv(root, values | {"literal_policy": "bind-safe"}, batch=False),
        )["status"]
        == "BLOCKED"
    )


@pytest.mark.skipif(sys.platform != "linux", reason="reads /proc")
@pytest.mark.parametrize(
    ("target", "policy", "word", "table"),
    (
        ("postgres", "preserve", "sql_byte_limit_exceeded", False),
        ("postgres", "bind-safe", "artifact_byte_limit_exceeded", False),
        ("mysql", "preserve", "sql_byte_limit_exceeded", False),
        ("mysql", "bind-safe", "artifact_byte_limit_exceeded", False),
        # DuckDB refuses `bind-safe` before it reads a text. It writes a single query and
        # one that reads a table in two ways.
        ("duckdb", "preserve", "sql_byte_limit_exceeded", False),
        ("duckdb", "preserve", "sql_byte_limit_exceeded", True),
    ),
)
def test_the_calls_of_a_def_share_its_long_text(
    tmp_path: Path, target: str, policy: str, word: str, table: bool
) -> None:
    """A thousand calls of a `def` that holds 600 KB of text took 0.6 GB and more, a copy
    of the text or a few for each call, before the limit of the SQL or of its document."""
    rows, text = ("orders", "note") if target == "duckdb" else ("rows", "text")
    calls = "".join(f"        v{i} = g({text})\n" for i in range(1000))
    extra = (
        "def g(t: Text | None) -> Bool | None:\n"
        f'    return t == "{"z" * 600_000}"\n\n'
        f"{'table wide' if table else 'query long'}:\n"
        f"    from {rows}\n    select:\n{calls}"
    )
    if table:
        names = "".join(f"        v{i}\n" for i in range(1000))
        extra += f"\nquery long:\n    from wide\n    select:\n{names}"
    if target == "duckdb":
        root = duckdb.write(tmp_path / "duckdb", extra, duckdb.contract())
    else:
        root, _ = project(tmp_path, target, extra=extra)
        contract = json.loads((root / "contract.json").read_text(encoding="utf-8"))
        protocol = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}[target]
        contract["environment"].append(
            {"key": "parameter_protocol", "scope": "statement", "value": protocol}
        )
        (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    code = (
        "import sys\n"
        "from pietto.compiler import compile_sql\n"
        "result = compile_sql(sys.argv[1], module='main.pietto', kind='query',"
        " name='long', dialect=sys.argv[2], emission_contract='contract.json',"
        " literal_policy=sys.argv[3])\n"
        "print(result.document.decode())\n"
        "print(open('/proc/self/status').read().split('VmHWM:')[1].split()[0])\n"
    )
    done = subprocess.run(
        [sys.executable, "-c", code, str(root), target, policy],
        capture_output=True,
        text=True,
        check=True,
    )
    document, peak = done.stdout.rsplit("\n", 2)[:2]
    blockers = json.loads(document)["blockers"]
    assert [(b["code"], b["subject"]["detail"]) for b in blockers] == [
        ("PIE-B1007", word)
    ]
    assert int(peak) < 400 * 1024


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "duckdb", "sqlite"))
def test_rewrite_rules_are_the_command_documents(tmp_path: Path, dialect: str) -> None:
    """PL.161 (6): with `v1` PostgreSQL keeps the default document, every other
    target is BLOCKED with one more PIE-B1003, and the API returns the command's."""
    if dialect in TARGETS:
        root, _ = project(tmp_path, dialect)
    else:
        adapter = duckdb if dialect == "duckdb" else sqlite
        root = adapter.write(tmp_path / dialect, adapter.PROJECTION, adapter.contract())
    default = compile_sql(root, **single(dialect))
    batch: dict[str, Any] = {"dialect": dialect, "emission_contract": "contract.json"}
    for rules in ("off", "v1"):
        values = single(dialect, rewrite_rules=rules)
        emission = compile_sql(root, **values)
        document = same(emission, space_argv(root, values, batch=False))
        everything = compile_all_sql(root, **batch, rewrite_rules=rules)
        items = same(
            everything, space_argv(root, batch | {"rewrite_rules": rules}, batch=True)
        )
        assert [item["document"] for item in items["items"]] == [document]
        if rules == "off" or dialect == "postgres":
            assert emission == default and default.status == "VERIFIED"
            continue
        assert emission.status == "BLOCKED"
        assert [(b["code"], b["subject"]["detail"]) for b in document["blockers"]] == [
            ("PIE-B1003", "rewrite_rules_not_admitted")
        ]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
def test_both_literal_policies_and_a_path_object_root(
    tmp_path: Path, target: str, policy: str
) -> None:
    root, _ = project(tmp_path, target)
    values = single(target, literal_policy=policy)
    emission = compile_sql(Path(root), **values)
    assert same(emission, space_argv(root, values, batch=False))["status"] == "VERIFIED"
    if policy == "preserve":
        default = single(target)
        assert compile_sql(str(root), **default) == emission
        assert same(emission, space_argv(root, default, batch=False))


@pytest.mark.parametrize(
    "change,kind",
    (
        ({"emission_contract": "missing.json"}, None),
        ({"dialect": "oracle"}, "usage"),
        ({"kind": "view"}, "usage"),
        ({"literal_policy": "bind_safe"}, "usage"),
        ({"rewrite_rules": "v3"}, "usage"),
        ({"dialect": "oracle", "kind": "view"}, "usage"),
        ({"name": "missing"}, "emission_selector"),
        ({"module": "other.pietto"}, "emission_selector"),
        ({"kind": "query"}, "emission_selector"),
        ({"project": ""}, "usage"),
        ({"project": "absent"}, None),
    ),
)
def test_rejected_values_are_returned_documents(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, change, kind
) -> None:
    root, _ = project(tmp_path, "postgres")
    monkeypatch.chdir(tmp_path)
    change = dict(change)
    target = change.pop("project", root)
    values = single("postgres", **change)
    emission = compile_sql(target, **values)
    document = same(emission, space_argv(target, values, batch=False))
    assert emission.status == "INPUT_REJECTED" and document["cli_errors"]
    if kind is not None:
        assert document["cli_errors"][0]["kind"] == kind


@pytest.mark.parametrize("value", ("--all", "-h", "--help", "--", "-", "--name=x", ""))
def test_option_like_values_stay_values(tmp_path: Path, value: str) -> None:
    root, _ = project(tmp_path, "postgres")
    emission = compile_sql(root, **single("postgres", name=value))
    code, out, err = run(
        [f"--project={root}", "--module=main.pietto", "--kind=table"]
        + [f"--name={value}", "--dialect=postgres"]
        + ["--emission-contract=contract.json", "--literal-policy=preserve"]
        + ["--format=json"]
    )
    assert (emission.document, code, err) == (out, 2, "")
    document = json.loads(out)
    assert document["format"] == "pietto.sql-emission.v1"
    assert document["cli_errors"][0]["kind"] == "emission_selector"
    batch = compile_all_sql(
        root, dialect="postgres", emission_contract="contract.json", name=value
    )
    assert json.loads(batch.document)["format"] == "pietto.sql-emission.batch.v1"
    assert batch.status == "INPUT_REJECTED"


class _Disguised(str):
    """A str subclass whose formatting and str() spell another value."""

    def __format__(self, spec: str) -> str:
        return "result"

    def __str__(self) -> str:
        return "result"


def test_a_str_subclass_is_passed_as_its_string_value(tmp_path: Path) -> None:
    root, _ = project(tmp_path, "postgres")
    values = single("postgres", name=_Disguised("nope"))
    emission = compile_sql(_Disguised(str(root)), **values)
    expected = space_argv(root, single("postgres", name="nope"), batch=False)
    assert same(emission, expected)["cli_errors"][0]["kind"] == "emission_selector"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "selectors",
    ({}, {"kind": "query"}, {"module": "main.pietto", "name": "result"}),
)
def test_batch_is_the_command_batch_in_authority_order(
    tmp_path: Path, target: str, selectors: dict[str, str]
) -> None:
    root, _ = project(
        tmp_path,
        target,
        extra="\nquery selected:\n    from rows\n    select:\n        selected_id = id\n",
    )
    values: dict[str, Any] = {
        **selectors,
        "dialect": target,
        "emission_contract": "contract.json",
    }
    emission = compile_all_sql(root, **values)
    document = same(emission, space_argv(root, values, batch=True))
    owners = [item["owner"] for item in document["items"]]
    expected = [("table", "result"), ("query", "selected")]
    assert owners == [
        {"module": "main.pietto", "kind": kind, "name": name}
        for kind, name in expected
        if all(selectors.get(k, v) == v for k, v in (("kind", kind), ("name", name)))
    ]
    assert emission.status == "VERIFIED"


def test_batch_keeps_every_outcome_and_rejects_an_empty_match(tmp_path: Path) -> None:
    root, _ = project(
        tmp_path,
        "postgres",
        extra="\nquery blocked:\n    from result\n    select:\n        record_id\n",
    )
    values: dict[str, Any] = {
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    emission = compile_all_sql(root, **values)
    document = same(emission, space_argv(root, values, batch=True))
    assert emission.status == "BLOCKED"
    assert [item["document"]["status"] for item in document["items"]] == [
        "VERIFIED",
        "BLOCKED",
    ]
    values["name"] = "missing"
    emission = compile_all_sql(root, **values)
    document = same(emission, space_argv(root, values, batch=True))
    assert emission.status == "INPUT_REJECTED" and document["items"] == []
    assert document["failure"]["cli_errors"][0]["kind"] == "emission_selector"
    values: dict[str, Any] = {"dialect": "oracle", "emission_contract": "contract.json"}
    emission = compile_all_sql(root, **values)
    document = same(emission, space_argv(root, values, batch=True))
    assert document["failure"]["cli_errors"][0]["kind"] == "usage"


def test_constants_are_the_set_values_of_the_command(tmp_path: Path) -> None:
    root, _ = project(tmp_path, "postgres")
    with (root / "main.pietto").open("a", encoding="utf-8") as main:
        main.write('\nleast: Int = 1\nnote: Text = "a"\n')
    given = {"least": "7", "note": " --name=b = 'c'"}
    options = [f"--set={name}={value}" for name, value in given.items()]
    values = single("postgres")
    emission = compile_sql(root, **values, constants=given)
    code, out, err = run([*space_argv(root, values, batch=False), *options])
    assert (emission.document, code, err) == (out, 0, "")
    assert json.loads(out)["request"]["sources"][0]["constants"] == [
        {"name": name, "value": value} for name, value in given.items()
    ]
    assert compile_sql(root, **values, constants={}) == compile_sql(root, **values)

    refused = compile_sql(root, **values, constants={"most": "1"})
    assert refused.status == "INPUT_REJECTED"
    (error,) = json.loads(refused.document)["cli_errors"]
    assert error["message"] == "--set most: no top-level constant most is declared"
    session = compiler.ProjectSession(root)
    assert compile_sql(session, **values, constants=given) == emission
    assert compile_sql(session, **values, constants={"most": "1"}) == refused
    assert compile_sql(session, **values) == compile_sql(root, **values)
    for name in ("", "least=1"):
        with pytest.raises(ValueError, match="is not the name of a constant"):
            compile_sql(root, **values, constants={name: "1"})


def set_identifier_case(contract: Path, target: str) -> None:
    inputs = json.loads(contract.read_bytes())
    case = "quoted_exact" if target == "postgres" else "lower_case_table_names=0"
    inputs["environment"].append(
        {"key": "identifier_case", "scope": "statement", "value": case}
    )
    contract.write_bytes(json.dumps(inputs).encode())


@pytest.mark.parametrize("target", TARGETS)
def test_project_session_rechecks_sources_selection_and_contract(
    tmp_path: Path, target: str
) -> None:
    root, _ = project(tmp_path, target, extra="\nexport table result\n")
    contract = root / "contract.json"
    set_identifier_case(contract, target)
    imported = root / "main.pietto"
    reader = root / "report.pietto"
    source = imported.read_bytes()
    reader.write_text(
        'from "main.pietto" import table result\n\n'
        "query ids:\n    from result\n    select record_id\n",
        encoding="utf-8",
    )
    session = compiler.ProjectSession(root)
    options = single(target, module=reader.name, kind="query", name="ids")

    def compare() -> SqlEmission:
        current = compile_sql(session, **options)
        assert current == compile_sql(root, **options)
        assert compile_all_sql(
            session, dialect=target, emission_contract="contract.json"
        ) == compile_all_sql(root, dialect=target, emission_contract="contract.json")
        return current

    original = compare()
    assert original.status == "VERIFIED"
    imported.write_bytes(source.replace(b"record_id", b"record_no"))
    assert compare().status == "BLOCKED"
    imported.write_bytes(b"\n" + source)
    shifted = compare()
    assert shifted.status == "VERIFIED" and shifted != original
    imported.write_bytes(source)
    extra = root / "a.pietto"
    extra.write_bytes(b"query broken:\n    from missing\n    select id\n")
    assert compare().status == "BLOCKED"
    extra.unlink()
    data = contract.read_bytes()
    contract.write_bytes(b"{}")
    assert compare().status == "INPUT_REJECTED"
    contract.write_bytes(data)
    assert compare() == original

    # A private query outside the import closure can change its labels.
    # Check both the selected statement and the whole-project source receipt.
    private = (
        b'from "main.pietto" import table result\n\n'
        b"query other:\n    from result\n"
        b"    select first_id = record_id, title = display_text\n"
    )
    extra.write_bytes(private)

    def named(**overrides: str) -> dict[str, Any]:
        selected = {**options, **overrides}
        actual = compile_sql(session, **selected)
        assert actual == compile_sql(root, **selected)
        return json.loads(actual.document)

    first = named()
    assert first["status"] == "VERIFIED"
    renamed = private.replace(b"first_id", b"last_id")
    for content in (renamed, renamed + b"\n", b"\n" + renamed):
        extra.write_bytes(content)
        changed = named()
        assert changed["sql"] == first["sql"]
        assert changed["request"]["sources"][0] == {
            "module": extra.name,
            "byte_count": len(content),
            "sha256": sha256(content).hexdigest(),
        }
    other = named(module=extra.name, name="other")
    assert other["columns"][0]["label"] == "last_id"
    extra.write_bytes(private)
    assert named() == first
    assert compare().status == "VERIFIED"
    # Changing just a label can invalidate the *unselected* query too.
    for bad in (
        private.replace(b"first_id", b"title"),
        private.replace(b"first_id", b"display_text").replace(b"title = ", b""),
        private.replace(b"record_id", b"bad_field"),
        private.replace(b"import table result", b"import table result, table result"),
    ):
        extra.write_bytes(bad)
        blocked = named()
        assert blocked["status"] == "BLOCKED" and blocked["diagnostics"]
        extra.write_bytes(private)
        assert named() == first
    order = b"    order by first_id\n"
    extra.write_bytes(private + order)
    assert named()["status"] == "VERIFIED"
    extra.write_bytes(renamed + order)
    broken = named()
    assert broken["status"] == "BLOCKED"
    assert broken["diagnostics"][0]["code"] == "PIE-S2102"


@pytest.mark.parametrize("target", TARGETS)
def test_project_session_reuses_independent_declarations(
    tmp_path: Path, target: str
) -> None:
    extra = f"""
shape Pair:
    first: Int
    second: Int
source pairs: Pair = {target}.table("pairs")
table spare:
    from pairs
    where first > 1
    select first_col = first
export table result, source pairs
"""
    root, _ = project(tmp_path, target, extra=extra)
    set_identifier_case(root / "contract.json", target)
    main = root / "main.pietto"
    original = main.read_bytes()
    report = root / "report.pietto"
    private = (
        b'from "main.pietto" import table result, source pairs\n'
        b"query spare:\n    from pairs\n    select mark = pairs.first\n"
    )
    selected = b"\nquery ids:\n    from result\n    select shown = record_id\n"
    options = single(target, module=report.name, kind="query", name="ids")
    session = compiler.ProjectSession(root)

    def compare(content: bytes, status: str = "VERIFIED") -> dict[str, Any]:
        report.write_bytes(content)
        actual = compile_sql(session, **options)
        assert actual == compile_sql(root, **options)
        assert actual.status == status
        return json.loads(actual.document)

    before = compare(private + selected)
    main.write_bytes(original.replace(b"first_col = first", b"other = second"))
    renamed = private.replace(b"mark = pairs.first", b"renamed = pairs.second")
    after = compare(renamed + selected)
    assert after["sql"] == before["sql"] and after["columns"] == before["columns"]
    assert [s["sha256"] for s in after["request"]["sources"]] == [
        sha256(path.read_bytes()).hexdigest() for path in (main, report)
    ]
    main.write_bytes(original.replace(b"> 1", b"> 20"))
    assert compare(private + selected)["sql"] == before["sql"]
    main.write_bytes(original.replace(b"> 1", b'> "text"'))
    bad_filter = compare(private + selected, "BLOCKED")
    assert bad_filter["diagnostics"][0]["code"] == "PIE-S2105"
    assert bad_filter["diagnostics"][0]["location"]["path"] == main.name
    main.write_bytes(original)
    assert compare(private + selected) == before
    # A moved statement and the selected output itself need the current
    # declaration even though its inputs still resolve.
    assert compare(b"\n" + renamed + selected)["sql"] == before["sql"]
    changed = compare(renamed + selected.replace(b"shown", b"fresh"))
    assert changed["columns"][0]["label"] == "fresh"
    for edit in (b"pairs.unknown", b"wrong.second"):
        bad = compare(private.replace(b"pairs.first", edit) + selected, "BLOCKED")
        assert bad["diagnostics"][0]["code"] == "PIE-S2102"
        assert bad["diagnostics"][0]["location"]["path"] == report.name
        compare(private + selected)

    # Include readers outside the selected SQL, even when the projection
    # occurs only inside a predicate or a hidden check.
    for reader, code in (
        (b"\nquery later:\n    from spare\n    select mark\n", "PIE-S2102"),
        (
            b"\nquery later:\n    from result\n"
            b"    where any(s.mark == result.record_id for s in spare)\n"
            b"    select record_id\n",
            "PIE-S2102",
        ),
        (
            b"\nquery later:\n    from result\n"
            b"    inner join spare on spare.mark == result.record_id\n"
            b"    select result.record_id\n",
            "PIE-S2335",
        ),
        (b"\ncheck positive:\n    from spare\n    ensure mark > 0\n", "PIE-S2102"),
    ):
        compare(private + selected + reader)
        broken = compare(renamed + selected + reader, "BLOCKED")
        assert broken["diagnostics"][0]["code"] == code
    main.write_bytes(original)
    assert compare(private + selected) == before


@pytest.mark.parametrize("target", TARGETS)
def test_project_session_rechecks_each_reader_of_a_private_projection(
    tmp_path: Path, target: str
) -> None:
    extra = """
table filtered:
    from rows
    where id > 1
    select saved = id
query recent:
    from filtered
    select saved
query report:
    from filtered
    select displayed = saved
"""
    root, _ = project(tmp_path, target, extra=extra)
    set_identifier_case(root / "contract.json", target)
    path = root / "main.pietto"
    text = path.read_bytes()
    session = compiler.ProjectSession(root)

    def compare(name: str, status: str = "VERIFIED") -> dict[str, Any]:
        kind = "table" if name == "result" else "query"
        options = single(target, kind=kind, name=name)
        actual = compile_sql(session, **options)
        assert actual == compile_sql(root, **options)
        assert actual.status == status
        return json.loads(actual.document)

    recent = compare("recent")
    report = compare("report")
    original = compare("result")
    edited = text.replace(b"id > 1", b"id > 40")
    path.write_bytes(edited)
    sibling = compare("result")
    assert sibling["sql"] == original["sql"]
    assert sibling["request"]["sources"][0]["sha256"] == sha256(edited).hexdigest()
    path.write_bytes(edited.replace(b"query report:", b"\n\nquery report:"))
    assert compare("result")["sql"] == original["sql"]
    assert compare("recent")["sql"] != recent["sql"]
    assert compare("report")["sql"] != report["sql"]
    broken = edited.replace(b"saved = id", b"new_id = id")
    path.write_bytes(broken)
    rejected = compare("result", "BLOCKED")
    lines = broken.splitlines()
    assert [
        (d["code"], lines[d["location"]["line"] - 1].strip())
        for d in rejected["diagnostics"]
    ] == [
        ("PIE-S2102", b"select saved"),
        ("PIE-S2102", b"select displayed = saved"),
    ]
    path.write_bytes(text)
    assert compare("result") == original


@pytest.mark.parametrize("target", TARGETS)
def test_project_session_rebinds_physical_columns_and_parameter_ranges(
    tmp_path: Path, target: str
) -> None:
    root, policy = project(
        tmp_path, target, "Q_query_parameters", "bind", extra="\nexport source rows\n"
    )
    options = single(target, kind="query", literal_policy=policy)
    session = compiler.ProjectSession(root)
    left = root / "a.pietto"
    right = root / "z.pietto"
    private = (
        b'from "main.pietto" import source rows\n\n'
        b"query ids:\n    from rows\n    select raw_id = rows.id\n"
    )
    left.write_bytes(private)
    right.write_bytes(private)

    def current() -> dict[str, Any]:
        actual = compile_sql(session, **options)
        assert actual == compile_sql(root, **options)
        assert actual.status == "VERIFIED"
        return json.loads(actual.document)

    first = current()
    left.write_bytes(private.replace(b"raw_id", b"new_id"))
    right.write_bytes(private.replace(b"raw_id = ", b""))
    edited = current()
    for key in ("sql", "columns", "parameters", "parameter_uses", "fixed_values"):
        assert edited[key] == first[key]
    sources = edited["request"]["sources"]
    assert [s["module"] for s in sources] == [left.name, "main.pietto", right.name]
    for i, path in ((0, left), (2, right)):
        assert sources[i]["sha256"] == sha256(path.read_bytes()).hexdigest()

    contract = root / "contract.json"
    mapping = json.loads(contract.read_bytes())
    mapping["sources"][0]["fields"][0]["column"] = "mapped_id"
    contract.write_bytes(json.dumps(mapping).encode())
    mapped = current()
    assert "mapped_id" in mapped["sql"]
    assert mapped["parameter_uses"] != first["parameter_uses"]
    assert mapped["parameters"] == first["parameters"]

    # Fit the document exactly, including the limit's own digits. A source
    # receipt growing by a single digit must now block this same statement.
    limit = {"artifact_bytes": 100_000}
    mapping["environment"].append(
        {"key": "resource_limits", "scope": "statement", "value": limit}
    )
    for _ in range(2):
        contract.write_bytes(json.dumps(mapping).encode())
        limit["artifact_bytes"] = len(compile_sql(root, **options).document)
    contract.write_bytes(json.dumps(mapping).encode())
    exact = compile_sql(session, **options)
    assert exact.status == "VERIFIED" and len(exact.document) == limit["artifact_bytes"]
    left.write_bytes(private.ljust(100, b"\n"))
    blocked = compile_sql(session, **options)
    assert blocked == compile_sql(root, **options)
    assert blocked.status == "BLOCKED"
    assert json.loads(blocked.document)["blockers"][0]["code"] == "PIE-B1007"


def test_session_batch_resolves_a_relative_root_again(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def wide(alias: str) -> str:
        return "".join(
            f"\nquery copy{i}:\n    from rows\n    select {alias} = id\n"
            for i in range(8)
        )

    first, _ = project(tmp_path, "postgres", extra=wide("first_id"))
    other = tmp_path / "other"
    other.mkdir()
    second, _ = project(other, "postgres", extra=wide("other_id"))
    session = compiler.ProjectSession(first.name)
    options: dict[str, Any] = {
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    original = compile_all_sql(first, **options)
    for current in (first, second, first):
        monkeypatch.chdir(current.parent)
        expected = compile_all_sql(current, **options)
        assert expected.status == "VERIFIED"
        assert (expected == original) is (current == first)
        assert compile_all_sql(session, **options) == expected
        assert compile_all_sql(session, **options) == expected


def test_project_session_isolates_concurrent_selectors_and_policies(
    tmp_path: Path,
) -> None:
    root, _ = project(tmp_path, "postgres")
    session = compiler.ProjectSession(root)
    calls = [
        single("postgres"),
        single("postgres", literal_policy="bind-safe"),
        single("postgres", name="missing"),
        single("postgres", rewrite_rules="off"),
    ]
    expected = [compile_sql(root, **options) for options in calls]
    assert expected[0].status == "VERIFIED" and expected[2].status != "VERIFIED"

    def compile_one(index: int) -> SqlEmission:
        return compile_sql(session, **calls[index])

    order = [0, 1, 0, 2, 3, 1, 3, 0]
    with ThreadPoolExecutor(max_workers=4) as pool:
        assert list(pool.map(compile_one, order)) == [expected[i] for i in order]
    assert compile_one(0) == expected[0]


def test_the_frozen_names_signatures_and_fields_are_exact() -> None:
    # The freeze inventory of 0.2.3, the alpha lineage() and compile_request() and
    # `constants` of the calls: a later compatible addition updates it.
    assert compiler.__all__ == (
        "ProjectSession",
        "SqlEmission",
        "compile_all_sql",
        "compile_request",
        "compile_sql",
        "lineage",
    )
    assert [
        str(inspect.signature(call, eval_str=True))
        for call in (compile_sql, compile_all_sql, compiler.compile_request)
    ] == [
        "(project: str | os.PathLike[str], *, module: str, kind: str, name: str,"
        " dialect: str, emission_contract: str, literal_policy: str = 'preserve',"
        " rewrite_rules: str = 'v2',"
        " constants: collections.abc.Mapping[str, str] | None = None,"
        " index_advice: bool = False, statistics: str | None = None)"
        " -> pietto.compiler.SqlEmission",
        "(project: str | os.PathLike[str], *, dialect: str, emission_contract: str,"
        " module: str | None = None, kind: str | None = None,"
        " name: str | None = None, literal_policy: str = 'preserve',"
        " rewrite_rules: str = 'v2',"
        " constants: collections.abc.Mapping[str, str] | None = None)"
        " -> pietto.compiler.SqlEmission",
        "(project: str | os.PathLike[str], *,"
        " request: str | os.PathLike[str] | bytes,"
        " dialect: str, emission_contract: str, literal_policy: str = 'preserve',"
        " rewrite_rules: str = 'v2',"
        " constants: collections.abc.Mapping[str, str] | None = None)"
        " -> pietto.compiler.SqlEmission",
    ]
    assert [field.name for field in dataclasses.fields(SqlEmission)] == [
        "status",
        "document",
    ]


class _BytesPath:
    def __fspath__(self) -> bytes:
        return b"root"


@pytest.mark.parametrize(
    "call,change",
    (
        (compile_sql, {"project": b"root"}),
        (compile_sql, {"project": _BytesPath()}),
        (compile_sql, {"project": None}),
        (compile_sql, {"module": None}),
        (compile_sql, {"kind": b"table"}),
        (compile_sql, {"name": 7}),
        (compile_sql, {"emission_contract": Path("contract.json")}),
        (compile_sql, {"literal_policy": None}),
        (compile_sql, {"rewrite_rules": None}),
        (compile_all_sql, {"rewrite_rules": b"v1"}),
        (compile_all_sql, {"dialect": None}),
        (compile_all_sql, {"name": 7}),
        (compile_all_sql, {"module": Path("main.pietto")}),
        (compile_sql, {"constants": ["least=1"]}),
        (compile_sql, {"constants": {"least": 1}}),
        (compile_all_sql, {"constants": {b"least": "1"}}),
    ),
)
def test_wrong_python_types_raise_before_the_project_is_read(
    tmp_path: Path, call, change
) -> None:
    # No project there: a type error reads nothing, so it is raised first.
    root = tmp_path / "absent"
    values: dict[str, Any] = {
        "project": root,
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    if call is compile_sql:
        values.update(module="main.pietto", kind="table", name="result")
    values.update(change)
    with pytest.raises(TypeError):
        call(values.pop("project"), **values)
    with pytest.raises(TypeError):
        compile_sql(root, dialect="postgres", emission_contract="contract.json")  # type: ignore[call-arg]


# A Float `/` or `%` that the target cannot realize is a classified refusal,
# returned by compile_sql and raised as CompileRejected by compile_query: a
# MySQL `/` by `None` or `%` below another operation, and a PostgreSQL one
# with a `None` operand.
FLOAT_REFUSALS = (
    ("mysql", "ratio / None", "float_division_not_admitted"),
    # S15 opens a MySQL `%` over fields only as a whole SELECT item.
    (
        "mysql",
        "ratio % ratio * ratio",
        "float_remainder_not_admitted",
    ),
    ("postgres", "ratio / None", "float_division_not_admitted"),
    ("postgres", "None % ratio", "float_remainder_not_admitted"),
)


def selected_value(tmp_path: Path, target: str, value: str) -> Path:
    body = "query result:\n    from rows\n    select:\n        id\n"
    item = probe.parameterized_fixture(target, f"{body}        g = {value}\n")
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    return root


@pytest.mark.parametrize(
    "target,value",
    [
        ("mysql", "round(coalesce(ratio, 2.0))"),
        ("mysql", "round(round(coalesce(ratio, 2.0)))"),
        ("mysql", "Text(id)"),
        ("mysql", "replace(text, text, text)"),
        # A round of a signed literal is no computed `round` in either reading.
        ("mysql", "round(round(-2.5) / ratio)"),
        ("mysql", "round(round(-(-2.5)) / ratio)"),
        ("postgres", 'lpad(text, id, "0")'),
    ],
)
def test_compile_query_reads_back_a_form_that_the_sql_writes_more_than_once(
    tmp_path: Path, target: str, value: str
) -> None:
    """A compiled query is replayed from its own records before it is returned."""
    root = selected_value(tmp_path, target, value)
    query = execution.compile_query(root, **single(target, kind="query"))
    assert json.loads(query.emission or b"")["status"] == "VERIFIED"


@pytest.mark.parametrize(
    "name,role", [("latest", "asof"), ("first_amount", "ordered_value")]
)
def test_compile_query_takes_a_proof_by_a_key_that_holds_another_key(
    tmp_path: Path, name: str, role: str
) -> None:
    """A proof takes the first declared key that fits, here not the narrowest one."""
    root = checked.relied(tmp_path, "postgres")
    data = (root / "data.pietto").read_text("utf-8")
    for key, field in (("price_key", "since"), ("placed_key", "placed")):
        wide = f"    {key} = unique(customer_id, {field})\n"
        assert data.count(wide) == 1
        data = data.replace(wide, f"{wide}    by_{field} = unique({field})\n")
    (root / "data.pietto").write_text(data, "utf-8")
    where: dict[str, Any] = {
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    query = execution.compile_query(
        root, module="main.pietto", kind="query", name=name, **where
    )
    assert json.loads(query.emission or b"")["status"] == "VERIFIED"
    rules = compile_sql(root, module="main.pietto", kind="check", name=name, **where)
    assert [
        check["name"]
        for check in json.loads(rules.document)["checks"]
        if role in check["roles"]
    ] == ["prices.price_key" if role == "asof" else "orders.placed_key"]


@pytest.mark.parametrize("target,value,detail", FLOAT_REFUSALS)
def test_compile_query_raises_the_typed_refusal_of_an_unrealized_float_operation(
    tmp_path: Path, target: str, value: str, detail: str
) -> None:
    root = selected_value(tmp_path, target, value)
    values = single(target, kind="query")
    with pytest.raises(execution.CompileRejected) as refused:
        execution.compile_query(root, **values)
    assert refused.value.status == "BLOCKED"
    assert refused.value.emission == compile_sql(root, **values).document
    assert f"blocker PIE-B1003 UNSUPPORTED_RULE: {detail} " in str(refused.value)


def test_compile_query_locates_the_refusal_of_a_filter_before_a_join_and_names_a_way(
    tmp_path: Path,
) -> None:
    """RG-MSGS-2: a filter before a JOIN that carries a Timestamp, which 0.2.3 refused as
    `older`, under a word that Q12 renamed."""
    old, word = "scalar_meaning_requires_field_projection", "field_meaning_not_admitted"
    older = (
        f"pietto.sql-emission.v1 BLOCKED\nblocker PIE-B1003 UNSUPPORTED_RULE: {old}",
        "Use a reviewed direct projection or grouping/order/set form with matching "
        "carriers, or keep this declaration in check/plan; do not widen equality or "
        "coerce operands to force emission.",
    )
    join = "    where any(o.id == rows.id for o in r)\n    inner join r on True\n"
    body = f"    from rows\n    let r = rows\n{join}    select:\n        b = r.ts\n"
    files, _ = probe.temporal_project(tmp_path, "postgres", body, entry="query result:")
    line = files["main.pietto"].partition(join)[0].count("\n") + 1
    with pytest.raises(execution.CompileRejected) as refused:
        execution.compile_query(tmp_path, **single("postgres", kind="query"))
    assert refused.value.status == "BLOCKED"
    head, hint = str(refused.value).split("\n  hint: ")
    assert head == f"{older[0].replace(old, word)} (main.pietto:{line}:11)"
    assert hint != older[1] and "after the last JOIN" in hint


def test_calls_are_independent_and_write_nothing(tmp_path: Path) -> None:
    root, _ = project(tmp_path, "postgres")
    values = single("postgres")

    def snapshot() -> dict[Path, bytes]:
        return {p: p.read_bytes() for p in tmp_path.rglob("*") if p.is_file()}

    before = snapshot()
    first = compile_sql(root, **values)
    main = root / "main.pietto"
    source = main.read_text(encoding="utf-8")
    main.write_text(source.replace("record_id = id", "record_id = missing"))
    broken = compile_sql(root, **values)
    assert broken.status != "VERIFIED"
    main.write_text(source, encoding="utf-8")
    assert compile_sql(root, **values) == first
    assert compile_all_sql(root, dialect="postgres", emission_contract="contract.json")
    assert snapshot() == before


def test_a_closed_standard_output_changes_no_document(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root, _ = project(tmp_path, "postgres")
    values = single("postgres")
    batch: dict[str, Any] = {
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    expected = (compile_sql(root, **values), compile_all_sql(root, **batch))
    # Python 3.14's argparse asks stdout whether it is a terminal unless one
    # of these answers first; the calls never write or ask stdout.
    for name in ("PYTHON_COLORS", "NO_COLOR", "FORCE_COLOR", "TERM"):
        monkeypatch.delenv(name, raising=False)
    closed = io.TextIOWrapper(io.BytesIO())
    closed.close()
    monkeypatch.setattr(sys, "stdout", closed)

    assert (compile_sql(root, **values), compile_all_sql(root, **batch)) == expected


# The storage of each type on PostgreSQL, MySQL, DuckDB and SQLite, and its domain.
FAMILIES = ("postgres", "mysql", "duckdb", "sqlite")
CARRIERS: dict[str, tuple[tuple[str, ...], dict[str, Any]]] = {
    "Int": (
        ("pg_int8", "my_bigint", "arrow_int64", "sqlite_integer"),
        {"kind": "int_range", "min": "-1000", "max": "1000"},
    ),
    "Float": (
        ("pg_float8", "my_double", "arrow_float64", "sqlite_real"),
        {"kind": "finite_float", "format": "binary64"},
    ),
    "Json": (("pg_json", "my_json"), {"kind": "json"}),
    "Decimal(9, 2)": (
        ("pg_numeric", "my_decimal"),
        {"kind": "decimal", "precision": 9, "scale": 2},
    ),
    "Timestamp": (
        (
            "pg_timestamp",
            "my_datetime",
            "arrow_timestamp_us",
            "sqlite_timestamp_text_us",
        ),
        {"kind": "timestamp"},
    ),
    "UUID": (
        (
            "pg_uuid",
            "my_uuid_bytes",
            "arrow_uuid_fixed_size_binary_16",
            "sqlite_uuid_blob",
        ),
        {"kind": "uuid", "encoding": "standard_bytes"},
    ),
    # An enum has no admitted storage: any that the contract's reader takes serves.
    "Mood": (("pg_json", "my_json", "arrow_json_utf8"), {"kind": "json"}),
}


def refused(
    root: Path,
    target: str,
    relations: str,
    edit: Callable[[list[dict[str, Any]]], object] = lambda sources: None,
) -> list[tuple[dict[str, Any], str | None]]:
    """The blockers of the query `result` of `relations` over the sources `rows`
    and `others`, each with the first line of the source text that it stands
    at. `edit` changes the contract's sources."""
    at = FAMILIES.index(target)
    fields = {"id": "Int", "cid": "Int", "price": "Float"}
    if at < 2:
        fields |= {"fee": "Decimal(9, 2)", "doc": "Json"}
    if "mood" in relations:
        fields["mood"] = "Mood"
    if "asof" in relations:
        fields |= {"seen": "Timestamp", "code": "UUID"}
    table = "duckdb.arrow" if target == "duckdb" else f"{target}.table"
    schema = ("app", "app", "arrow", "main")[at]
    text = "enum Mood:\n    up\n    down\n\nshape Row:\n"
    text += "".join(f"    {n}: {t}\n" for n, t in fields.items())
    text += "    row_key = unique(id)\n"
    if "asof" in relations:
        text += "    seen_key = unique(code, seen)\n"
    sources = []
    for name in ("rows", "others"):
        relation = name if at > 1 else f"{schema}.{name}"
        text += f'\nsource {name}: Row = {table}("{relation}")\n'
        described = []
        for n, (field, kind) in enumerate(fields.items()):
            storages, domain = CARRIERS[kind]
            storage = {"kind": storages[at]}
            if kind.startswith("Decimal"):
                storage |= {"precision": 9, "scale": 2}
            representation = {"storage": storage, "nullable": False, "domain": domain}
            described.append(
                {"ordinal": n, "name": field, "column": field}
                | {"representation": representation}
            )
        sources.append(
            {
                "selector": {"module": "main.pietto", "kind": "source", "name": name},
                "relation": {"namespace": schema, "name": name},
                "scan": "arrow_registration" if at == 2 else "relation_rows",
                "fields": described,
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
        )
    edit(sources)
    environment = {
        "client_encoding": ("UTF8", "utf8mb4", "UTF8", "UTF-8")[at],
        "operator_environment": "builtin_only",
    }
    if at < 2:
        case = ("quoted_exact", "lower_case_table_names=0")[at]
        environment["identifier_case"] = case
    text += f"\n{relations}"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    (root / "main.pietto").write_text(text, encoding="utf-8")
    contract = {
        "format": "pietto.emission-contract.v1",
        "target": {
            "family": target,
            "release": ("18.7", "8.4.13", "2.0.1", "3.53.2")[at],
        },
        "sources": sources,
        "environment": [
            {"key": key, "scope": "statement", "value": value}
            for key, value in environment.items()
        ],
    }
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    emission = compile_sql(root, **single(target, kind="query"))
    assert emission.status == "BLOCKED"
    lines = text.splitlines()

    def stands(at: dict[str, Any] | None) -> str | None:
        if at is None:
            return None
        end = at["end_column"] - 1 if at["end_line"] == at["line"] else None
        return lines[at["line"] - 1][at["column"] - 1 : end]

    blockers = json.loads(emission.document)["blockers"]
    return [(blocker, stands(blocker["location"])) for blocker in blockers]


def detail_row(word: str) -> str:
    """The word's row in the table "Detail words" of the diagnostics page."""
    page = Path(__file__).parents[1] / "docs/spec/diagnostics.md"
    pattern = rf"^\| `{re.escape(word)}` \|.*$"
    (row,) = re.findall(pattern, page.read_text(encoding="utf-8"), re.M)
    return row


ROWS = "query result:\n    from rows\n"
JOINED = ROWS + "    inner join others on others.id == rows.cid"
ITEMS = "    select:\n        id\n        n = "
BOTH = ("postgres", "mysql")
RANKED = "table ranked:\n    from rows\n    select:\n        id\n        part = percent_rank() window(order by id)\n\n"
RUNNING = "sum(part) window(order by id)"
FIRST = "first_value(1) window(order by id)"
SPREAD = "table spread:\n    from rows\n    group by cid\n    select cid, dev = stddev(price)\n\n"
LAG = "lag(rows.price, 1, rows.price) window(order by rows.id)"
# The earlier query lists the fields in another order than its source.
REORDERED = (
    "table some:\n    from rows\n    select id, price, cid\n\n"
    "query result:\n    from some\n    select distinct id\n    order by price\n"
)
SIDES = "".join(
    f"table {name}:\n    from rows\n    select id, mood\n\n" for name in "ab"
)
WINDOW = "the item that holds the window |"
UNPLACED = "its blocker has no location"
DECLARED = "on SQLite it stands at the declaration of the selected query"
IN_QUALIFY = "or written in a `qualify`, is an exception to that column"
# targets, relations, word, a phrase of the word's row (or one of the last three,
# of the text above the table), the source text where the blocker stands
PLACES: tuple[tuple[tuple[str, ...], str, str, str, str | None], ...] = (
    (
        BOTH,
        f"{ROWS}{ITEMS}count() window()\n",
        "window_key_missing",
        WINDOW,
        "n = count() window()",
    ),
    (
        BOTH,
        f"{JOINED}\n    select n = count() window()\n",
        "window_key_missing",
        UNPLACED,
        None,
    ),
    (
        BOTH,
        f"{ROWS}{ITEMS}lag(1) window(order by id)\n",
        "window_value_not_admitted",
        WINDOW,
        "n = lag(1) window(order by id)",
    ),
    (
        BOTH,
        f'{JOINED}\n    select n = nth_value("a", 2) window(order by rows.id)\n',
        "window_value_not_admitted",
        UNPLACED,
        None,
    ),
    (
        BOTH,
        f"{RANKED}query result:\n    from ranked\n{ITEMS}{RUNNING}\n",
        "float_aggregate_range_proof_missing",
        WINDOW,
        f"n = {RUNNING}",
    ),
    (
        ("sqlite",),
        f"{JOINED}\n    select n = {LAG}\n",
        "window_not_admitted",
        DECLARED,
        "query result:",
    ),
    (
        BOTH,
        f"{ROWS}    select id\n    qualify count() window() > 1\n",
        "window_key_missing",
        IN_QUALIFY,
        None,
    ),
    (
        ("sqlite",),
        f"{ROWS}    select id\n    qualify avg(price) window(order by id rows between 1 preceding and current row) > 1.0\n",
        "window_not_admitted",
        IN_QUALIFY,
        "query result:",
    ),
    (
        ("sqlite",),
        f"{ROWS}    asof left join others"
        " on others.code == rows.code and others.seen <= rows.seen\n"
        "    select id = others.id\n",
        "join_condition_not_admitted",
        "asof join",
        "asof left join others on others.code == rows.code and others.seen <= rows.seen",
    ),
    (
        ("sqlite",),
        f"{ROWS}    where id > 1 and price % price > id\n    select id\n",
        "expression_not_admitted",
        "right after a `-` | the expression |",
        "price % price",
    ),
    (
        ("duckdb",),
        f"{ROWS}    let z = price % price\n    select id, z\n",
        "select_expression_not_admitted",
        "on DuckDB also the refused part of a `let`",
        "price % price",
    ),
    (
        ("duckdb",),
        f"{SIDES}query result:\n    union all a, b\n",
        "select_expression_not_admitted",
        "for a set operation whose shape is refused too |",
        "query result:",
    ),
    (
        ("duckdb",),
        f"{ROWS}{ITEMS}cume_dist() window(order by cid)\n    qualify n % 2.0 < cid\n",
        "filter_predicate_not_admitted",
        "the `where`, `having` or `qualify`, or the refused part of one",
        "n % 2.0",
    ),
    (
        BOTH,
        f"{ROWS}    where nullif(None, None) is None\n    select id\n",
        "expression_evidence_missing",
        "the clause that holds the part",
        "where nullif(None, None) is None",
    ),
    (
        BOTH,
        f"{ROWS}    let z = None\n    select id\n",
        "expression_evidence_missing",
        "or the declaration |",
        "query result:",
    ),
    (
        BOTH,
        f"{ROWS}    group by doc\n    select doc, n = count()\n",
        "group_key_type_not_admitted",
        "inside an aggregate: `Bytes` and `Json` on PostgreSQL and MySQL",
        "doc",
    ),
    (
        ("mysql",),
        f"{SPREAD}query result:\n    from spread\n    select distinct dev, cid\n",
        "variance_key_not_admitted",
        "| the key, or the set operation |",
        "dev",
    ),
    *(
        (targets, REORDERED, word, "| the ORDER BY item |", "price")
        for targets, word in (
            (BOTH, "hidden_order_key_not_admitted"),
            (("duckdb", "sqlite"), "order_key_not_admitted"),
        )
    ),
)


@pytest.mark.parametrize(
    "target,relations,word,said,text",
    [
        pytest.param(target, *case, id=f"{target}-{n}-{case[1]}")
        for n, (targets, *case) in enumerate(PLACES)
        for target in targets
    ],
)
def test_a_blocker_stands_where_the_detail_words_table_says(
    tmp_path: Path, target: str, relations: str, word: str, said: str, text: str | None
) -> None:
    """Places that differ between clauses and targets, each beside what the
    page says of them. `check` accepts these programs, so no row calls the
    blocker a defect of Pietto."""
    found = refused(tmp_path / "project", target, relations)
    assert (word, text) in [(b["subject"]["detail"], at) for b, at in found]
    page = Path(__file__).parents[1] / "docs/spec/diagnostics.md"
    section = page.read_text(encoding="utf-8").split("\n## Detail words\n")[1]
    above = " ".join(section.split("\n| ")[0].split())
    row = detail_row(word)
    codes = {b["code"] for b, _ in found if b["subject"]["detail"] == word}
    assert all(f"`{code}`" in row for code in codes)
    assert said in (above if said in (UNPLACED, DECLARED, IN_QUALIFY) else row)
    assert "defect" not in row


@pytest.mark.parametrize("target", BOTH)
def test_a_contract_mistake_is_named_beside_the_check_that_it_breaks(
    tmp_path: Path, target: str
) -> None:
    """A check of Pietto's own records that a contract mistake breaks is not
    reported beside the mistake: a wrong `nullable`, a missing source and a
    missing field, with one related location, are each one blocker."""
    relations = f"{ROWS}    where id > 1\n    select id\n"
    found = refused(
        tmp_path / "null",
        target,
        relations,
        lambda s: s[0]["fields"][0]["representation"].update(nullable=True),
    )
    assert [(b["subject"]["detail"], at) for b, at in found] == [
        ("contract_nullability_mismatch", "id: Int"),
    ]
    assert "| repair each blocker with a public word" in detail_row("internal_<label>")

    declared = f'source rows: Row = {target}.table("app.rows")'
    found = refused(tmp_path / "source", target, relations, lambda s: s.pop(0))
    assert [(b["subject"]["detail"], at) for b, at in found] == [
        ("source_mapping_missing", declared),
    ]
    assert "| the source declaration |" in detail_row("source_mapping_missing")

    found = refused(
        tmp_path / "field", target, relations, lambda s: s[0]["fields"].pop()
    )
    assert [(b["subject"]["detail"], at, len(b["related"])) for b, at in found] == [
        ("contract_fields_mismatch", declared, 1),
    ]
    assert "left out or out of order |" in detail_row("contract_fields_mismatch")

    decimal = {"kind": CARRIERS["Decimal(9, 2)"][0][FAMILIES.index(target)]}
    found = refused(
        tmp_path / "storage",
        target,
        f"{ROWS}    select distinct price, id\n",
        lambda s: s[0]["fields"][2]["representation"].update(
            storage=decimal | {"precision": 9, "scale": 2}
        ),
    )
    assert [(b["subject"]["detail"], at) for b, at in found] == [
        ("distinct_field_not_admitted", "price"),
        ("contract_storage_mismatch", "price: Float"),
    ]
    assert "does not fit stands beside it | the SELECT item |" in (
        detail_row("distinct_field_not_admitted")
    )


# The program compiles, on the default path and for execution, in a child process
# that ends at the timeout. The result is the most memory the process held, in MiB.
def compiles_in_seconds(tmp_path: Path, item: dict[str, Any]) -> int:
    (tmp_path / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (tmp_path / file).write_text(content, encoding="utf-8")
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    call = f"('.', **{single('postgres', kind='query')!r})"
    child = subprocess.run(
        [
            sys.executable,
            "-I",
            "-c",
            "from pietto import compiler, execution\n"
            f"print(compiler.compile_sql{call}.status)\n"
            f"execution.compile_query{call}\n"
            "try: status = open('/proc/self/status').read()\n"
            "except OSError: status = 'VmHWM: 0'\n"
            "print(status.split('VmHWM:')[1].split()[0])",
        ],
        cwd=tmp_path,
        capture_output=True,
        check=False,
        text=True,
        timeout=60,
    )
    assert (child.returncode, child.stderr) == (0, "")
    status, peak = child.stdout.split()
    assert status == "VERIFIED"
    return int(peak) >> 10


# Each relation reads the one before it twice, so the paths to `rows` double with
# each of the 18 levels. When the compiler followed each path, one program took
# minutes and gigabytes; it takes a second.
@pytest.mark.parametrize("grouped", (False, True))
def test_relations_that_read_the_one_before_twice_compile_in_seconds(
    tmp_path: Path, grouped: bool
) -> None:
    group, count = (
        ("    group by {0}.id\n", "        n = count()\n") if grouped else ("", "")
    )
    levels = "".join(
        f"query t{n}:\n    from {read}\n    let x = {read}\n"
        f"    inner join x on {read}.id == x.id\n{group.format(read)}"
        f"    select:\n        id = {read}.id\n{count}"
        for n, read in enumerate(["rows", *(f"t{n}" for n in range(17))])
    )
    compiles_in_seconds(
        tmp_path,
        probe.parameterized_fixture(
            "postgres",
            f"{levels}query result:\n    from t17\n    select:\n        id\n",
        ),
    )


# Only `x7` is matched on one of the two keys, so each other JOIN pairs both of `x`
# with every key of the rows before it: 2 to the 20th pairs. The compiler keeps a
# bounded number. The JOIN after `x7` ends 256 keys, each of which leads to `x7`.
def test_joins_that_match_no_key_of_rows_with_two_compile_in_seconds(
    tmp_path: Path,
) -> None:
    joins = "".join(f"    let x{n} = rows\n" for n in range(20)) + "".join(
        f"    inner join x{n} on rows.{field} == x{n}.{field}\n"
        for n in range(20)
        for field in ["id" if n == 7 else "money"]
    )
    item = probe.parameterized_fixture(
        "postgres",
        f"query result:\n    from rows\n{joins}    select:\n        id = rows.id\n",
    )
    keys = "    by_id = unique(id)\n    by_text = unique(text)\nsource rows"
    item["source"] = item["source"].replace("source rows", keys, 1)
    compiles_in_seconds(tmp_path, item)


# Nine JOINs that match no key give `t0` 1,024 keys, and each of 14 tables keeps them all.
# While each key that may be None stated its dependency again at each level this program
# took 570 MiB; it takes 260.
@pytest.mark.skipif(sys.platform != "linux", reason="reads VmHWM of /proc")
@pytest.mark.parametrize(
    ("kind", "nullable"), (("inner", True), ("right", False), ("full", False))
)
def test_tables_that_keep_many_keys_compile_in_little_memory(
    tmp_path: Path, kind: str, nullable: bool
) -> None:
    joined = [f"x{n}" for n in range(9)]
    keys = {
        f"{key}_{row}": f"{row}.{key}"
        for row in ["rows", *joined]
        for key in ("id", "text")
    }
    tables = (
        "table t0:\n    from rows\n"
        + "".join(f"    let {x} = rows\n" for x in joined)
        + "".join(f"    inner join {x} on rows.money == {x}.money\n" for x in joined)
        + "    select:\n        link = rows.id\n"
        + "".join(f"        {name} = {value}\n" for name, value in keys.items())
    )
    for n in range(1, 15):
        tables += (
            f"table t{n}:\n    from t{n - 1}\n"
            f"    {kind} join rows on t{n - 1}.link == rows.id\n"
            f"    select:\n        link = rows.id\n        ratio{n} = rows.ratio\n"
            + "".join(f"        {name} = t{n - 1}.{name}\n" for name in keys)
        )
        keys[f"ratio{n}"] = ""
    item = probe.parameterized_fixture(
        "postgres", f"{tables}query result:\n    from t14\n    select:\n        link\n"
    )
    item["source"] = item["source"].replace(
        "source rows", "    by_text = unique(text)\nsource rows", 1
    )
    if nullable:
        contract = json.loads(item["contract"])
        for name, type_ in (("id", "Int"), ("text", "Text")):
            item["source"] = item["source"].replace(
                f"    {name}: {type_}\n", f"    {name}: {type_} | None\n", 1
            )
            field = next(
                field
                for field in contract["sources"][0]["fields"]
                if field["name"] == name
            )
            field["representation"]["nullable"] = True
        item["contract"] = json.dumps(contract)
    assert compiles_in_seconds(tmp_path, item) < 400


# A limit of the address space counts a whole stack: 512 MiB for the command, 32 for the
# reader of pietto.toml. One that takes nearly all that is left leaves its thread no heap,
# and the process ends without an exception, where less room is enough for the same call.
@pytest.mark.skipif(sys.platform != "linux", reason="Linux enforces RLIMIT_AS")
@pytest.mark.parametrize("room", (24, 33, 560, 735, 900))
def test_a_compile_ends_in_its_status_in_a_limited_address_space(
    tmp_path: Path, room: int
) -> None:
    root, _ = project(tmp_path, "postgres")
    call = f'print(compile_sql(".", **{single("postgres")!r}).status)'
    child = subprocess.run(
        [sys.executable, "-I", "-c", cli_public.in_room(room, call)],
        cwd=root,
        capture_output=True,
        check=False,
        text=True,
    )
    assert (child.returncode, child.stdout, child.stderr) == (0, "VERIFIED\n", "")


def test_a_real_child_process_prints_the_same_bytes(tmp_path: Path) -> None:
    root, _ = project(tmp_path, "mysql")
    values = single("mysql")
    emission = compile_sql(root, **values)
    child = subprocess.run(
        [
            sys.executable,
            "-I",
            "-c",
            "from pietto.cli import main; raise SystemExit(main())",
            "emit-sql",
            *space_argv(root, values, batch=False),
        ],
        cwd=tmp_path,
        capture_output=True,
        check=False,
    )
    assert (child.returncode, child.stdout, child.stderr) == (
        0,
        emission.document,
        b"",
    )
