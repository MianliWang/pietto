"""`pietto contract draft` writes the contract entries a snapshot proves and reviews the rest."""

import json
import os
from pathlib import Path

import pytest

import _pietto_cli_public as cli
import _pietto_project_contract as contract

RELEASES = {
    "postgres": "18.7",
    "mysql": "8.4.13",
    "duckdb": "2.0.1",
    "sqlite": "3.53.1",
}
RELATIONS = {
    "postgres": {"namespace": "public", "name": "region"},
    "mysql": {"namespace": "tpch", "name": "region"},
    "duckdb": {"namespace": "arrow", "name": "region"},
    "sqlite": {"namespace": "main", "name": "region"},
}
STORAGES = {
    "postgres": ({"kind": "pg_int8"}, {"kind": "pg_text"}),
    "mysql": ({"kind": "my_bigint"}, {"kind": "my_varchar", "length": 25}),
    "duckdb": ({"kind": "arrow_int64"}, {"kind": "arrow_string"}),
    "sqlite": ({"kind": "sqlite_integer"}, {"kind": "sqlite_text"}),
}


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_each_target_drafts_a_contract_its_queries_verify_with(
    tmp_path: Path, dialect: str
):
    root = contract.project(tmp_path, dialect)
    run = contract.draft(
        root, dialect, "--from", contract.write_snapshot(tmp_path, dialect), "--write"
    )
    assert (run.code, run.err) == (0, b"")
    document = run.json
    assert (document["ok"], document["errors"], document["written"]) == (
        True,
        [],
        ["contract.json"],
    )
    drafted = document["contract"]
    assert drafted["target"] == {"family": dialect, "release": RELEASES[dialect]}
    assert [s["selector"]["name"] for s in drafted["sources"]] == ["region", "nation"]
    region = drafted["sources"][0]
    assert region["relation"] == RELATIONS[dialect]
    assert [f["column"] for f in region["fields"]] == [
        "r_regionkey",
        "r_name",
        "r_comment",
    ]
    key, name = (f["representation"]["storage"] for f in region["fields"][:2])
    assert (key, name) == STORAGES[dialect]
    assert json.loads((root / "contract.json").read_text(encoding="utf-8")) == drafted
    reviewed = contract.details(document["review"])
    assert ("source_domain_unproven", "region", "r_regionkey") in reviewed
    assert ("premise_unproven", "region", None) in reviewed

    emitted = cli.run(
        "emit-sql",
        "--project",
        root,
        "--module",
        "main.pietto",
        "--kind",
        "query",
        "--name",
        "regions",
        "--dialect",
        dialect,
        "--emission-contract",
        "contract.json",
        "--format",
        "json",
    )
    assert emitted.json["status"] == "VERIFIED"


EDGE = """shape Edge:
    id: Int
    t: Text
    d: Text
    v: Text
    i4: Text
    nv: Int
    gone: Int
    k: Text | None
    ts: Timestamp | None
    ts6: Timestamp | None
    wide: Decimal(65, 2) | None
    lost: Int
    edge_k = unique(k)
    edge_t = unique(t)

source edge: Edge = postgres.table("extra.edge")
"""


