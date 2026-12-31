"""`emit-sql --request` and `compile_request`: a query over one model as a JSON document
(docs/spec/request-v1.md), whose emission is that of the same query written in a module."""

from __future__ import annotations

import hashlib
import io
import json
from pathlib import Path
import sys
from typing import Any

import pytest

from _pietto_project_package import _TreePackage, _write_package_tree
from _pietto_sql_measures import (
    MODELS,
    TARGETS,
    contract,
    cube_report_sql,
    schema,
    write_project,
)
import _pietto_sql_sqlite as sqlite
from pietto.cli import main
from pietto.compiler import ProjectSession, SqlEmission, compile_request, compile_sql

EXPORTS = "export (model orders, model lineitem)\n"
M09: dict[str, Any] = {
    "format": "pietto.request.v1",
    "module": "main.pietto",
    "model": "lineitem",
    "dimensions": [
        'month = date_trunc("month", order.o_orderdate)',
        "segment = order.customer.c_mktsegment",
    ],
    "measures": ["revenue"],
    "where": [
        'order.customer.nation.n_name == "FRANCE"',
        "year(order.o_orderdate) == 1995",
    ],
    "having": [],
    "order_by": ["month", "segment"],
    "limit": None,
}
# Each request, and the clauses of the same query in a module.
SAME: dict[str, tuple[dict[str, Any], str]] = {
    "m09": (
        M09,
        """    from lineitem
    let month = date_trunc("month", order.o_orderdate)
    let segment = order.customer.c_mktsegment
    where:
        order.customer.nation.n_name == "FRANCE"
        year(order.o_orderdate) == 1995
    group by month, segment
    select:
        month
        segment
        revenue
    order by month, segment
""",
    ),
    "every_member": (
        {
            "limit": 5,
            "order_by": ["order_total desc", "c_mktsegment", "order_month"],
            "having": ["order_total > 60", "orders_ > 1"],
            "where": ['any(l.l_shipmode == "AIR" for l in lines)', "o_custkey > -1"],
            "measures": ["order_total", "orders_ = order_count  # a comment"],
            "dimensions": ["customer.c_mktsegment", "order_month"],
            "model": "orders",
            "module": "main.pietto",
            "format": "pietto.request.v1",
        },
        """    from orders
    where:
        any(l.l_shipmode == "AIR" for l in lines)
        o_custkey > -1
    group by customer.c_mktsegment, order_month
    select:
        customer.c_mktsegment
        order_month
        order_total
        orders_ = order_count
    having:
        order_total > 60
        orders_ > 1
    order by order_total desc, c_mktsegment, order_month
    limit 5
""",
    ),
    # The names of the dimensions are those of paths, which each item still reads, and a blank
    # before an item is no indentation.
    "names_of_paths": (
        {**M09, "model": "orders", "having": ['customer > "A"'], "limit": 3}
        | {"dimensions": ["  customer = customer.c_mktsegment", " o_custkey"]}
        | {
            "measures": [
                " order_total",
                "  lines = count_distinct(customer.nation.n_name)",
            ]
        }
        | {
            "where": [
                ' customer.nation.n_name != "PERU"',
                "any(l.l_linenumber == 1 for l in lines)",
            ]
        }
        | {"order_by": ["  customer desc", " o_custkey"]},
        """    from orders
    let customer = customer.c_mktsegment
    where:
        customer.nation.n_name != "PERU"
        any(l.l_linenumber == 1 for l in lines)
    group by customer, o_custkey
    select:
        customer
        o_custkey
        order_total
        lines = count_distinct(customer.nation.n_name)
    having customer > "A"
    order by customer desc, o_custkey
    limit 3
""",
    ),
    "name_of_a_path_alone": (
        {**M09, "model": "orders", "dimensions": ["customer = customer.c_mktsegment"]}
        | {"measures": [], "where": [], "order_by": []},
        """    from orders
    let customer = customer.c_mktsegment
    select distinct:
        customer
""",
    ),
    "no_dimension": (
        {**M09, "model": "orders", "dimensions": [], "measures": ["order_count"]}
        | {"where": [], "order_by": []},
        "    from orders\n    select:\n        order_count\n",
    ),
    "no_measure": (
        {**M09, "model": "orders", "dimensions": ["name = customer.c_mktsegment"]}
        | {"measures": [], "where": [], "order_by": ["name"], "limit": 3},
        """    from orders
    let name = customer.c_mktsegment
    select distinct:
        name
    order by name
    limit 3
""",
    ),
}


def _project(root: Path, target: str = "postgres", **files: str) -> Path:
    files = {f"{name}.pietto": text for name, text in files.items()}
    models = schema(target) + MODELS + EXPORTS
    return write_project(root, target, {"main.pietto": models, **files})


def _request(
    root: Path | ProjectSession, document: Any, target: str = "postgres", **options: Any
):
    data = document if isinstance(document, bytes) else json.dumps(document).encode()
    return compile_request(
        root,
        request=data,
        dialect=target,
        emission_contract="contract.json",
        **options,
    )


def _decoded(emission: SqlEmission) -> Any:
    text = emission.document.decode("utf-8")
    assert "$request" not in text
    document = json.loads(text)
    assert document["status"] == emission.status
    return document


def _spans(value: Any, path: str) -> list[tuple[int, int, int, int]]:
    """The locations of `path` in a document, each taken out of it with the path."""

    if isinstance(value, list):
        return [span for item in value for span in _spans(item, path)]
    if not isinstance(value, dict):
        return []
    found = []
    if value.get("path") == path:
        del value["path"]
        if "line" in value:
            ends = ("line", "column", "end_line", "end_column")
            found.append(tuple(value.pop(name) for name in ends))
    return found + [span for item in value.values() for span in _spans(item, path)]


def _text(document: str, span: tuple[int, int, int, int]) -> str:
    line, column, end_line, end_column = span
    assert line == end_line
    return document.split("\n")[line - 1][column - 1 : end_column - 1]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("name", SAME)
def test_a_request_is_the_query_that_a_module_would_hold(
    tmp_path: Path, name: str, target: str
) -> None:
    asked, written = SAME[name]
    text = f'from "main.pietto" import model {asked["model"]}\n\nquery q:\n{written}'
    root = _project(tmp_path / "p", target, asked=text)
    # DuckDB and SQLite take no bound literals.
    policy = "bind-safe" if target in ("postgres", "mysql") else "preserve"
    forms: list[dict[str, Any]] = [
        {},
        {"literal_policy": policy, "rewrite_rules": "off"},
    ]
    for options in forms:
        query = compile_sql(
            root,
            module="asked.pietto",
            kind="query",
            name="q",
            dialect=target,
            emission_contract="contract.json",
            **options,
        )
        expected = json.loads(query.document)
        assert query.status == "VERIFIED", expected
        document = json.dumps(asked, indent=1)
        found = _decoded(_request(root, document.encode(), target, **options))
        assert found["request"].pop("owner") == {
            "request": "-",
            "model": {"module": "main.pietto", "name": asked["model"]},
        }
        # The query's module is no source of the request, whose own bytes are one.
        assert found["request"]["sources"].pop() == {
            "request": "-",
            "sha256": hashlib.sha256(document.encode()).hexdigest(),
            "byte_count": len(document.encode()),
        }
        del expected["request"]["owner"]
        # Only the request adds guidance for whole model selections. In
        # these pairs every selected member is a disjoint sum or count.
        if "measures" in found:
            plan = found["measures"]
            assert plan.pop("rollups") == [
                {
                    "output": row["output"],
                    "rollup": "sum",
                    "reason": "disjoint",
                    "components": [
                        {
                            "contribution": index,
                            "role": "value",
                            "aggregate": row["aggregate"],
                            "scope": "group",
                            "overlap_keys": [],
                        }
                    ],
                }
                for index, row in enumerate(plan["outputs"])
            ]
        spans, authored = _spans(found, "-"), _spans(expected, "asked.pietto")
        assert found == expected and len(spans) == len(authored)
        # What an item writes in the module, it writes in the document.
        lists = ("dimensions", "measures", "where", "having", "order_by")
        items = [item for name in lists for item in asked[name]]
        compared = 0
        for span, own in zip(spans, authored, strict=True):
            part = _text(text, own) if own[0] == own[2] else ""
            if part and any(part in item for item in items):
                assert json.loads(f'"{_text(document, span)}"') == part
                compared += 1
        assert compared > 0
        # The query as a whole is the document.
        lines = document.split("\n")
        assert (1, 1, len(lines), len(lines[-1]) + 1) in spans


