"""`pietto contract check` reports, field by field, what a contract states that a snapshot no
longer shows, with the words the routes use."""

import json
from pathlib import Path

import pytest

import _pietto_cli_public as cli
import _pietto_project_contract as contract


def drafted(tmp_path: Path, dialect: str) -> tuple[Path, Path]:
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    assert contract.draft(root, dialect, "--from", snapshot, "--write").code == 0
    return root, snapshot


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_a_drafted_contract_checks_clean_on_each_target(tmp_path: Path, dialect: str):
    root, snapshot = drafted(tmp_path, dialect)
    assert contract.check(root, snapshot).code == 0
    run = contract.check(root, snapshot, "--format", "json")
    assert (run.code, run.json["ok"], run.json["findings"], run.json["dialect"]) == (
        0,
        True,
        [],
        dialect,
    )


def drifted(document: dict) -> None:
    region = contract.relation(document, "public", "region")
    region["columns"][2]["name"] = "r_note"
    nation = contract.relation(document, "public", "nation")
    columns = {c["name"]: c for c in nation["columns"]}
    columns["n_name"]["collation"] = "default"
    columns["n_comment"].update(not_null=False, not_null_valid=None)
    columns["n_regionkey"].update(type="integer", type_oid=23, type_name="int4")
    nation["constraints"] = [k for k in nation["constraints"] if k["type"] != "p"]


def test_drift_is_reported_field_by_field(tmp_path: Path):
    root, _ = drafted(tmp_path, "postgres")
    changed = contract.write_snapshot(
        tmp_path, "postgres", drifted, name="drifted.json"
    )
    run = contract.check(root, changed, "--format", "json")
    assert (run.code, run.json["ok"], run.json["errors"]) == (1, False, [])
    assert contract.details(run.json["findings"]) == [
        ("source_column_missing", "region", "r_comment"),
        ("source_collation_mismatch", "nation", "n_name"),
        ("source_column_type_mismatch", "nation", "n_regionkey"),
        ("source_null_unproven", "nation", "n_comment"),
        ("source_key_unproven", "nation", None),
    ]
    missing = run.json["findings"][0]
    assert missing["related"] == ["r_note"]
    assert missing["relation"] == {"namespace": "public", "name": "region"}
    assert "en_US.utf8" in run.json["findings"][1]["note"]
    assert (
        run.json["findings"][2]["note"]
        == "the contract stores pg_int8; the column is integer"
    )
    assert run.json["findings"][4]["related"] == ["n_nationkey"]

    text = contract.check(root, changed)
    assert text.code == 1 and text.err == b""
    assert text.text.splitlines()[0] == (
        "main.pietto: source region: field r_comment: source_column_missing: public.region has "
        "no column r_comment; its unmapped columns are related: r_note"
    )

    def only_missing(document: dict) -> None:
        region = contract.relation(document, "public", "region")
        region["columns"] = [c for c in region["columns"] if c["name"] != "r_comment"]

    gone = contract.write_snapshot(tmp_path, "postgres", only_missing, name="gone.json")
    (item,) = contract.check(root, gone, "--format", "json").json["findings"]
    assert (item["detail"], item["related"], item["note"]) == (
        "source_column_missing",
        [],
        "public.region has no column r_comment",
    )


def test_a_missing_relation_and_an_undescribed_field(tmp_path: Path):
    root, snapshot = drafted(tmp_path, "postgres")
    written = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    del written["sources"][1]["fields"][3]
    (root / "contract.json").write_text(json.dumps(written), encoding="utf-8")

    def without_region(document: dict) -> None:
        document["relations"].remove(contract.relation(document, "public", "region"))

    gone = contract.write_snapshot(
        tmp_path, "postgres", without_region, name="gone.json"
    )
    run = contract.check(root, gone, "--format", "json")
    assert run.code == 1
    assert contract.details(run.json["findings"]) == [
        ("source_relation_missing", "region", None),
        ("contract_field_missing", "nation", "n_comment"),
    ]
    assert run.json["findings"][0]["relation"] == {
        "namespace": "public",
        "name": "region",
    }


def test_a_snapshot_of_another_target_is_an_input_error(tmp_path: Path):
    root, _ = drafted(tmp_path, "postgres")
    other = contract.write_snapshot(tmp_path, "mysql", name="mysql.json")
    run = contract.check(root, other, "--format", "json")
    assert (run.code, run.json["ok"], run.json["findings"]) == (2, False, [])
    error = run.json["errors"][0]
    assert (error["kind"], error["message"]) == (
        "snapshot_dialect_mismatch",
        "The snapshot is of mysql; the contract is postgres.",
    )
    assert error["path"].endswith("mysql.json")
    text = contract.check(root, other)
    assert text.code == 2 and text.out == b""
    assert text.err.startswith(
        b"pietto contract check: error: snapshot_dialect_mismatch: "
    )


@pytest.mark.parametrize(
    ("dialect", "old", "now"),
    [("postgres", "18.6", "18.7"), ("mysql", "8.4.12", "8.4.13")],
)
def test_a_contract_of_a_replaced_release_is_an_input_error(
    tmp_path: Path, dialect: str, old: str, now: str
):
    """Neither command reads it, whatever it would write; with the new word both do."""
    root, snapshot = drafted(tmp_path, dialect)
    path = root / "contract.json"
    current = path.read_bytes()
    word = f'"release": "{now}"'.encode()
    assert current.count(word) == 1
    path.write_bytes(current.replace(word, f'"release": "{old}"'.encode()))
    draft = ("--from", snapshot, "--replace", "region", "--write")
    runs = (
        contract.draft(root, dialect, *draft),
        contract.check(root, snapshot, "--format", "json"),
    )
    for run in runs:
        assert run.code == 2
        assert [(e["kind"], e["message"]) for e in run.json["errors"]] == [
            (
                "emission_contract_schema",
                "The emission contract must be pietto.emission-contract.v1 for "
                f"{dialect} {now}.",
            )
        ]
    assert word not in path.read_bytes()
    path.write_bytes(current)
    assert contract.draft(root, dialect, *draft).code == 0
    assert contract.check(root, snapshot).code == 0