def test_the_review_names_what_the_catalog_does_not_prove(tmp_path: Path):
    root = cli.project(tmp_path, {"main.pietto": EDGE})
    run = contract.draft(
        root, "postgres", "--from", contract.write_snapshot(tmp_path, "postgres")
    )
    assert run.code == 0
    reviewed = contract.details(run.json["review"])
    for item in [
        ("source_collation_mismatch", "edge", "d"),
        ("source_null_unproven", "edge", "d"),
        ("source_column_type_mismatch", "edge", "i4"),
        ("source_null_unproven", "edge", "nv"),
        ("source_column_missing", "edge", "gone"),
        # The routes read only timestamp(6), and no Decimal is wider than 65 digits.
        ("source_column_unrepresentable", "edge", "ts"),
        ("source_column_unrepresentable", "edge", "wide"),
        ("source_column_missing", "edge", "lost"),
    ]:
        assert item in reviewed
    keys = [
        i["note"] for i in run.json["review"] if i["detail"] == "source_key_unproven"
    ]
    assert keys == ["no valid key of the catalog proves edge_k"]
    fields = run.json["contract"]["sources"][0]["fields"]
    assert [f["name"] for f in fields] == ["id", "t", "d", "v", "nv", "k", "ts6"]
    assert fields[-1]["representation"]["storage"] == {
        "kind": "pg_timestamp",
        "fractional_seconds": 6,
    }
    first, second = (
        i for i in run.json["review"] if i["detail"] == "source_column_missing"
    )
    # The relation's unmapped columns are listed once, on the first missing column.
    assert first["related"][:2] == ["p", "ch"]
    assert second["related"] == []


@pytest.mark.parametrize(
    "dialect, storages",
    [
        (
            "postgres",
            {
                "v": {"kind": "pg_varchar", "length": 10},
                "ch": {"kind": "pg_char", "length": 5},
            },
        ),
        (
            "mysql",
            {
                "c": {"kind": "my_char", "length": 3},
                "tx": {"kind": "my_text", "length": 65535},
            },
        ),
    ],
)
def test_a_text_column_is_drafted_with_its_own_type_and_checks_clean(
    tmp_path: Path, dialect: str, storages: dict
):
    fields = "".join(f"    {name}: Text | None\n" for name in storages)
    text = f'shape Edge:\n{fields}\nsource edge: Edge = {dialect}.table("extra.edge")\n'
    root = cli.project(tmp_path, {"main.pietto": text})
    snapshot = contract.write_snapshot(tmp_path, dialect)
    run = contract.draft(root, dialect, "--from", snapshot, "--write")
    found = run.json["contract"]["sources"][0]["fields"]
    assert {f["name"]: f["representation"]["storage"] for f in found} == storages
    checked = contract.check(root, snapshot, "--format", "json").json["findings"]
    assert {i["detail"] for i in checked} <= {"source_collation_mismatch"}


def test_unmapped_columns_are_listed_once_per_relation(tmp_path: Path):
    text = (
        "shape Region:\n    r_regionkey: Int\n    gone: Int\n\n"
        "shape Names:\n    r_label: Text\n\n"
        'source region: Region = postgres.table("region")\n'
        'source names: Names = postgres.table("region")\n'
    )
    root = cli.project(tmp_path, {"main.pietto": text})
    run = contract.draft(
        root, "postgres", "--from", contract.write_snapshot(tmp_path, "postgres")
    )
    assert run.code == 0
    # On the relation's first item, whose note says so: every column an entry with a missing one
    # leaves unmapped.
    assert [
        (i["source"]["name"], i["field"], i["related"], i["note"])
        for i in run.json["review"]
        if i["detail"] == "source_column_missing"
    ] == [
        (
            "region",
            "gone",
            ["r_regionkey", "r_name", "r_comment"],
            "public.region has no column gone; its unmapped columns are related",
        ),
        ("names", "r_label", [], "public.region has no column r_label"),
    ]


def test_existing_entries_stay_unless_replaced(tmp_path: Path):
    root = contract.project(tmp_path, "postgres")
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    assert contract.draft(root, "postgres", "--from", snapshot, "--write").code == 0
    written = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    written["sources"][0]["fields"][0]["representation"]["domain"]["min"] = "0"
    (root / "contract.json").write_text(json.dumps(written), encoding="utf-8")

    kept = contract.draft(root, "postgres", "--from", snapshot)
    assert kept.json["contract"] == written
    assert not [
        i for i in kept.json["review"] if (i["source"] or {}).get("name") == "region"
    ]
    replaced = contract.draft(
        root, "postgres", "--from", snapshot, "--replace", "region"
    )
    domain = replaced.json["contract"]["sources"][0]["fields"][0]["representation"][
        "domain"
    ]
    assert domain["min"] == "-9223372036854775808"
    unknown = contract.draft(
        root, "postgres", "--from", snapshot, "--replace", "regions"
    )
    assert unknown.code == 2
    assert unknown.json["errors"][0]["kind"] == "usage"