def test_alternating_requests_read_the_current_contract_and_model_exports(
    tmp_path: Path,
) -> None:
    root = _project(tmp_path / "p")
    session = ProjectSession(root)
    orders = SAME["no_dimension"][0]
    assert _request(session, M09).status == "VERIFIED"
    assert _request(session, orders).status == "VERIFIED"

    # A different JSON layout produces the same query with fresh source spans.
    path = root / "contract.json"
    draft = json.loads(path.read_bytes())
    source = next(s for s in draft["sources"] if s["selector"]["name"] == "lineitem")
    source["relation"]["name"] = "fresh_lineitem"
    path.write_text(json.dumps(draft), encoding="utf-8")
    pretty = json.dumps(M09, indent=2).encode()
    changed = _request(session, pretty)
    assert changed == _request(root, pretty)
    assert "fresh_lineitem" in _decoded(changed)["sql"]
    assert _request(session, orders) == _request(root, orders)

    module = root / "main.pietto"
    body = module.read_text(encoding="utf-8")
    module.write_text(body.replace(EXPORTS, "export model orders\n"), encoding="utf-8")
    refused = _request(session, M09)
    assert refused == _request(root, M09)
    assert refused.status == "BLOCKED"
    assert _decoded(refused)["diagnostics"][0]["code"] == "PIE-S2705"
    module.write_text(body, encoding="utf-8")
    assert _request(session, pretty) == changed


def test_the_forms_of_a_request_agree(
    tmp_path: Path,
    capsysbinary: pytest.CaptureFixture[bytes],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    root = _project(tmp_path / "p")
    data = json.dumps(M09).encode()
    path = tmp_path / "ask.json"
    path.write_bytes(data)
    command = ["emit-sql", "--project", str(root), "--dialect", "postgres"]
    command += ["--emission-contract", "contract.json", "--format", "json"]
    by_path = _request_path(root, path)
    assert by_path.status == "VERIFIED"
    assert main([*command, "--request", str(path)]) == 0
    assert capsysbinary.readouterr().out == by_path.document
    limited = json.dumps(M09 | {"limit": 3}).encode()
    path.write_bytes(limited)
    changed = _request_path(root, path)
    assert changed.status == "VERIFIED" and changed.document != by_path.document
    path.write_bytes(data)

    class Requests(io.BytesIO):
        def readline(self, size: int | None = -1) -> bytes:
            if self.tell() == len(b"compile\n" * 2):
                path.write_bytes(limited)
            elif self.tell() == len(b"compile\n" * 3):
                path.write_bytes(data)
            return super().readline(size)

    stream = io.TextIOWrapper(Requests(b"compile\n" * 4))
    monkeypatch.setattr(sys, "stdin", stream)
    assert main([*command, "--request", str(path), "--session"]) == 0
    expected = by_path.document * 2 + changed.document + by_path.document
    assert capsysbinary.readouterr().out == expected
    monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(io.BytesIO(data)))
    assert main([*command, "--request", "-"]) == 0
    by_bytes = _request(root, data)
    assert capsysbinary.readouterr().out == by_bytes.document
    # The generated module may be identical while the current request's
    # path and source map belong to a different file or to a byte string.
    session = ProjectSession(root)
    path.write_bytes(limited)
    assert _request_path(session, path) == changed
    assert _request(session, limited) == _request(root, limited)
    assert _request(session, data) == by_bytes
    path.write_bytes(data)
    assert _request_path(session, path) == by_path
    # They differ in the name of the request alone.
    named = json.dumps(str(path), ensure_ascii=False).encode()
    assert by_path.document.replace(named, b'"-"') == by_bytes.document
    # A path "-" is a file.
    monkeypatch.chdir(tmp_path)
    assert _request_path(root, "-").status == "INPUT_REJECTED"
    (tmp_path / "-").write_bytes(data)
    assert _request_path(root, "-").status == "VERIFIED"
    monkeypatch.setattr(sys, "stdin", None)
    assert main([*command, "--request", "-"]) == 2
    assert b"Standard input could not be read." in capsysbinary.readouterr().out


def _request_path(root: Path | ProjectSession, path: Any) -> SqlEmission:
    return compile_request(
        root, request=path, dialect="postgres", emission_contract="contract.json"
    )


def _report(yaml: str) -> dict[str, Any]:
    [report] = [s for s in yaml.splitlines() if s.strip().startswith("request: ")]
    assert "lineage:" in yaml and "$request" not in yaml
    return json.loads(report.split(": ", 1)[1])


def _metadata(model: str, grain: list[str], data: bytes, document: dict[str, Any]):
    return {
        "format": "pietto.request.v1",
        "model": model,
        "sha256": hashlib.sha256(data).hexdigest(),
        "grain": grain,
        "columns": [
            {k: c[k] for k in ("label", "logical_type", "nullable", "representation")}
            for c in document["columns"]
        ],
        "measures": document.get("measures"),
    }


def _report_options(root: Path) -> list[str]:
    return ["--project", str(root), "--emission-contract", "contract.json"]


def _fixed(
    member: str, model: str = "orders", module: str = "main.pietto"
) -> list[str]:
    return ["--module", module, "--name", model, "--fixed-member", member]