def test_unmapped_columns_are_listed_once_per_relation(tmp_path: Path):
    names = 'shape Names:\n    r_name: Text\n\nsource names: Names = postgres.table("region")\n'
    root = contract.project(tmp_path, "postgres", {"names.pietto": names})
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    assert contract.draft(root, "postgres", "--from", snapshot, "--write").code == 0

    def two(document: dict) -> None:
        columns = contract.relation(document, "public", "region")["columns"]
        columns[1]["name"], columns[2]["name"] = "r_label", "r_note"

    changed = contract.write_snapshot(tmp_path, "postgres", two, name="two.json")
    run = contract.check(root, changed, "--format", "json")
    # On the relation's first finding, whose note says so: every column an entry with a missing
    # one leaves unmapped.
    assert [
        (f["source"]["name"], f["field"], f["related"], f["note"])
        for f in run.json["findings"]
    ] == [
        (
            "region",
            "r_name",
            ["r_regionkey", "r_label", "r_note"],
            "public.region has no column r_name; its unmapped columns are related",
        ),
        ("region", "r_comment", [], "public.region has no column r_comment"),
        ("names", "r_name", [], "public.region has no column r_name"),
    ]


def test_a_parent_of_inheritance_children_proves_less(tmp_path: Path):
    shapes = (
        "shape P:\n    id: Int\n    a: Int\n    b: Int\n    p_key = unique(id)\n\n"
        'source parent: P = postgres.table("extra.parent")\n'
    )
    root = cli.project(tmp_path, {"main.pietto": shapes})

    def childless(document: dict) -> None:
        contract.relation(document, "extra", "parent")["has_children"] = False

    believed = contract.write_snapshot(tmp_path, "postgres", childless, name="one.json")
    assert contract.draft(root, "postgres", "--from", believed, "--write").code == 0
    assert contract.check(root, believed).code == 0
    actual = contract.write_snapshot(tmp_path, "postgres")
    run = contract.check(root, actual, "--format", "json")
    assert contract.details(run.json["findings"]) == [
        ("source_null_unproven", "parent", "a"),
        ("source_key_unproven", "parent", None),
    ]


def test_a_duckdb_key_in_several_schemas_is_named_once(tmp_path: Path):
    # DuckDB finds a key without letter case, so REGION is the key region too.
    names = (
        "shape Names:\n    r_name: Text\n\n"
        'source names: Names = duckdb.arrow("region")\n'
        'source upper: Names = duckdb.arrow("REGION")\n'
    )
    root = contract.project(tmp_path, "duckdb", {"names.pietto": names})
    snapshot = contract.write_snapshot(tmp_path, "duckdb")
    assert contract.draft(root, "duckdb", "--from", snapshot, "--write").code == 0

    def schemas(document: dict) -> None:
        region = contract.relation(document, "main", "region")
        document["relations"] += [{**region, "namespace": n} for n in ("x", "y")]

    many = contract.write_snapshot(tmp_path, "duckdb", schemas, name="many.json")
    run = contract.check(root, many, "--format", "json")
    # Each entry over the key is reported; its relations are named on the first finding only.
    assert [(f["source"]["name"], f["note"]) for f in run.json["findings"]] == [
        (
            "region",
            "region names each of main.region, x.region, y.region; take the snapshot "
            "of one schema",
        ),
        (
            "names",
            "region names 3 relations, as its first finding lists; take the snapshot "
            "of one schema",
        ),
        (
            "upper",
            "REGION names 3 relations, as its first finding lists; take the snapshot "
            "of one schema",
        ),
    ]


def test_a_foreign_descendant_proves_no_not_null(tmp_path: Path):
    shapes = (
        'shape E:\n    id: Int\n\nsource events: E = postgres.table("extra.events")\n'
    )
    root = cli.project(tmp_path, {"main.pietto": shapes})

    def local(document: dict) -> None:
        contract.relation(document, "extra", "events")["has_foreign_descendants"] = (
            False
        )

    believed = contract.write_snapshot(tmp_path, "postgres", local, name="local.json")
    assert contract.draft(root, "postgres", "--from", believed, "--write").code == 0
    assert contract.check(root, believed).code == 0
    actual = contract.write_snapshot(tmp_path, "postgres")
    run = contract.check(root, actual, "--format", "json")
    assert contract.details(run.json["findings"]) == [
        ("source_null_unproven", "events", "id")
    ]


def test_a_relation_sqlite_file_does_not_read(tmp_path: Path):
    shapes = 'shape S:\n    id: Int\n\nsource loose: S = sqlite.table("loose")\n'
    root = cli.project(tmp_path, {"main.pietto": shapes})

    def strict(document: dict) -> None:
        contract.relation(document, "main", "loose")["strict"] = 1

    believed = contract.write_snapshot(tmp_path, "sqlite", strict, name="strict.json")
    assert contract.draft(root, "sqlite", "--from", believed, "--write").code == 0
    actual = contract.write_snapshot(tmp_path, "sqlite")
    run = contract.check(root, actual, "--format", "json")
    assert run.code == 1
    assert [(f["detail"], f["note"]) for f in run.json["findings"]] == [
        (
            "source_object_mismatch",
            "sqlite_file does not read main.loose: it is not a STRICT table",
        )
    ]