def public_only(document: dict) -> None:
    document["relations"] = [
        r for r in document["relations"] if r["namespace"] == "public"
    ]


def test_a_new_module_declares_the_relations_no_source_names(tmp_path: Path):
    root = contract.project(tmp_path, "postgres")
    snapshot = contract.write_snapshot(tmp_path, "postgres", public_only)
    run = contract.draft(
        root, "postgres", "--from", snapshot, "--module", "tpch.pietto", "--write"
    )
    assert run.code == 0, run.json["errors"]
    assert run.json["written"] == ["tpch.pietto", "contract.json"]
    source = (root / "tpch.pietto").read_text(encoding="utf-8")
    assert source == run.json["module"]["source"]
    assert "shape Lineitem:\n" in source
    assert "    lineitem_key = unique(l_orderkey, l_linenumber)\n" in source
    assert 'source orders: Orders = postgres.table("public.orders")\n' in source
    assert (
        "relationship LineitemOrders(child: Lineitem, parent: Orders): "
        "child.l_orderkey == parent.o_orderkey\n"
    ) in source
    assert "shape Region" not in source
    unproven = [
        i["note"] for i in run.json["review"] if i["detail"] == "relationship_unproven"
    ]
    assert unproven == [
        f"fk_{child}_{child[0]}_nationkey references public.nation, which this module declares "
        "no shape for; no relationship is written"
        for child in ("customer", "supplier")
    ]
    selectors = [s["selector"] for s in run.json["contract"]["sources"]]
    assert {"module": "tpch.pietto", "kind": "source", "name": "lineitem"} in selectors

    query = 'from "tpch.pietto" import source orders\n\nquery big:\n    from orders\n    select o_orderkey\n'
    (root / "big.pietto").write_text(query, encoding="utf-8")
    assert cli.run("check", "--project", root).code == 0
    emitted = cli.run(
        "emit-sql",
        "--project",
        root,
        "--module",
        "big.pietto",
        "--kind",
        "query",
        "--name",
        "big",
        "--dialect",
        "postgres",
        "--emission-contract",
        "contract.json",
        "--format",
        "json",
    )
    assert emitted.json["status"] == "VERIFIED"
    again = contract.draft(
        root, "postgres", "--from", snapshot, "--module", "tpch.pietto"
    )
    assert (again.code, again.json["errors"][0]["kind"]) == (2, "output_path")


def test_ambiguity_and_names_no_declaration_can_take_are_refused(tmp_path: Path):
    root = contract.project(tmp_path, "postgres")

    def twice(document: dict) -> None:
        document["relations"].append(
            {**contract.relation(document, "public", "region"), "namespace": "extra"}
        )

    run = contract.draft(
        root, "postgres", "--from", contract.write_snapshot(tmp_path, "postgres", twice)
    )
    assert (run.code, run.json["contract"]) == (2, None)
    error = run.json["errors"][0]
    assert error["kind"] == "draft_relation_conflict"
    assert "extra.region, public.region" in error["message"]

    whole = contract.write_snapshot(tmp_path, "postgres", name="whole.json")
    named = contract.draft(root, "postgres", "--from", whole, "--module", "all.pietto")
    assert named.code == 2
    assert named.json["errors"][0]["kind"] == "draft_relation_conflict"
    assert "o'dd\\sch.Mixed Case" in named.json["errors"][0]["message"]
    assert not (root / "all.pietto").exists()

    # Declarations of two relations that take one name: separate modules part them.
    def two_schemas(document: dict) -> None:
        region = contract.relation(document, "public", "region")
        document["relations"] = [region, {**region, "namespace": "extra"}]

    bare = cli.project(tmp_path / "bare", {"main.pietto": "shape Z:\n    z: Int\n"})
    two = contract.write_snapshot(tmp_path, "postgres", two_schemas, name="two.json")
    across = contract.draft(bare, "postgres", "--from", two, "--module", "two.pietto")
    assert (across.code, across.json["errors"][0]["message"]) == (
        2,
        "Two generated declarations would take one name: Region for extra.region, Region "
        "for public.region, region for extra.region, region for public.region. Draft the "
        "relations into separate modules or declare them by hand.",
    )