@pytest.mark.parametrize(
    ("model", "grain", "numeric", "sources"),
    [
        (
            "orders",
            ["nation", "mode"],
            ["text", "text", "numeric(38,12)", "numeric(38,12)", "numeric(34,2)"],
            ["customer", "lineitem", "nation", "orders"],
        ),
        (
            "lineitem",
            ["l_orderkey", "l_linenumber"],
            ["bigint", "bigint", "numeric(34,2)", "numeric(38,4)"],
            ["lineitem"],
        ),
    ],
)
def test_a_fixed_report_keeps_the_request_sql_types_and_measure_branches(
    model: str,
    grain: list[str],
    numeric: list[str],
    sources: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    root = Path(__file__).resolve().parents[1] / "examples/models"
    path = root / f"request_{model}_report.json"
    data = path.read_bytes()
    document = _decoded(_request_path(root, path))
    assert document["status"] == "VERIFIED"
    expected = _metadata(model, grain, data, document)
    if model == "orders":
        assert document["measures"]["totals"] == [
            {"branches": [2], "by": [], "join": "cross"}
        ]
        assert any(
            row["output"] == "order_share"
            and not row["additive"]
            and row["overlap_keys"] == ["mode"]
            for row in document["measures"]["outputs"]
        )

    common = [*_report_options(root), "--lineage"]
    monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(io.BytesIO(data)))
    assert main(["export-cube", *common, "--request", "-"]) == 0
    cube = capsys.readouterr().out
    assert _report(cube) == expected
    assert f"  - name: '{model}_report'" in cube
    assert "    measures:" not in cube and "views:" not in cube
    assert cube_report_sql(cube) == document["sql"]
    for column, kind in zip(document["columns"], numeric, strict=True):
        if kind != "text":
            sql = 'CAST({CUBE}."' + column["label"] + '" AS pg_catalog.text)'
            assert f"        sql: '{sql}'\n        type: 'string'" in cube

    package = tmp_path / "pkg"
    dbt = ["export-dbt", *common, "--prefix", "shop", "--output", str(package)]
    args = ["--request", str(path), "--model-checks", "--data-tests"]
    if sys.platform not in {"linux", "win32"}:
        assert main([*dbt, *args]) == 2
        assert "batch_output_platform" in capsys.readouterr().err
        return
    assert main([*dbt, *args]) == 0
    models = package / "models"
    properties = (models / "_pietto_models.yml").read_text(encoding="utf-8")
    assert _report(properties) == expected
    assert [
        json.loads(line.split(": ", 1)[1])
        for line in properties.splitlines()
        if line.strip().startswith("data_type: ")
    ] == numeric
    assert "enforced: true" in properties
    [file] = models.rglob("*.sql")
    assert file.name == f"shop_{model}_report.sql"
    body = file.read_text(encoding="utf-8")
    assert body.endswith(document["sql"] + "\n")
    assert sorted(body.removesuffix(document["sql"] + "\n").splitlines()) == [
        "-- depends_on: {{ source('shop_public', '" + source + "') }}"
        for source in sources
    ]
    assert (package / "tests/shop__lineitem.line_key.sql").is_file()


LINE_ENDPOINTS = [
    "o_orderkey",
    "lines_l_orderkey = lines.l_orderkey",
    "lines_l_linenumber = lines.l_linenumber",
]
LINE_MATCHES = ["matched_rows = count(lines.l_orderkey)"]


def _fixed_input(
    dimensions: list[str],
    measures: list[str],
    *,
    model: str = "orders",
    module: str = "main.pietto",
) -> tuple[dict[str, Any], bytes]:
    request = {
        "format": "pietto.request.v1",
        "module": module,
        "model": model,
        "dimensions": dimensions,
        "measures": measures,
    }
    return request, json.dumps(request, sort_keys=True, separators=(",", ":")).encode()


