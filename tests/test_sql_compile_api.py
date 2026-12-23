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
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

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


def single(target: str, **change: str) -> dict[str, str]:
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
    if dialect == "sqlite":
        assert result["status"] == "BLOCKED"
        assert any(b["code"] == "PIE-B1003" for b in result["blockers"])
    else:
        assert result["status"] == "VERIFIED"
        assert result["sql"].count("UNION ALL") == 2
        assert result["sql"].count("INNER JOIN") == 2
        assert [c["label"] for c in result["columns"]] == ["vertex", "depth"]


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
    batch = {"dialect": dialect, "emission_contract": "contract.json"}
    expected = compile_sql(root, **values), compile_all_sql(root, **batch)
    assert [emission.status for emission in expected] == ["VERIFIED", "VERIFIED"]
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
    batch = {"dialect": target, "emission_contract": "contract.json"}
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

    # Setting a limit adds a premise to the document itself.
    size = len(limited(len(emission.document) * 2).document)
    exact = limited(size)
    assert exact.status == "VERIFIED" and len(exact.document) == size
    assert json.loads(exact.document)["sql"] == sql
    short = limited(size - 1)
    assert short.status == "BLOCKED"
    blocked = json.loads(short.document)
    assert blocked["diagnostics"] == document["diagnostics"]
    assert [(b["code"], b["subject"]["detail"]) for b in blocked["blockers"]] == [
        ("PIE-B1007", "public_artifact_byte_limit")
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
    batch = {"dialect": "duckdb", "emission_contract": "contract.json"}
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
    batch = {"dialect": "sqlite", "emission_contract": "contract.json"}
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
    batch = {"dialect": dialect, "emission_contract": "contract.json"}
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
            ("PIE-B1003", "rewrite_rules_not_admitted_on_target")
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
        ({"rewrite_rules": "v2"}, "usage"),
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
    values = {**selectors, "dialect": target, "emission_contract": "contract.json"}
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
    values = {"dialect": "postgres", "emission_contract": "contract.json"}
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
    values = {"dialect": "oracle", "emission_contract": "contract.json"}
    emission = compile_all_sql(root, **values)
    document = same(emission, space_argv(root, values, batch=True))
    assert document["failure"]["cli_errors"][0]["kind"] == "usage"


def test_the_frozen_names_signatures_and_fields_are_exact() -> None:
    # The freeze inventory of 0.2.3 and the alpha lineage(): a later compatible
    # addition updates it.
    assert compiler.__all__ == (
        "SqlEmission",
        "compile_all_sql",
        "compile_sql",
        "lineage",
    )
    assert [
        str(inspect.signature(call, eval_str=True))
        for call in (compile_sql, compile_all_sql)
    ] == [
        "(project: str | os.PathLike[str], *, module: str, kind: str, name: str,"
        " dialect: str, emission_contract: str, literal_policy: str = 'preserve',"
        " rewrite_rules: str = 'off') -> pietto.compiler.SqlEmission",
        "(project: str | os.PathLike[str], *, dialect: str, emission_contract: str,"
        " module: str | None = None, kind: str | None = None,"
        " name: str | None = None, literal_policy: str = 'preserve',"
        " rewrite_rules: str = 'off') -> pietto.compiler.SqlEmission",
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
# MySQL one over a literal or field operand, and a PostgreSQL one over a window
# distribution result read from another relation.
DISTRIBUTION = """query ranked:
    from rows
    select:
        id
        f = cume_dist() window(order by id)
"""
FLOAT_REFUSALS = (
    ("mysql", "rows", "ratio / 2.0", "float_division_not_realized"),
    # S15 opens a MySQL `%` over fields only as a whole SELECT item.
    (
        "mysql",
        "rows",
        "ratio % ratio * ratio",
        "float_remainder_exact_binary64_not_realized",
    ),
    ("postgres", "ranked", "f / 2.0", "float_division_not_realized"),
    ("postgres", "ranked", "f % 2.0", "float_remainder_exact_binary64_not_realized"),
)


def float_refusal(tmp_path: Path, target: str, relation: str, value: str) -> Path:
    body = f"query result:\n    from {relation}\n    select:\n        id\n"
    item = probe.parameterized_fixture(
        target, f"{DISTRIBUTION}{body}        g = {value}\n"
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    return root


@pytest.mark.parametrize("target,relation,value,detail", FLOAT_REFUSALS)
def test_compile_query_raises_the_typed_refusal_of_an_unrealized_float_operation(
    tmp_path: Path, target: str, relation: str, value: str, detail: str
) -> None:
    root = float_refusal(tmp_path, target, relation, value)
    values = single(target, kind="query")
    with pytest.raises(execution.CompileRejected) as refused:
        execution.compile_query(root, **values)
    assert refused.value.status == "BLOCKED"
    assert refused.value.emission == compile_sql(root, **values).document
    assert f"blocker PIE-B1003 UNSUPPORTED_RULE: {detail} " in str(refused.value)


def test_compile_query_locates_the_refusal_of_a_cross_join_and_names_a_way(
    tmp_path: Path,
) -> None:
    """RG-MSGS-2: a CROSS JOIN that carries a Timestamp, which 0.2.3 refused as `older`."""
    older = (
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1003 UNSUPPORTED_RULE: scalar_meaning_requires_field_projection",
        "Use a reviewed direct projection or grouping/order/set form with matching "
        "carriers, or keep this declaration in check/plan; do not widen equality or "
        "coerce operands to force emission.",
    )
    join = "    cross join r\n"
    body = f"    from rows\n    let r = rows\n{join}    select:\n        b = r.ts\n"
    files, _ = probe.temporal_project(tmp_path, "postgres", body, entry="query result:")
    line = files["main.pietto"].partition(join)[0].count("\n") + 1
    with pytest.raises(execution.CompileRejected) as refused:
        execution.compile_query(tmp_path, **single("postgres", kind="query"))
    assert refused.value.status == "BLOCKED"
    head, hint = str(refused.value).split("\n  hint: ")
    assert head == f"{older[0]} (main.pietto:{line}:5)"
    assert hint != older[1] and "CROSS JOIN" in hint
    assert "`inner join r on True`" in hint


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
    batch = {"dialect": "postgres", "emission_contract": "contract.json"}
    expected = (compile_sql(root, **values), compile_all_sql(root, **batch))
    # Python 3.14's argparse asks stdout whether it is a terminal unless one
    # of these answers first; the calls never write or ask stdout.
    for name in ("PYTHON_COLORS", "NO_COLOR", "FORCE_COLOR", "TERM"):
        monkeypatch.delenv(name, raising=False)
    closed = io.TextIOWrapper(io.BytesIO())
    closed.close()
    monkeypatch.setattr(sys, "stdout", closed)

    assert (compile_sql(root, **values), compile_all_sql(root, **batch)) == expected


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