def test_two_snapshots_must_describe_a_relation_alike(tmp_path: Path):
    root = contract.project(tmp_path, "postgres")
    first = contract.write_snapshot(tmp_path, "postgres", name="a.json")

    def renamed(document: dict) -> None:
        contract.relation(document, "public", "region")["columns"][2]["name"] = "r_note"

    second = contract.write_snapshot(tmp_path, "postgres", renamed, name="b.json")
    same = contract.draft(root, "postgres", "--from", first, "--from", first)
    assert same.code == 0
    run = contract.draft(root, "postgres", "--from", first, "--from", second)
    assert run.code == 2
    assert run.json["errors"][0]["kind"] == "draft_input_mismatch"
    assert "public.region" in run.json["errors"][0]["message"]


def only(*names: tuple[str, str]):
    def change(document: dict) -> None:
        document["relations"] = [
            r for r in document["relations"] if (r["namespace"], r["name"]) in names
        ]

    return change


def test_a_new_module_takes_no_wider_decimal(tmp_path: Path):
    def narrow(document: dict) -> None:
        only(("extra", "edge"))(document)
        edge = document["relations"][0]
        edge["columns"] = [c for c in edge["columns"] if c["name"] in ("id", "wide")]
        edge["constraints"] = [k for k in edge["constraints"] if k["type"] == "p"]
        edge["unique_indexes"] = []
        # A relation none of whose columns has a storage gets no shape: a shape needs a field.
        wide = {**edge, "name": "wide", "constraints": []}
        wide["columns"] = [{**edge["columns"][1], "ordinal": 1}]
        document["relations"].append(wide)

    root = contract.project(tmp_path, "postgres")
    snapshot = contract.write_snapshot(tmp_path, "postgres", narrow)
    run = contract.draft(
        root, "postgres", "--from", snapshot, "--module", "edge.pietto"
    )
    assert run.code == 0, run.json["errors"]
    assert "wide" not in run.json["module"]["source"]
    unrepresentable = [
        (i["column"], i["note"])
        for i in run.json["review"]
        if i["detail"] == "source_column_unrepresentable"
    ]
    assert unrepresentable == [
        (
            "wide",
            "no postgres storage describes numeric(70,2); the shape leaves it out",
        ),
        (
            "wide",
            "no postgres storage describes numeric(70,2); the shape leaves it out",
        ),
        (
            None,
            "no column of extra.wide has a postgres storage; the module declares no "
            "shape for it",
        ),
    ]
    assert "shape Wide" not in run.json["module"]["source"]


def test_module_names_never_take_a_builtin_type(tmp_path: Path):
    def renamed(document: dict) -> None:
        public_only(document)
        contract.relation(document, "public", "region")["name"] = "date"

    root = cli.project(tmp_path, {"main.pietto": "shape Z:\n    z: Int\n"})
    snapshot = contract.write_snapshot(tmp_path, "postgres", renamed)
    run = contract.draft(root, "postgres", "--from", snapshot, "--module", "all.pietto")
    assert (run.code, run.json["errors"][0]["kind"]) == (2, "draft_relation_conflict")
    assert "public.date" in run.json["errors"][0]["message"]