@pytest.mark.parametrize(
    ("model", "member", "dimensions", "measures"),
    [
        ("orders", "order_month", ["o_orderkey", "order_month"], []),
        ("orders", "avg_order", ["o_orderkey"], ["avg_order"]),
        ("orders", "order_share", ["o_orderkey"], ["order_share"]),
        (
            "customer",
            "nation",
            ["c_custkey", "nation_n_nationkey = nation.n_nationkey"],
            ["matched_rows = count(nation.n_nationkey)"],
        ),
        ("orders", "lines", LINE_ENDPOINTS, LINE_MATCHES),
        ("lineitem", "line_key", ["l_orderkey", "l_linenumber"], []),
        (
            "lineitem",
            "line_quantity",
            ["l_orderkey", "l_linenumber"],
            ["line_quantity"],
        ),
        ("lineitem", "revenue", ["l_orderkey", "l_linenumber"], ["revenue"]),
    ],
)
def test_fixed_members_export_the_exact_keyed_request(
    model: str,
    member: str,
    dimensions: list[str],
    measures: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = Path(__file__).resolve().parents[1] / "examples/models"
    report = _fixed_input(dimensions, measures, model=model, module="models.pietto")
    _check_fixed_report(root, member, report, tmp_path, capsys)


@pytest.mark.parametrize(
    ("member", "dimensions", "measures"),
    [
        ("first_key", ["o_custkey", "o_orderkey"], []),
        ("order_count", ["o_custkey", "o_orderkey"], ["order_count"]),
        (
            "lines",
            [
                "o_custkey",
                "o_orderkey",
                "lines_l_linenumber = lines.l_linenumber",
                "lines_l_orderkey = lines.l_orderkey",
            ],
            ["matched_rows = count(lines.l_linenumber)"],
        ),
    ],
)
def test_fixed_members_preserve_declared_source_keys(
    member: str,
    dimensions: list[str],
    measures: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # A later, narrower key cannot replace the first. The endpoint also reverses field order.
    text = schema("postgres").replace(
        "    order_key =",
        "    first_key = unique(o_custkey, o_orderkey)\n    order_key =",
    )
    text = text.replace(
        "unique(l_orderkey, l_linenumber)", "unique(l_linenumber, l_orderkey)"
    )
    root = _project(tmp_path / "p", main=text + MODELS + EXPORTS)
    report = _fixed_input(dimensions, measures)
    _check_fixed_report(root, member, report, tmp_path, capsys)


def test_a_report_names_repeated_rows_by_the_key_as_it_is_declared(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Also where the key lists its fields in another order than the shape."""
    _, data = _fixed_input(["mode = lines.l_shipmode"], ["order_total"])
    request, fields = tmp_path / "ask.json", ["o_custkey", "o_orderkey"]
    request.write_bytes(data)
    key = f"unique({', '.join(fields)})"
    text = schema("postgres").replace("unique(o_orderkey)", key) + MODELS
    root = _project(tmp_path / "p", main=text + EXPORTS)
    args = ["export-cube", *_report_options(root), "--lineage"]
    assert main([*args, "--request", str(request)]) == 0
    [branch] = _report(capsys.readouterr().out)["measures"]["branches"]
    assert branch["strategy"] == "distinct_keys"
    assert branch["grain_key"] == {"name": "order_key", "fields": fields}


def _check_fixed_report(
    root: Path,
    member: str,
    report: tuple[dict[str, Any], bytes],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    request, data = report
    model = request["model"]
    document = _decoded(_request(root, data, rewrite_rules="off"))
    assert document["status"] == "VERIFIED"
    grain = [item.split(" = ")[0] for item in request["dimensions"]]
    expected = _metadata(model, grain, data, document) | {
        "fixed_member": member,
        "fixed_request": request,
    }
    args = [
        *_report_options(root),
        *_fixed(member, model, request["module"]),
        "--lineage",
    ]
    assert main(["export-cube", *args]) == 0
    cube = capsys.readouterr().out
    assert _report(cube) == expected
    assert cube_report_sql(cube) == document["sql"]
    assert "    measures:" not in cube and "    joins:" not in cube
    assert "views:" not in cube and "primary_key:" not in cube
    for column in document["columns"]:
        read = f'{{CUBE}}."{column["label"]}"'
        if column["logical_type"]["name"] == "Date":
            assert column["label"] == "order_month"
        else:
            read = f"CAST({read} AS pg_catalog.text)"
        assert f"        sql: '{read}'\n        type: 'string'" in cube
    if sys.platform not in {"linux", "win32"}:
        return
    out = tmp_path / "pkg"
    dbt = ["export-dbt", *args, "--prefix", "shop", "--output", str(out)]
    assert main([*dbt, "--model-checks", "--data-tests"]) == 0
    models = out / "models"
    assert _report((models / "_pietto_models.yml").read_text("utf-8")) == expected
    [sql] = models.rglob("*.sql")
    assert sql.read_text("utf-8").endswith(document["sql"] + "\n")
    assert not (models / "semantic").exists()
    if model == "lineitem" or member == "lines":
        assert (out / "tests/shop__lineitem.line_key.sql").is_file()


@pytest.mark.parametrize(
    ("member", "original", "replacement", "reason"),
    [
        ("avg_order", "    order_key = unique(o_orderkey)\n", "", "on its model"),
        ("order_month", "    order_key = unique(o_orderkey)\n", "", "on its model"),
        (
            "lines",
            "    line_key = unique(l_orderkey, l_linenumber)\n",
            "",
            "on its target",
        ),
        (
            "order_key",
            "o_orderkey: Int\n",
            "o_orderkey: Int | None\n",
            "nullable fields",
        ),
        ("avg_order", "order_key = unique", "avg_order = unique", "ambiguous"),
        (
            "avg_order",
            "    order_key =",
            "    avg_order = unique(o_custkey, o_orderkey)\n    order_key =",
            "ambiguous",
        ),
        ("avg_order", EXPORTS, "export model lineitem\n", "exported model"),
        ("o_orderpriority", "", "", "No measure, dimension, path or named key"),
        ("lines.line_quantity", "", "", "No measure, dimension, path or named key"),
    ],
)
def test_a_fixed_member_requires_one_visible_member_and_strict_keys(
    member: str,
    original: str,
    replacement: str,
    reason: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    text = (schema("postgres") + MODELS + EXPORTS).replace(original, replacement)
    root = _project(tmp_path / "p", main=text)
    args = [*_report_options(root), *_fixed(member)]
    assert main(["export-cube", *args]) == 2
    result = capsys.readouterr()
    assert not result.out and "emission_selector" in result.err and reason in result.err
    if sys.platform in {"linux", "win32"}:
        out = tmp_path / "pkg"
        assert (
            main(["export-dbt", *args, "--prefix", "shop", "--output", str(out)]) == 2
        )
        assert not out.exists() and capsys.readouterr() == result


@pytest.mark.parametrize(
    ("member", "dimensions", "measures"),
    [
        ("order_month", ["o_orderkey", "order_month"], []),
        ("order_total", ["o_orderkey"], ["order_total"]),
        ("urgent_total", ["o_orderkey"], ["urgent_total"]),
        ("lines", LINE_ENDPOINTS, LINE_MATCHES),
    ],
)
def test_sqlite_cube_quotes_only_verified_identifiers_and_compiles_one_report(
    member: str,
    dimensions: list[str],
    measures: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(tmp_path / "p", "sqlite")
    # An apostrophe needs YAML quoting and a multibyte character distinguishes
    # the renderer's byte positions from character offsets.
    spec = contract("sqlite")
    spec["sources"][2]["fields"][0]["column"] = "numéro d'ordre"
    (root / "contract.json").write_text(json.dumps(spec), "utf-8")
    request, data = _fixed_input(dimensions, measures)
    document = _decoded(_request(root, data, "sqlite", rewrite_rules="off"))
    assert document["status"] == "VERIFIED"
    grain = [item.split(" = ")[0] for item in dimensions]
    args = ["export-cube", *_report_options(root), "--dialect", "sqlite", "--lineage"]
    assert main([*args, *_fixed(member)]) == 0
    yaml = capsys.readouterr().out
    assert _report(yaml) == _metadata("orders", grain, data, document) | {
        "fixed_member": member,
        "fixed_request": request,
    }
    assert "    measures:" not in yaml and "    joins:" not in yaml
    assert "views:" not in yaml and "primary_key:" not in yaml
    for column in document["columns"]:
        sql = f'CAST({{CUBE}}."{column["label"]}" AS TEXT) COLLATE BINARY'
        assert f"        sql: '{sql}'\n        type: 'string'" in yaml
    # Every byte outside identifier spans stays in place, including literals.
    emitted = document["sql"].encode()
    sql = cube_report_sql(yaml).encode()
    assert "[numéro d'ordre]".encode() in sql
    assert len(emitted) == len(sql)
    for token in document["ranges"]:
        span = slice(token["start"], token["end"])
        expected = emitted[span]
        if token["kind"] == "identifier":
            expected = expected.replace(b"`", b"[", 1).replace(b"`", b"]")
        assert sql[span] == expected


@pytest.mark.parametrize("target", ["postgres", "sqlite"])
def test_a_fixed_dimension_keeps_nullability_collation_and_the_model_key(
    target: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = schema(target) + MODELS.replace(
        "model orders:\n",
        "model orders:\n    tier = o_orderpriority if o_custkey > 0 else None\n",
    )
    root = _project(tmp_path / "p", target, main=text + EXPORTS)
    grain = ["o_orderkey", "tier"]
    request, data = _fixed_input(grain, [])
    document = _decoded(_request(root, data, target, rewrite_rules="off"))
    assert document["status"] == "VERIFIED"
    _, dimension = document["columns"]
    assert dimension["logical_type"]["name"] == "Text" and dimension["nullable"]
    collation = "C" if target == "postgres" else "BINARY"
    assert dimension["representation"]["domain"]["collation"] == collation
    expected = _metadata("orders", grain, data, document)
    common = [*_report_options(root), "--lineage"]
    cube = ["export-cube", *common, "--dialect", target]
    assert main([*cube, *_fixed("tier")]) == 0
    yaml = capsys.readouterr().out
    fixed = expected | {"fixed_member": "tier", "fixed_request": request}
    assert _report(yaml) == fixed
    path = tmp_path / "tier.json"
    path.write_bytes(data)
    assert main([*cube, "--request", str(path)]) == 0
    explicit = capsys.readouterr().out
    assert _report(explicit) == expected
    assert cube_report_sql(yaml) == cube_report_sql(explicit)
    if target == "postgres":
        assert cube_report_sql(yaml) == document["sql"]
        assert main(["export-cube", *common, *_fixed("tier")]) == 0
        assert capsys.readouterr().out == yaml
        if sys.platform in {"linux", "win32"}:
            out = tmp_path / "pkg"
            dbt = ["export-dbt", *common, "--prefix", "shop", "--output", str(out)]
            assert main([*dbt, *_fixed("tier"), "--model-checks"]) == 0
            models = out / "models"
            assert _report((models / "_pietto_models.yml").read_text("utf-8")) == fixed
            [sql] = models.rglob("*.sql")
            assert sql.read_text("utf-8").endswith(document["sql"] + "\n")
    else:
        assert 'CAST({CUBE}."tier" AS TEXT) COLLATE BINARY' in yaml
        assert "ELSE NULL END COLLATE BINARY AS [tier]" in cube_report_sql(yaml)


def test_sqlite_cube_requires_a_qualified_report_and_keeps_template_guards(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _project(tmp_path / "p", "sqlite")
    args = ["export-cube", *_report_options(root), "--dialect", "sqlite"]

    def refused(options: list[str], reason: str, code: int = 1) -> None:
        assert main([*args, *options]) == code
        result = capsys.readouterr()
        assert not result.out and reason in result.err

    fixed = _fixed("order_count")
    refused([], "emission_selector", 2)
    refused([*fixed, "--time-dimensions"], "emission_selector", 2)
    refused([*fixed, "--dialect", "postgres"], "option given more than once", 2)
    request, _ = _fixed_input(["o_orderkey"], ["order_count"])
    path = tmp_path / "report.json"
    for change, reason in [
        ({"order_by": ["o_orderkey"]}, "ORDER BY or LIMIT"),
        ({"dimensions": ["positive = o_orderkey > 0"]}, "SQLite Cube reports require"),
        ({"where": ['o_orderpriority == "{"']}, "SQL contains U+007B"),
        ({"where": ['o_orderpriority == "`"']}, "SQL contains U+0060"),
    ]:
        value = request | change
        assert _request(root, value, "sqlite", rewrite_rules="off").status == "VERIFIED"
        path.write_text(json.dumps(value), "utf-8")
        refused(["--request", str(path)], reason)
    path.write_text(json.dumps(request | {"limit": 2}), "utf-8")
    refused(["--request", str(path)], "PIE-S2389")
    for name in ("o_]key", "o_`key"):
        value = contract("sqlite")
        value["sources"][2]["fields"][0]["column"] = name
        (root / "contract.json").write_text(json.dumps(value), "utf-8")
        assert (
            _request(root, request, "sqlite", rewrite_rules="off").status == "VERIFIED"
        )
        refused(fixed, "Cannot quote a SQLite identifier")
    (root / "contract.json").write_text(json.dumps(contract("postgres")), "utf-8")
    refused(fixed, "emission_contract_schema", 2)


def test_a_fixed_member_checks_the_package_and_uses_the_same_constants(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = schema("postgres").replace(
        "    order_key =",
        "    alt_key = unique(o_custkey, o_orderdate)\n    order_key =",
    )
    text += "amount_scale: Int = 5\n\n"
    text += MODELS.replace(
        "order_count = count()", "order_count = count() * amount_scale"
    )
    module = "main.pietto"
    assets = ((module, (text + EXPORTS).encode()),)
    _write_package_tree(tmp_path, _TreePackage(".", "shop", assets=assets))
    (tmp_path / "contract.json").write_text(json.dumps(contract("postgres")), "utf-8")
    args = [
        "export-cube",
        *_report_options(tmp_path),
        *_fixed("order_count"),
        "--lineage",
        "--set",
        "amount_scale=6",
    ]
    assert main(args) == 0
    cube = capsys.readouterr().out
    request = _report(cube)["fixed_request"]
    assert request["dimensions"] == ["o_custkey", "o_orderdate"]
    asked = _decoded(
        _request(
            tmp_path, request, constants={"amount_scale": "6"}, rewrite_rules="off"
        )
    )
    assert (
        asked["sql"]
        != _decoded(_request(tmp_path, request, rewrite_rules="off"))["sql"]
    )
    assert cube_report_sql(cube) == asked["sql"]
    (tmp_path / module).write_text(text, "utf-8")
    assert main(args) == 2
    refused = capsys.readouterr()
    assert not refused.out and "package" in refused.err


@pytest.mark.parametrize("target", ["postgres", "sqlite"])
@pytest.mark.parametrize(
    ("problem", "code", "reason"),
    [
        ("module", 2, "project_path"),
        ("release", 1, "target_release_mismatch"),
        ("read_only_object", 1, "read_only_premise_missing"),
        ("row_domain_matches", 1, "row_domain_premise_missing"),
    ],
)
def test_fixed_path_and_explicit_request_refuse_the_same_inputs(
    target: str,
    problem: str,
    code: int,
    reason: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(tmp_path / "p", target)
    binding = contract(target)
    if problem == "module":
        (root / "$request.pietto").write_text("a: Int = 1\n", encoding="utf-8")
    elif problem == "release":
        binding["target"]["release"] = "0.0"
    else:
        # The requested model is orders, but its endpoint needs its own evidence.
        [source] = [
            s for s in binding["sources"] if s["selector"]["name"] == "lineitem"
        ]
        source["premises"] = [p for p in source["premises"] if p["key"] != problem]
    (root / "contract.json").write_text(json.dumps(binding), encoding="utf-8")
    request, _ = _fixed_input(LINE_ENDPOINTS, LINE_MATCHES)
    path = tmp_path / "report.json"
    path.write_text(json.dumps(request), encoding="utf-8")
    common = _report_options(root)
    fixed = _fixed("lines")
    cube = ["export-cube", *common, "--dialect", target]
    assert main([*cube, "--request", str(path)]) == code
    expected = capsys.readouterr()
    assert not expected.out and reason in expected.err
    assert main([*cube, *fixed]) == code
    assert capsys.readouterr() == expected
    if target == "postgres" and sys.platform in {"linux", "win32"}:
        out = tmp_path / "pkg"
        dbt = ["export-dbt", *common, "--prefix", "shop", "--output", str(out)]
        assert main([*dbt, *fixed]) == code
        assert not out.exists() and capsys.readouterr() == expected


@pytest.mark.parametrize(
    ("change", "code", "at"),
    [
        ({"dimensions": ["o_custkey", "o_nothing"]}, "PIE-S2102", "o_nothing"),
        # The columns count each escape as it is written.
        (
            {
                "where": [
                    'o_orderpriority == "\u00e9\U0001f600\\n" and o_custkey == "x"'
                ]
            },
            "PIE-S2105",
            r"o_custkey == \"x\"",
        ),
        ({"where": ["order_total > 1"]}, "PIE-S2308", "order_total > 1"),
        (
            {"dimensions": ["o_custkey"], "order_by": ["o_nothing"]},
            "PIE-S2321",
            "o_nothing",
        ),
        (
            {"dimensions": ["o_custkey"], "having": ["order_total > o_nothing"]},
            "PIE-S2324",
            "o_nothing",
        ),
        ({"limit": -1}, "PIE-S2307", "-1"),
        ({"model": "nothing"}, "PIE-S2705", "nothing"),
        ({"module": "nothing.pietto"}, "PIE-S2701", '"nothing.pietto"'),
        # A name of another model: a request imports nothing, so no message says so.
        ({"measures": ["line_quantity"]}, "PIE-S2102", "line_quantity"),
        (
            {"dimensions": ["customer.c_mktsegment"], "measures": []}
            | {"order_by": ["c_mktsegment", "order_total desc"]},
            "PIE-S2308",
            "order_total",
        ),
        # A dimension stands in two clauses, and its error is one.
        ({"dimensions": ["customer"]}, "PIE-S2909", "customer"),
    ],
)
def test_an_error_of_an_item_stands_in_the_document(
    tmp_path: Path, change: dict[str, Any], code: str, at: str
) -> None:
    root = _project(tmp_path / "p")
    asked = {**M09, "model": "orders", "dimensions": [], "where": [], "order_by": []}
    asked |= {"measures": ["order_total"], **change}
    for document in (json.dumps(asked), json.dumps(asked, indent=2)):
        found = _decoded(_request(root, document.encode()))
        assert found["status"] == "BLOCKED"
        [error] = found["diagnostics"]
        assert error["code"] == code and "import that model" not in error["message"]
        assert error["location"]["path"] == "-"
        [span] = _spans(error, "-")
        assert _text(document, span) == at


def test_a_malformed_item_neither_ends_nor_continues_another(tmp_path: Path) -> None:
    root = _project(tmp_path / "p")
    document = json.dumps({**M09, "measures": ["x = (revenue", "line_count)"]})
    found = _decoded(_request(root, document.encode()))
    assert found["status"] == "BLOCKED"
    places = [
        (error["code"], document[error["location"]["column"] - 1 :][:4])
        for error in found["diagnostics"]
    ]
    assert places == [("PIE-P1008", "(rev"), ("PIE-P1000", ')"],')]


def test_a_request_shows_a_hundred_malformed_items(tmp_path: Path) -> None:
    root = _project(tmp_path / "p")
    items = [")"] * 90 + ["l_quantity > 1"] * 20
    found = _decoded(_request(root, {**M09, "where": items + [")"] * 90}))
    assert found["status"] == "BLOCKED" and len(found["diagnostics"]) == 100


# MySQL reads a set once only.
SET = """table few:
    from orders
    where o_orderkey < 90
    select o_orderkey, o_custkey

table dear:
    from orders
    where o_totalprice > 10
    select o_orderkey, o_custkey

table base:
    intersect distinct few, dear

model base:
    parts = lineitem on parts.l_orderkey == base.o_orderkey
    bases = count()

export model base
"""


def test_a_measure_apart_is_refused_at_its_item(tmp_path: Path) -> None:
    asked = {**M09, "dimensions": ["mode = lines.l_shipmode"], "model": "orders"}
    asked |= {"measures": ["order_total"], "where": [], "order_by": []}
    for target in TARGETS:
        root = _project(tmp_path / target, target)
        found = _decoded(_request(root, asked, target))
        assert (found["status"], found["measures"]["plan"]) == ("VERIFIED", "merged")
    text = schema("mysql") + MODELS + SET + EXPORTS
    root = _project(tmp_path / "set", "mysql", main=text)
    asked |= {"dimensions": ["o_custkey"], "model": "base"}
    asked |= {"measures": ["bases", "parts.line_quantity"]}
    document = json.dumps(asked, indent=1)
    found = _decoded(_request(root, document.encode(), "mysql"))
    [blocker] = found["blockers"]
    assert blocker["subject"]["detail"] == "measure_plan_not_admitted"
    place = _spans(blocker["location"], "-")[0]
    assert _text(document, place) == "parts.line_quantity"


@pytest.mark.parametrize(
    ("document", "message"),
    [
        (b"", "Invalid JSON request: Expecting value (line 1, column 1)."),
        (b"\xff", "Request must be valid UTF-8."),
        (b"[]", "Request must be a JSON object (line 1, column 1)."),
        (
            b'{"model": "a",\n "m\\u006fdel": "b"}',
            "Request repeats the member `model` (line 2, column 2).",
        ),
        (
            b'{"limit":\n NaN}',
            "Request member `limit` must be an integer or null (line 1, column 2).",
        ),
        (
            b'{"limit": 1e999}',
            "Request member `limit` must be an integer or null (line 1, column 2).",
        ),
        (b"[" * 200, "Request nests deeper than 128 levels."),
        (b" " * (1024 * 1024 + 1), "Request exceeds the maximum supported size of"),
        ({"format": "pietto.request.v2"}, "Request member `format` must be"),
        ({"format": None}, "Request member `format` must be a string"),
        ({"dims": []}, 'Request has no member "dims"; its members are format, module,'),
        (
            {"measures": "revenue"},
            "Request member `measures` must be a list of strings",
        ),
        ({"where": ["a", 1]}, "Request member `where` must be a list of strings"),
        ({"limit": "5"}, "Request member `limit` must be an integer or null"),
        ({"limit": True}, "Request member `limit` must be an integer or null"),
        ({"limit": 5.0}, "Request member `limit` must be an integer or null"),
        ({"model": "a, b"}, "Request member `model` must be one name"),
        ({"module": 'a" import'}, "Request member `module` must be a module path"),
        ({"measures": [], "dimensions": []}, "Request needs an item in `dimensions`"),
        ({"dimensions": ["year(a)"]}, "Request item `dimensions[0]` computes a value"),
        ({"dimensions": ["1"]}, "Request item `dimensions[0]` computes a value"),
        ({"measures": ["revenue", " "]}, "Request item `measures[1]` is empty"),
        (
            {"measures": ["revenue\n    limit 1"]},
            "Request item `measures[0]` must be written on one line",
        ),
        ({"measures": ["a, b"]}, "Request item `measures[0]` must be one item"),
        ({"order_by": ["a, b"]}, "Request item `order_by[0]` must be one item"),
        (
            b'{"where": ["a",\n "\\ud800"]}',
            "Request member `where` must not hold a lone surrogate escape "
            "(\\uD800-\\uDFFF) (line 2, column 2).",
        ),
        ({"order_by": ["   "]}, "Request item `order_by[0]` is empty"),
        (
            {"measures": [], "having": ["month > 1"]},
            "Request member `having` tests groups, which need an item in `dimensions` and one in",
        ),
        (
            {"dimensions": [], "having": ["revenue > 1"]},
            "Request member `having` tests groups, which need an item in `dimensions` and one in",
        ),
        # The query of each is larger than a module may be, in bytes, in tokens, or by the
        # dimensions that stand in two clauses.
        (
            {"where": ["l_quantity > 1"] * 50_000},
            "Request asks for a query of more than",
        ),
        (
            {"where": ["a"] * 100_001},
            "Request asks for a query of more than 1048576 bytes",
        ),
        ({"dimensions": ["a" * 600_000]}, "Request asks for a query of more than"),
    ],
)
def test_what_is_no_request_is_rejected(
    tmp_path: Path, document: bytes | dict[str, Any], message: str
) -> None:
    root = _project(tmp_path / "p")
    data = document if isinstance(document, bytes) else {**M09, **document}
    found = _decoded(_request(root, data))
    [error] = found["cli_errors"]
    assert found["status"] == "INPUT_REJECTED" and found["diagnostics"] == []
    assert (error["kind"], error["path"]) == ("request_input", "-")
    assert error["message"].startswith(message)


@pytest.mark.parametrize(
    "asked",
    [
        {"measures": ["l_shipmode", "one = 1"]},
        {"measures": ["n = row_number() window(order by l_orderkey, l_linenumber)"]},
        {"measures": ["n = sum(l_quantity) window(partition by l_shipmode)"]},
        {"measures": ["most = max(l_quantity, l_discount)"]},
        {"measures": ["paid = order.o_totalprice"]},
        {"measures": ["key = l_orderkey"], "dimensions": ["l_orderkey"]},
        {"dimensions": ["revenue"]},
    ],
)
def test_measures_aggregate_and_dimensions_do_not(
    tmp_path: Path, asked: dict[str, Any]
) -> None:
    """The query would have a row for each row of the relation, or one row for a dimension."""

    document = json.dumps(
        {**{key: M09[key] for key in ("format", "module", "model")}, **asked}
    )
    found = _decoded(_request(_project(tmp_path / "p"), document.encode()))
    [error] = found["cli_errors"]
    assert (found["status"], error["kind"]) == ("INPUT_REJECTED", "request_input")
    [(member, items)] = [item for item in asked.items() if item[0] == "measures"] or (
        asked.items()
    )
    column = document.index(json.dumps(items[0])) + 2
    assert error["message"].startswith(f"Request member `{member}` holds ")
    assert error["message"].endswith(f"(line 1, column {column}).")


def test_a_request_without_dimensions_has_one_row(tmp_path: Path) -> None:
    root = _project(tmp_path / "p")
    asked = {key: M09[key] for key in ("format", "module", "model")}
    for measure in (
        "one = 1 + line_count",
        "n = count()",
        "some = any(l.l_quantity > 2 for l in group)",
        "share = revenue / line_count if line_count > 0 else None",
        "paid = order.order_total",
    ):
        found = _decoded(_request(root, {**asked, "measures": [measure]}))
        assert found["status"] == "VERIFIED", found
    # An error of the item comes first.
    found = _decoded(_request(root, {**asked, "measures": ["l_nothing"]}))
    assert [error["code"] for error in found["diagnostics"]] == ["PIE-S2102"]


def test_a_missing_member_is_named(tmp_path: Path) -> None:
    root = _project(tmp_path / "p")
    for name in ("format", "module", "model"):
        document = {key: value for key, value in M09.items() if key != name}
        [error] = _decoded(_request(root, document))["cli_errors"]
        assert error["message"] == f"Request needs the member `{name}`."
    # The other members may be left out.
    asked = {key: M09[key] for key in ("format", "module", "model", "measures")}
    assert _request(root, asked).status == "VERIFIED"


def test_the_query_has_a_name_that_no_item_reads(tmp_path: Path) -> None:
    models = MODELS.replace("    lines = ", "    request = ").replace(
        "LineOrder(lines,", "LineOrder(request,"
    )
    text = schema("postgres") + models + EXPORTS
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": text})
    asked = {**M09, "model": "orders", "measures": ["request_ = order_count"]}
    asked |= {"dimensions": [], "order_by": []}
    asked["where"] = ["any(r.l_linenumber == 1 for r in request)"]
    assert _request(root, asked).status == "VERIFIED"


def test_no_message_advises_a_request_to_import(tmp_path: Path) -> None:
    twice = "def twice(x: Int) -> Int: return x * 2\n\nexport def twice\n"
    root = _project(tmp_path / "p", other=twice)
    asked = {**M09, "model": "orders", "dimensions": ["n = twice(o_custkey)"]}
    asked |= {"measures": ["order_count"], "where": [], "order_by": []}
    error = _decoded(_request(root, asked))["diagnostics"][0]
    assert (error["code"], error["message"]) == (
        "PIE-S2103",
        "Unknown function: twice",
    )


def test_errors_of_the_project_keep_their_place(tmp_path: Path) -> None:
    broken = "query broken:\n    from nothing\n    select:\n        a\n"
    root = _project(tmp_path / "p", other=broken)
    found = _decoded(_request(root, M09))
    assert found["status"] == "BLOCKED"
    assert {error["location"]["path"] for error in found["diagnostics"]} == {
        "other.pietto"
    }
    session = ProjectSession(root)
    assert _decoded(_request(session, M09)) == found
    (root / "other.pietto").unlink()
    for request in [M09, {**M09, "model": "absent"}, {**M09, "limit": 3}]:
        assert _request(session, request) == _request(root, request)


def test_no_file_takes_the_place_of_the_query(tmp_path: Path) -> None:
    root = _project(tmp_path / "p", **{"$request": "limit_of_all: Int = 1\n"})
    emission = _request(root, M09)
    [error] = json.loads(emission.document)["cli_errors"]
    assert emission.status == "INPUT_REJECTED"
    assert (error["kind"], error["path"]) == ("project_path", "$request.pietto")
    assert error["message"].endswith("rename it.")
    # Without a request the file is a module as any other.
    assert main(["check", "--project", str(root)]) == 0


def test_a_request_to_a_package_reads_its_modules_and_dependencies(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    models = (schema("postgres") + MODELS + EXPORTS).encode()
    again = b'from "package:example/base/main.pietto" import model orders as sales\n'
    again += b"export model sales\n"
    root = tmp_path / "p"
    root.mkdir()
    base = _TreePackage("deps/base", "base", assets=(("main.pietto", models),))
    own = _TreePackage(
        ".", "shop", assets=(("own.pietto", again),), dependencies=("deps/base",)
    )
    _write_package_tree(root, base, own)
    draft = json.dumps(contract("postgres", "deps/base/main.pietto"))
    (root / "contract.json").write_text(draft, encoding="utf-8")
    asked = {**M09, "model": "orders", "measures": ["order_total"]}
    asked |= {"dimensions": ["customer.c_mktsegment"], "where": [], "order_by": []}
    texts = []
    session = ProjectSession(root)
    for module, model in (
        ("package:example/base/main.pietto", "orders"),
        ("own.pietto", "sales"),
    ):
        request = asked | {"module": module, "model": model}
        current = _request(session, request)
        assert current == _request(session, request) == _request(root, request)
        found = _decoded(current)
        assert found["status"] == "VERIFIED", found
        assert found["request"]["owner"]["model"] == {"module": module, "name": model}
        texts.append(found["sql"])
    assert texts[0] == texts[1]
    # A module of a dependency is no module of the root package.
    private = asked | {"module": "deps/base/main.pietto"}
    refused = _request(session, private)
    assert refused == _request(root, private)
    assert _decoded(refused)["diagnostics"][0]["code"] == "PIE-S2701"
    public = asked | {"module": "package:example/base/main.pietto"}
    assert _decoded(_request(session, public))["sql"] == texts[0]
    # Fixed selectors can only read a model declared by the root package.
    for module in ("deps/base/main.pietto", public["module"]):
        args = [*_report_options(root), *_fixed("order_total", "orders", module)]
        assert main(["export-cube", *args]) == 2
        result = capsys.readouterr()
        assert not result.out and "emission_selector" in result.err

    # Return to the dependency after its manifest ceased to match its pin.
    reexport = asked | {"module": "own.pietto", "model": "sales"}
    assert _request(session, reexport).status == "VERIFIED"
    manifest = root / "deps/base/pietto-package.toml"
    manifest.write_bytes(manifest.read_bytes() + b"# changed\n")
    stale = _request(session, public)
    assert stale == _request(root, public)
    assert stale.status == "INPUT_REJECTED"


def test_the_options_of_the_command(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _project(tmp_path / "p")
    path = tmp_path / "ask.json"
    path.write_text(json.dumps(M09), encoding="utf-8")
    command = ["emit-sql", "--project", str(root), "--request", str(path)]
    options = ["--dialect", "postgres", "--emission-contract", "contract.json"]
    assert main([*command, *options, "--format", "text"]) == 0
    owner = f"owner: request {path} model main.pietto lineitem\n"
    assert owner in capsys.readouterr().out
    for selector in ("--module=main.pietto", "--kind=query", "--name=q"):
        assert main([*command, *options, selector]) == 2
        [error] = json.loads(capsys.readouterr().out)["cli_errors"]
        assert error["kind"] == "usage" and "--request" in error["message"]
    assert main(command) == 2
    message = json.loads(capsys.readouterr().out)["cli_errors"][0]["message"]
    required = "the following arguments are required: --dialect, --emission-contract"
    assert message.startswith(required)

    output = tmp_path / "out.json"
    assert main([*command, *options, "--output", str(output)]) == 0
    assert output.read_text(encoding="utf-8") == capsys.readouterr().out
    # The output replaces neither the request, by any of its names, nor a source.
    link = tmp_path / "link.json"
    link.hardlink_to(path)
    for taken in (path, link, root / "main.pietto"):
        before = taken.read_bytes()
        assert main([*command, *options, "--output", str(taken)]) == 2
        [error] = json.loads(capsys.readouterr().out)["cli_errors"]
        assert error["kind"] == "output_path" and taken.read_bytes() == before


def test_the_arguments_of_compile_request(tmp_path: Path) -> None:
    root = _project(tmp_path / "p", limits="most: Int = 5\n")
    for wrong in (None, 3, bytearray(b"{}")):
        with pytest.raises(TypeError):
            _request_path(root, wrong)
    assert _request(root, M09, constants={"most": "6"}).status == "VERIFIED"
    refused = _request(root, M09, constants={"least": "6"})
    assert refused.status == "INPUT_REJECTED"


@pytest.mark.parametrize("target", TARGETS)
def test_model_rollups_follow_the_expression_and_each_inputs_grain(
    tmp_path: Path, target: str
) -> None:
    model = MODELS.replace(
        "    avg_order =",
        """    per_order = lines.revenue / order_count
    all_orders = total(order_count)
    alias_order = order_total
    copy_plus = order_total + order_total
    global_rate = total(order_total / order_count)
    reversed_share = total(order_total) / order_total
    regular_share = order_total / total(order_total)
    average = avg(o_totalprice)
    distinct_prices = count_distinct(o_totalprice)
    avg_order =""",
    )
    root = write_project(
        tmp_path / "p", target, {"main.pietto": schema(target) + model + EXPORTS}
    )
    asked = {
        "format": "pietto.request.v1",
        "module": "main.pietto",
        "model": "orders",
        "dimensions": ["mode = lines.l_shipmode"],
        "measures": [
            "q = lines.line_quantity",
            "n = order_count",
            "unit = per_order",
            "all_orders",
            "global_rate",
            "reversed_share",
            "regular_share",
            "avg_order",
            "copy_plus",
            "average",
            "distinct_prices",
            "alias_order",
            "expr = order_count + 1",
        ],
    }
    result = _decoded(_request(root, asked, target))
    assert result["status"] == "VERIFIED", result
    plan = result["measures"]
    # The last output is a request expression. Its read alone cannot
    # establish that adding the displayed value is safe.
    assert plan["outputs"][-1]["output"] == "expr"
    assert [(r["output"], r["reason"]) for r in plan["rollups"]] == [
        ("q", "disjoint"),
        ("n", "overlap"),
        ("unit", "ratio"),
        ("all_orders", "global_total"),
        ("global_rate", "ratio"),
        ("reversed_share", "ratio"),
        ("regular_share", "ratio"),
        ("avg_order", "ratio"),
        ("copy_plus", "expression"),
        ("average", "aggregate"),
        ("distinct_prices", "aggregate"),
        ("alias_order", "overlap"),
    ]
    items = {r["output"]: r for r in plan["rollups"]}
    for name, item in items.items():
        assert item["rollup"] == ("sum" if name == "q" else "recompute")
        for part in item["components"]:
            assert plan["outputs"][part["contribution"]]["output"] == name
    assert plan["outputs"][2]["branch"] is None
    assert items["unit"]["components"] == [
        {
            "contribution": 2,
            "role": "numerator",
            "aggregate": "sum",
            "scope": "group",
            "overlap_keys": [],
        },
        {
            "contribution": 2,
            "role": "denominator",
            "aggregate": "count",
            "scope": "group",
            "overlap_keys": ["mode"],
        },
    ]
    for name, scopes in (
        ("regular_share", ["group", "global_total"]),
        ("reversed_share", ["global_total", "group"]),
        ("global_rate", ["global_total", "global_total"]),
    ):
        parts = items[name]["components"]
        assert [p["role"] for p in parts] == ["numerator", "denominator"]
        assert [p["scope"] for p in parts] == scopes
    assert [p["aggregate"] for p in items["global_rate"]["components"]] == [
        "sum",
        "count",
    ]
    assert [p["role"] for p in items["copy_plus"]["components"]] == ["input", "input"]


def test_a_measure_that_a_total_divides_keeps_its_components(tmp_path: Path) -> None:
    """Whatever else a request asks, each read has all the aggregates of its measure."""

    model = MODELS.replace(
        "    avg_order =",
        """    per_order = lines.revenue / order_count
    ranked = per_order if order_count / total(order_count) > 0 else 0
    percent = round(per_order * 100, 1)
    index = round(percent / total(percent) * 100, 1)
    mean = avg(o_totalprice)
    scaled = round(mean * total(order_count), 2)
    avg_order =""",
    )
    root = write_project(
        tmp_path / "p",
        "postgres",
        {"main.pietto": schema("postgres") + model + EXPORTS},
    )
    # An order stands under each ship mode of its lines, and a line under one.
    revenue, orders = ("sum", "group", []), ("count", "group", ["mode"])
    every = ("count", "global_total", [])
    parts = {
        "per_order": [revenue, orders],
        "ranked": [revenue, orders, orders, every],
        "percent": [revenue, orders],
        "index": [revenue, orders, ("sum", "global_total", []), every],
        # An average is one aggregate, also where its sum and count are apart.
        "scaled": [("other", "group", ["mode"]), every],
    }
    alone = [[name] for name in parts]
    for names in (*alone, [*parts], [*reversed(parts)]):
        request = {**SAME["no_dimension"][0], "measures": names}
        request["dimensions"] = ["mode = lines.l_shipmode"]
        document = _decoded(_request(root, request))
        assert document["status"] == "VERIFIED", document
        found = document["measures"]
        shown = {
            item["output"]: [
                (part["aggregate"], part["scope"], part["overlap_keys"])
                for part in item["components"]
            ]
            for item in found["rollups"]
        }
        assert shown == {name: parts[name] for name in names}, names
        divided = [item for item in found["outputs"] if item["read"] == "per_order"]
        for item in divided:
            assert (item["branch"], item["additive"]) == (None, False)
            assert item["overlap_keys"] == ["mode"]


@pytest.mark.parametrize("beside", [[], ["lines.line_quantity"]])
def test_a_test_of_a_group_is_one_aggregate(tmp_path: Path, beside: list[str]) -> None:
    model = MODELS.replace(
        "    avg_order =",
        """    urgent = any(o.o_orderpriority == "1-URGENT" for o in group)
    settled = all(o.o_totalprice > 0 for o in group)
    several = order_count > 1
    avg_order =""",
    )
    root = write_project(
        tmp_path / "p",
        "postgres",
        {"main.pietto": schema("postgres") + model + EXPORTS},
    )
    names = ["urgent", "settled", "several"]
    request = {**SAME["no_dimension"][0], "measures": [*names, *beside]}
    request["dimensions"] = ["o_custkey"]
    document = _decoded(_request(root, request))
    assert document["status"] == "VERIFIED", document
    found = {
        item["output"]: (item["reason"], [part["role"] for part in item["components"]])
        for item in document["measures"]["rollups"]
    }
    assert [found[name] for name in names] == [
        ("aggregate", ["value"]),
        ("aggregate", ["value"]),
        # A comparison of a count is no aggregate.
        ("expression", ["input"]),
    ]


def test_the_same_request_rechecks_changed_model_rollups(tmp_path: Path) -> None:
    root = _project(tmp_path / "p")
    session = ProjectSession(root)
    request = {**SAME["no_dimension"][0], "dimensions": ["o_orderpriority"]}
    source = root / "main.pietto"
    original = source.read_text(encoding="utf-8")
    for definition, rollup, reason in (
        ("count()", "sum", "disjoint"),
        ("count_distinct(o_custkey)", "recompute", "aggregate"),
        ("total(count())", "recompute", "global_total"),
        ("count()", "sum", "disjoint"),
    ):
        source.write_text(
            original.replace("order_count = count()", f"order_count = {definition}"),
            encoding="utf-8",
        )
        found = _request(session, request)
        assert found == _request(root, request)
        [item] = _decoded(found)["measures"]["rollups"]
        assert (item["rollup"], item["reason"]) == (rollup, reason)


def test_disjoint_float_sums_still_need_recomputation(tmp_path: Path) -> None:
    root = sqlite.write(
        tmp_path / "p",
        """model orders:
    balance = sum(price)
    exact_amount = sum(amount)
export model orders
""",
        sqlite.contract(),
    )
    request = {
        **SAME["no_dimension"][0],
        "dimensions": ["note"],
        "measures": ["b = balance", "exact_amount"],
    }
    doc = _decoded(_request(root, request, "sqlite"))
    assert doc["status"] == "VERIFIED", doc
    plan = doc["measures"]
    # Both read each order only once. Summing the Float groups
    # [1e16, 1] and [-1e16] can still lose the 1.
    assert all(o["additive"] and not o["overlap_keys"] for o in plan["outputs"])
    assert [(r["output"], r["rollup"], r["reason"]) for r in plan["rollups"]] == [
        ("b", "recompute", "precision"),
        ("exact_amount", "sum", "disjoint"),
    ]