def test_a_module_the_project_does_not_select_is_refused(tmp_path: Path):
    snapshot = contract.write_snapshot(tmp_path, "postgres", public_only)
    for n, (config, module) in enumerate(
        [
            ('include = ["main.pietto"]', "drafted.pietto"),
            ('include = ["*.pietto"]\nexclude = ["drafted.pietto"]', "drafted.pietto"),
        ]
    ):
        root = cli.project(
            tmp_path / f"p{n}",
            {"main.pietto": "shape Z:\n    z: Int\n"},
            config=f"schema_version = 2\n\n[sources]\n{config}\n",
        )
        run = contract.draft(
            root, "postgres", "--from", snapshot, "--module", module, "--write"
        )
        assert (run.code, run.json["errors"][0]["kind"]) == (2, "output_path")
        assert run.json["written"] == [] and not (root / module).exists()
        assert not (root / "contract.json").exists()
    # Selection does not enter a linked directory, though `**` would match the path.
    root = cli.project(
        tmp_path / "linked",
        {"main.pietto": "shape Z:\n    z: Int\n"},
        config='schema_version = 2\n\n[sources]\ninclude = ["**/*.pietto"]\n',
    )
    (root / "real").mkdir()
    try:
        os.symlink(root / "real", root / "link", target_is_directory=True)
    except OSError:
        pytest.skip("this platform makes no symbolic link")
    run = contract.draft(
        root, "postgres", "--from", snapshot, "--module", "link/drafted.pietto"
    )
    assert (run.code, run.json["errors"][0]["kind"]) == (2, "output_path")


def test_mysql_columns_match_without_letter_case(tmp_path: Path):
    def upper(document: dict) -> None:
        contract.relation(document, "tpch", "region")["columns"][1]["name"] = "R_NAME"

    root = contract.project(tmp_path, "mysql")
    snapshot = contract.write_snapshot(tmp_path, "mysql", upper)
    run = contract.draft(root, "mysql", "--from", snapshot, "--write")
    assert run.code == 0
    region = run.json["contract"]["sources"][0]
    assert [(f["name"], f["column"]) for f in region["fields"]][1] == (
        "r_name",
        "R_NAME",
    )
    assert "source_column_missing" not in {i["detail"] for i in run.json["review"]}
    assert contract.check(root, snapshot).code == 0


def test_two_foreign_keys_to_one_parent_are_two_relationships(tmp_path: Path):
    def pair(document: dict) -> None:
        only(("extra", "child"), ("extra", "edge"))(document)
        edge = contract.relation(document, "extra", "edge")
        edge["columns"] = [c for c in edge["columns"] if c["name"] in ("id", "t")]
        edge["unique_indexes"] = []

    root = contract.project(tmp_path, "postgres")
    snapshot = contract.write_snapshot(tmp_path, "postgres", pair)
    run = contract.draft(
        root, "postgres", "--from", snapshot, "--module", "edges.pietto", "--write"
    )
    assert run.code == 0, run.json["errors"]
    assert cli.run("check", "--project", root).code == 0
    source = run.json["module"]["source"]
    assert (
        "relationship ChildEdgeEdgeId(child: Child, parent: Edge): "
        "child.edge_id == parent.id\n"
    ) in source
    assert (
        "relationship ChildEdgeEdgeT(child: Child, parent: Edge): "
        "child.edge_t == parent.t\n"
    ) in source


def test_a_foreign_key_of_a_parent_of_inheritance_children_is_reviewed(tmp_path: Path):
    def pair(document: dict) -> None:
        only(("extra", "parent"), ("extra", "edge"))(document)
        edge = contract.relation(document, "extra", "edge")
        edge["columns"] = [c for c in edge["columns"] if c["name"] == "id"]
        edge["constraints"] = [k for k in edge["constraints"] if k["type"] == "p"]
        edge["unique_indexes"] = []

    root = cli.project(tmp_path, {"main.pietto": "shape Z:\n    z: Int\n"})
    snapshot = contract.write_snapshot(tmp_path, "postgres", pair)
    run = contract.draft(
        root, "postgres", "--from", snapshot, "--module", "parent.pietto"
    )
    assert run.code == 0, run.json["errors"]
    assert (
        "relationship ParentEdge(child: Parent, parent: Edge): child.r == parent.id\n"
    ) in run.json["module"]["source"]
    # A read of extra.parent returns its child's rows, which the foreign key does not cover.
    assert [
        i["note"] for i in run.json["review"] if i["detail"] == "relationship_unproven"
    ] == [
        "parent_r_fkey is on a table with inheritance children: rows may break the "
        "relationship"
    ]


def test_a_parent_spelled_in_two_letter_cases_is_one_parent(tmp_path: Path):
    def cased(column: str, parent: str):
        def change(document: dict) -> None:
            only(("main", "edge"), ("main", "textpk"))(document)
            keys = contract.relation(document, "main", "textpk")["foreign_keys"]
            # The fixture's REFERENCES Edge beside a REFERENCES edge: SQLite resolves both.
            other = next(k for k in keys if k["column"] == "other")
            other.update(column=column, references={"name": "edge", "column": parent})

        return change

    root = cli.project(tmp_path, {"main.pietto": "shape Z:\n    z: Int\n"})
    snapshot = contract.write_snapshot(tmp_path, "sqlite", cased("other", "k"))
    run = contract.draft(
        root, "sqlite", "--from", snapshot, "--module", "lite.pietto", "--write"
    )
    assert run.code == 0, run.json["errors"]
    assert cli.run("check", "--project", root).code == 0
    source = run.json["module"]["source"]
    assert (
        "relationship TextpkEdgeParent(child: Textpk, parent: Edge): "
        "child.parent == parent.id\n"
    ) in source
    assert (
        "relationship TextpkEdgeOther(child: Textpk, parent: Edge): "
        "child.other == parent.k\n"
    ) in source
    # Two keys over one column take one name, which no separate module can part.
    same = contract.write_snapshot(
        tmp_path, "sqlite", cased("parent", "id"), name="same.json"
    )
    other = cli.project(tmp_path / "same", {"main.pietto": "shape Z:\n    z: Int\n"})
    refused = contract.draft(other, "sqlite", "--from", same, "--module", "same.pietto")
    assert (refused.code, refused.json["errors"][0]["message"]) == (
        2,
        "Two generated declarations would take one name: TextpkEdgeParent for "
        "main.textpk. Declare them by hand.",
    )


@pytest.mark.parametrize("dialect", ["duckdb", "sqlite"])
def test_a_constraint_may_spell_its_columns_in_another_letter_case(
    tmp_path: Path, dialect: str
):
    def spelled(document: dict) -> None:
        only(("main", "region"), ("main", "nation"))(document)
        nation = contract.relation(document, "main", "nation")
        # DuckDB reports every column as the constraint does, and SQLite the referenced ones.
        if dialect == "sqlite":
            to = {"name": "Region", "column": "R_REGIONKEY"}
            key = {"id": 0, "position": 0, "column": "n_regionkey", "references": to}
            nation["foreign_keys"] = [key]
            return
        for table in document["relations"]:
            for key in table["constraints"]:
                key["columns"] = [column.upper() for column in key["columns"]]
        to = {"name": "Region", "columns": ["R_REGIONKEY"]}
        key = {"name": "fk", "type": "FOREIGN KEY", "columns": ["N_REGIONKEY"]}
        nation["constraints"].append({**key, "references": to})

    root = cli.project(tmp_path, {"main.pietto": "shape Z:\n    z: Int\n"})
    snapshot = contract.write_snapshot(tmp_path, dialect, spelled)
    run = contract.draft(root, dialect, "--from", snapshot, "--module", "new.pietto")
    assert run.code == 0, run.json["errors"]
    source = run.json["module"]["source"]
    assert "    nation_key = unique(n_nationkey)\n" in source
    assert "    region_key = unique(r_regionkey)\n" in source
    assert "child.n_regionkey == parent.r_regionkey\n" in source


SQLITE_SOURCES = """shape S:
    id: Int

source edge: S = sqlite.table("edge")
source upper: S = sqlite.table("EDGE")
source loose: S = sqlite.table("loose")
source gen: S = sqlite.table("gen")
source filtered: S = sqlite.table("filtered")
source expr: S = sqlite.table("expr")
source v_edge: S = sqlite.table("v_edge")
"""


def test_sqlite_file_reads_only_plain_strict_tables(tmp_path: Path):
    root = cli.project(tmp_path, {"main.pietto": SQLITE_SOURCES})
    snapshot = contract.write_snapshot(tmp_path, "sqlite")
    run = contract.draft(root, "sqlite", "--from", snapshot)
    assert run.code == 0
    assert [s["selector"]["name"] for s in run.json["contract"]["sources"]] == ["edge"]
    refused = [
        (i["detail"], i["source"]["name"], i["note"])
        for i in run.json["review"]
        if i["detail"]
        in (
            "source_object_mismatch",
            "source_columns_mismatch",
            "source_relation_missing",
        )
    ]
    assert refused == [
        (
            "source_relation_missing",
            "upper",
            "no relation of the input is main.EDGE; main.edge differs only in letter "
            "case, and sqlite_file reads only the exact name",
        ),
        (
            "source_object_mismatch",
            "loose",
            "sqlite_file does not read main.loose: it is not a STRICT table; "
            "no entry is written",
        ),
        (
            "source_columns_mismatch",
            "gen",
            "sqlite_file does not read main.gen: its column g is generated; "
            "no entry is written",
        ),
        (
            "source_object_mismatch",
            "filtered",
            "sqlite_file does not read main.filtered: its index filtered_k has a "
            "WHERE clause; no entry is written",
        ),
        (
            "source_object_mismatch",
            "expr",
            "sqlite_file does not read main.expr: its index expr_n has an "
            "expression key; no entry is written",
        ),
        (
            "source_object_mismatch",
            "v_edge",
            "sqlite_file does not read main.v_edge: it is a view; no entry is written",
        ),
    ]


def test_a_new_sqlite_module_declares_only_tables_sqlite_file_reads(tmp_path: Path):
    root = cli.project(tmp_path, {"main.pietto": "shape Z:\n    z: Int\n"})
    snapshot = contract.write_snapshot(tmp_path, "sqlite")
    run = contract.draft(
        root, "sqlite", "--from", snapshot, "--module", "lite.pietto", "--write"
    )
    assert run.code == 0, run.json["errors"]
    assert cli.run("check", "--project", root).code == 0
    source = run.json["module"]["source"]
    entries = {s["relation"]["name"] for s in run.json["contract"]["sources"]}
    refused = {
        (i["relation"]["name"], i["detail"])
        for i in run.json["review"]
        if i["detail"] in ("source_object_mismatch", "source_columns_mismatch")
    }
    assert refused == {
        ("loose", "source_object_mismatch"),
        ("gen", "source_columns_mismatch"),
        ("filtered", "source_object_mismatch"),
        ("expr", "source_object_mismatch"),
        ("v_edge", "source_object_mismatch"),
    }
    for name, shape in [
        ("loose", "Loose"),
        ("gen", "Gen"),
        ("filtered", "Filtered"),
        ("expr", "Expr"),
        ("v_edge", "VEdge"),
    ]:
        assert f"shape {shape}:" not in source and name not in entries
    assert "shape Textpk:" in source and "textpk" in entries
    # The fixture's REFERENCES Edge names main.edge: SQLite resolves it without letter case.
    assert (
        "relationship TextpkEdge(child: Textpk, parent: Edge): child.parent == parent.id\n"
    ) in source
