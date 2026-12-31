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
    names = ["en_US.utf8", "en_US", "default"]
    columns["n_name"].update(collation="default", collation_names=names)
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


def _kind(dialect: str, *labels: str, **more: object):
    """The change of a snapshot that gives `region` an enum column `r_kind`."""

    def change(document: dict) -> None:
        pg = dialect == "postgres"
        region = contract.relation(document, "public" if pg else "tpch", "region")
        listed = ",".join(f"'{label}'" for label in labels)
        column = (
            {
                "type": "public.kind",
                "type_oid": 99999,
                "type_name": "kind",
                "type_namespace": "public",
                "type_type": "e",
                "enum_labels": list(labels),
            }
            if pg
            else {"type": f"enum({listed})", "data_type": "enum"}
        )
        named = {"name": "r_kind", "ordinal": len(region["columns"]) + 1}
        region["columns"].append(region["columns"][1] | column | more | named)

    return change


def _kind_project(tmp_path: Path, dialect: str, *labels: str) -> tuple[Path, str]:
    """A project whose `region` has the field `r_kind`, and its text without the `enum`."""
    root = contract.project(tmp_path, dialect)
    module = root / "main.pietto"
    text = module.read_text(encoding="utf-8")
    text = text.replace("    r_name: Text\n", "    r_name: Text\n    r_kind: Kind\n")
    module.write_text(f"enum Kind: {', '.join(labels)}\n\n{text}", encoding="utf-8")
    return root, text


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_the_labels_of_an_enum_are_compared_in_their_order(
    tmp_path: Path, dialect: str
):
    def kinds(*labels: str):
        return _kind(dialect, *labels)

    root, text = _kind_project(tmp_path, dialect, "near", "far")
    module = root / "main.pietto"
    snapshot = contract.write_snapshot(tmp_path, dialect, kinds("near", "far"))
    run = contract.draft(root, dialect, "--from", snapshot, "--write")
    assert run.code == 0, run.json
    assert contract.check(root, snapshot).code == 0

    turned = contract.write_snapshot(tmp_path, dialect, kinds("far", "near"), "b.json")
    (item,) = contract.check(root, turned, "--format", "json").json["findings"]
    assert (item["detail"], item["field"]) == ("source_enum_labels_mismatch", "r_kind")
    assert (
        item["note"]
        == "the contract has the labels near, far; the column has far, near"
    )
    # The module's enum is judged against the contract.
    module.write_text("enum Kind: near, far, off\n\n" + text, encoding="utf-8")
    (item,) = contract.check(root, snapshot, "--format", "json").json["findings"]
    assert (item["detail"], item["field"]) == ("enum_labels_mismatch", "r_kind")
    assert item["note"] == (
        "the contract entry has the labels near, far, the enum of the shape's field has near, "
        "far, off: write the enum in the order of the database"
    )

    # Of two long lists a note has the first label that differs.
    many = [f"k{n}" for n in range(5000)]
    long = contract.write_snapshot(tmp_path, dialect, kinds(*many), "c.json")
    other, _ = _kind_project(tmp_path / "many", dialect, *many)
    assert contract.draft(other, dialect, "--from", long, "--write").code == 0
    wider = contract.write_snapshot(tmp_path, dialect, kinds(*many, "more"), "d.json")
    (item,) = contract.check(other, wider, "--format", "json").json["findings"]
    assert item["note"] == (
        "the contract has the labels ... (5000 labels); the column has ... more ... "
        "(label 5001 of 5001)"
    )


def test_a_collation_that_merges_two_labels_of_an_enum_is_named(tmp_path: Path):
    """MySQL makes such a column where its SQL mode is not strict."""
    root, _ = _kind_project(tmp_path, "mysql", "near", "NEAR")
    good, bad = (
        contract.write_snapshot(
            tmp_path,
            "mysql",
            _kind("mysql", "near", "NEAR", collation=collation),
            f"{collation}.json",
        )
        for collation in ("utf8mb4_0900_as_cs", "utf8mb4_0900_ai_ci")
    )
    note = (
        "the collation of r_kind takes its labels near and NEAR for one: give the column one "
        "that tells them apart, such as utf8mb4_0900_as_cs"
    )
    (item,) = (
        i
        for i in contract.draft(root, "mysql", "--from", bad).json["review"]
        if i["field"] == "r_kind"
    )
    assert (item["detail"], item["note"]) == ("source_column_unrepresentable", note)
    assert contract.draft(root, "mysql", "--from", good, "--write").code == 0
    assert contract.check(root, good).code == 0
    (item,) = contract.check(root, bad, "--format", "json").json["findings"]
    assert (item["detail"], item["note"]) == (
        "source_column_type_mismatch",
        f"the contract stores my_enum; the column is enum('near','NEAR'); {note}",
    )


@pytest.mark.parametrize(
    ("collation", "one", "two", "pair"),
    [
        ("utf8mb4_hu_0900_as_cs", "Ccs", "CsCs", [1, 2]),
        ("utf8mb4_hu_0900_ai_ci", "csssz", "csszsz", [1, 2]),
        ("utf8mb4_lithuanian_ci", "cH", "chh", [1, 2]),
        ("utf8mb4_lithuanian_ci", "C", "cH", []),
    ],
)
def test_the_column_collation_decides_which_names_are_distinct(
    tmp_path: Path, collation: str, one: str, two: str, pair: list[int]
):
    root, _ = _kind_project(tmp_path, "mysql", one, two)
    binary = _kind("mysql", one, two, collation="utf8mb4_0900_bin")
    good = contract.write_snapshot(tmp_path, "mysql", binary, "binary.json")
    assert contract.draft(root, "mysql", "--from", good, "--write").code == 0

    def inspect(**proof: object) -> list:
        column = _kind("mysql", one, two, collation=collation, **proof)
        snapshot = contract.write_snapshot(tmp_path, "mysql", column)
        return contract.check(root, snapshot, "--format", "json").json["findings"]

    (unproved,) = inspect()
    assert unproved["detail"] == "source_column_type_mismatch"
    assert "snapshot-query" in unproved["note"]
    findings = inspect(enum_duplicate=pair)
    if pair:
        (item,) = findings
        assert item["detail"] == "source_column_type_mismatch"
        assert f"{one} and {two}" in item["note"]
    else:
        assert not findings


@pytest.mark.parametrize(
    "proof", [[0, 1], [2, 1], [1, 1], [1, 3], [1], ["1", 2], [True, 2], False]
)
def test_a_mysql_enum_duplicate_must_name_two_positions(tmp_path: Path, proof: object):
    root, _ = _kind_project(tmp_path, "mysql", "Ccs", "CsCs")
    column = _kind(
        "mysql", "Ccs", "CsCs", collation="utf8mb4_hu_0900_as_cs", enum_duplicate=proof
    )
    snapshot = contract.write_snapshot(tmp_path, "mysql", column)
    run = contract.draft(root, "mysql", "--from", snapshot)
    assert run.code == 2
    assert run.json["errors"][0]["kind"] == "snapshot_format_mismatch"


@pytest.mark.parametrize(
    ("collation", "labels", "proof"),
    [
        ("utf8mb4_hu_0900_as_cs", ("Ccs", "Ccs"), []),
        ("utf8mb4_0900_ai_ci", ("ok", "OK", "sad"), [1, 3]),
        ("utf8mb4_0900_bin", ("ok", "OK"), [1, 2]),
        ("utf8mb4_0900_ai_ci", ("ok", "OK", "Ok"), [2, 3]),
        ("utf8mb4_future_as_cs", ("ok", "OK"), []),
        (None, ("ok", "OK"), []),
    ],
)
def test_mysql_enum_evidence_must_fit_the_column(
    tmp_path: Path, collation: str | None, labels: tuple[str, ...], proof: list[int]
):
    root, _ = _kind_project(tmp_path, "mysql", "ok", "OK")
    column = _kind("mysql", *labels, collation=collation, enum_duplicate=proof)
    snapshot = contract.write_snapshot(tmp_path, "mysql", column)
    run = contract.draft(root, "mysql", "--from", snapshot)
    assert run.code == 2
    assert run.json["errors"][0]["kind"] == "snapshot_format_mismatch"


@pytest.mark.parametrize(
    ("labels", "width", "proof"),
    [
        (("x", "y", "z"), None, []),
        (("x", "y", "z"), 0, []),
        (("x", "y", "z"), 256, []),
        (("x", "x"), 0, [1, 2]),
        (("x", "x", "x"), 1, [1, 2]),
        (("x", "x", "x"), 1, [2, 3]),
        (("x", "x", "y", "y"), 1, [3, 4]),
        (("x", "y", "y", "x"), 1, [1, 3]),
        (("x", "y", "z", "y"), 1, [1, 2]),
    ],
)
def test_mysql_enum_evidence_must_fit_the_width_and_first_group(
    tmp_path: Path, labels: tuple[str, ...], width: int | None, proof: list[int]
):
    root, _ = _kind_project(tmp_path, "mysql", "x", "y", "z")
    good = contract.write_snapshot(tmp_path, "mysql", _kind("mysql", "x", "y", "z"))
    assert contract.draft(root, "mysql", "--from", good, "--write").code == 0
    column = _kind(
        "mysql",
        *labels,
        collation="utf8mb4_hu_0900_as_cs",
        max_characters=width,
        enum_duplicate=proof,
    )
    bad = contract.write_snapshot(tmp_path, "mysql", column, "bad.json")
    for run in (
        contract.draft(root, "mysql", "--from", bad),
        contract.check(root, bad, "--format", "json"),
    ):
        assert run.code == 2
        assert run.json["errors"][0]["kind"] == "snapshot_format_mismatch"


def test_mysql_enum_positions_include_all_occurrences_of_either_label(tmp_path: Path):
    root, _ = _kind_project(tmp_path, "mysql", "Ccs", "CsCs")

    def snapshot(end: int):
        column = _kind(
            "mysql",
            "Ccs",
            "CsCs",
            "CsCs",
            collation="utf8mb4_hu_0900_as_cs",
            enum_duplicate=[1, end],
        )
        return contract.write_snapshot(tmp_path, "mysql", column, f"{end}.json")

    full, short = snapshot(3), snapshot(2)
    run = contract.draft(root, "mysql", "--from", full)
    assert run.code == 0
    assert any("Ccs and CsCs" in item["note"] for item in run.json["review"])
    for first, second in ((full, short), (short, full)):
        run = contract.draft(root, "mysql", "--from", first, "--from", second)
        assert run.code == 2
        assert run.json["errors"][0]["kind"] == "snapshot_format_mismatch"


def test_a_missing_comparison_cannot_replace_a_known_collision(tmp_path: Path):
    root, _ = _kind_project(tmp_path, "mysql", "Ccs", "CsCs")
    a, b = (
        contract.write_snapshot(
            tmp_path,
            "mysql",
            _kind(
                "mysql",
                "Ccs",
                "CsCs",
                collation="utf8mb4_hu_0900_as_cs",
                enum_duplicate=pair,
            ),
            filename,
        )
        for pair, filename in ((None, "missing.json"), ([1, 2], "merged.json"))
    )
    for first, second in ((a, b), (b, a)):
        run = contract.draft(root, "mysql", "--from", first, "--from", second)
        assert run.code == 2
        assert run.json["errors"][0]["kind"] == "draft_input_mismatch"


def test_a_mysql_type_mismatch_does_not_quote_a_long_enum(tmp_path: Path):
    root, text = _kind_project(tmp_path, "mysql", "near", "far")
    good = contract.write_snapshot(tmp_path, "mysql", _kind("mysql", "near", "far"))
    assert contract.draft(root, "mysql", "--from", good, "--write").code == 0

    labels = [f"k{n}" for n in range(5000)]
    collision = _kind("mysql", *labels, "K0", collation="utf8mb4_0900_ai_ci")
    latin = _kind(
        "mysql", *labels, character_set="latin1", collation="latin1_swedish_ci"
    )
    for change, count in ((collision, 5001), (latin, 5000)):
        bad = contract.write_snapshot(tmp_path, "mysql", change)
        (item,) = contract.check(root, bad, "--format", "json").json["findings"]
        assert item["detail"] == "source_column_type_mismatch"
        note = item["note"]
        assert f"enum ({count} labels)" in note and len(note) < 300
        assert "k4999" not in note
        if change is collision:
            assert "k0 and K0" in note

    # A malformed type supplies no reliable label count.
    broken = _kind("mysql", type="enum('" + "k" * 5000, character_set="latin1")
    bad = contract.write_snapshot(tmp_path, "mysql", broken)
    (item,) = contract.check(root, bad, "--format", "json").json["findings"]
    assert item["detail"] == "source_column_type_mismatch"
    assert item["note"] == "the contract stores my_enum; the column is enum"

    # A draft can discover the same column under an incompatible field.
    module = root / "main.pietto"
    module.write_text(text.replace("r_kind: Kind", "r_kind: Text"), encoding="utf-8")
    for change in (latin, _kind("mysql", *labels)):
        snapshot = contract.write_snapshot(tmp_path, "mysql", change)
        review = contract.draft(
            root, "mysql", "--from", snapshot, "--replace", "region"
        )
        (note,) = (i["note"] for i in review.json["review"] if i["field"] == "r_kind")
        assert "enum (5000 labels)" in note and "k4999" not in note


@pytest.mark.parametrize("labels", [[], ["near", "near"], ["near", None]])
def test_a_snapshot_cannot_supply_an_invalid_enum_domain(tmp_path: Path, labels: list):
    root, _ = _kind_project(tmp_path, "postgres", "near", "far")

    def invalid(document: dict) -> None:
        _kind("postgres", "near", "far")(document)
        contract.relation(document, "public", "region")["columns"][-1][
            "enum_labels"
        ] = labels

    snapshot = contract.write_snapshot(tmp_path, "postgres", invalid)
    run = contract.draft(root, "postgres", "--from", snapshot)
    assert run.code == 2
    assert run.json["errors"][0]["kind"] == "snapshot_format_mismatch"


def test_a_snapshot_of_an_earlier_release_has_no_labels(tmp_path: Path):
    root, _ = _kind_project(tmp_path, "postgres", "near", "far")

    def older(document: dict) -> None:
        _kind("postgres", "near", "far")(document)
        for relation in document["relations"]:
            for column in relation["columns"]:
                column.pop("enum_labels", None)

    new = contract.write_snapshot(
        tmp_path, "postgres", _kind("postgres", "near", "far")
    )
    old = contract.write_snapshot(tmp_path, "postgres", older, "old.json")
    way = "take a new one with `pietto contract snapshot-query`"
    review = contract.draft(root, "postgres", "--from", old).json["review"]
    assert [way in i["note"] for i in review if i["field"] == "r_kind"] == [True]
    assert contract.draft(root, "postgres", "--from", new, "--write").code == 0
    (item,) = contract.check(root, old, "--format", "json").json["findings"]
    assert item["detail"] == "source_column_type_mismatch" and way in item["note"]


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


TYPES = {
    "postgres": ("Int | None", "contract_nullability_mismatch"),
    "mysql": ("Bool", "contract_storage_mismatch"),
    "duckdb": ("Decimal(10, 0)", "contract_storage_mismatch"),
    "sqlite": ("Bool", "contract_storage_mismatch"),
}


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_a_changed_shape_is_reported_as_emit_sql_refuses_it(
    tmp_path: Path, dialect: str
):
    # The entry still reads and the snapshot still shows it, but the shape's field has another
    # type or can be None: the words, sources and fields are those of the blockers.
    root, snapshot = drafted(tmp_path, dialect)
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8")
    key, (kind, word) = "    r_regionkey: Int\n", TYPES[dialect]
    main.write_text(
        text.replace(key, f"    r_regionkey: {kind}\n")
        .replace("    r_name: Text\n", "    r_name: Text | None\n", 1)
        .replace("    region_key = unique(r_regionkey)\n", ""),
        encoding="utf-8",
    )
    run = contract.check(root, snapshot, "--format", "json")
    assert (run.code, run.json["errors"]) == (1, [])
    assert contract.details(run.json["findings"]) == [
        (word, "region", "r_regionkey"),
        ("contract_nullability_mismatch", "region", "r_name"),
    ]
    options = ("--all", "--dialect", dialect, "--emission-contract", "contract.json")
    emitted = cli.run("emit-sql", "--project", root, *options, "--format", "json")
    [item] = emitted.json["items"]
    blockers = {b["subject"]["detail"] for b in item["document"]["blockers"]}
    assert blockers >= {word}, blockers
    draft = ("--from", snapshot, "--replace", "region", "--write")
    if word == "contract_nullability_mismatch" or dialect == "sqlite":
        assert contract.draft(root, dialect, *draft).code == 0
        assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_a_field_that_fits_in_neither_way_gets_the_words_of_emit_sql(
    tmp_path: Path, dialect: str
):
    root, snapshot = drafted(tmp_path, dialect)
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8")
    changed = text.replace("r_comment: Text\n", "r_comment: Int | None\n", 1)
    main.write_text(changed, encoding="utf-8")
    run = contract.check(root, snapshot, "--format", "json")
    found = [f for f in run.json["findings"] if f["detail"].startswith("contract_")]
    words = ["contract_nullability_mismatch", "contract_storage_mismatch"]
    # PostgreSQL and MySQL SQL stops at the first of them.
    expected = words[:1] if dialect in {"postgres", "mysql"} else words
    assert contract.details(found) == [(w, "region", "r_comment") for w in expected]
    options = ("--all", "--dialect", dialect, "--emission-contract", "contract.json")
    emitted = cli.run("emit-sql", "--project", root, *options, "--format", "json")
    [item] = emitted.json["items"]
    blockers = [b["subject"]["detail"] for b in item["document"]["blockers"]]
    assert blockers == expected


@pytest.mark.parametrize("dialect", ["duckdb", "sqlite"])
def test_an_entry_of_another_relation_than_the_connectors(tmp_path: Path, dialect: str):
    root, snapshot = drafted(tmp_path, dialect)
    path = root / "contract.json"
    written = json.loads(path.read_text(encoding="utf-8"))
    written["sources"][0]["relation"]["name"] = "nation"
    path.write_text(json.dumps(written), encoding="utf-8")
    run = contract.check(root, snapshot, "--format", "json")
    first = run.json["findings"][0]
    assert (run.code, first["detail"], first["source"]["name"]) == (
        1,
        "contract_relation_mismatch",
        "region",
    )
    space = {"duckdb": "arrow", "sqlite": "main"}[dialect]
    assert first["relation"] == {"namespace": space, "name": "nation"}
    assert first["note"] == (
        f"the source reads {space}.region; the contract entry names {space}.nation"
    )


@pytest.mark.parametrize(
    ("dialect", "key", "value", "found"),
    [
        ("postgres", "version_num", 170011, "PostgreSQL 17.11"),
        ("mysql", "version", "8.0.44", "MySQL 8.0.44"),
        # Pietto's own library reads the file, whatever wrote the snapshot.
        ("duckdb", "version", "v1.4.0", None),
        ("sqlite", "version", "3.46.1", None),
    ],
)
def test_a_snapshot_of_another_server_release_is_named(
    tmp_path: Path, dialect: str, key: str, value: object, found: str | None
):
    """Both commands say it once, and the draft still writes the release that the routes take."""

    def change(document: dict) -> None:
        document["server"][key] = value

    root = contract.project(tmp_path, dialect)
    other = contract.write_snapshot(tmp_path, dialect, change)
    drafted = contract.draft(root, dialect, "--from", other, "--write")
    checked = contract.check(root, other, "--format", "json")
    assert (drafted.code, checked.code) == (0, 0 if found is None else 1)
    for items in (drafted.json["review"], checked.json["findings"]):
        named = [i for i in items if i["detail"] == "server_version_mismatch"]
        assert [i["note"].split("; ")[0] for i in named] == (
            [f"the snapshot is of {found}"] if found else []
        )
    assert len(checked.json["findings"]) == (found is not None)
    own = contract.draft(
        contract.project(tmp_path / "own", dialect),
        dialect,
        "--from",
        contract.write_snapshot(tmp_path, dialect, name="own.json"),
    )
    assert drafted.json["contract"]["target"] == own.json["contract"]["target"]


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
    [
        ("postgres", "18.6", "18.7"),
        ("mysql", "8.4.12", "8.4.13"),
        ("sqlite", "3.53.1", "3.53.2"),
    ],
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


@pytest.mark.parametrize("data_type", ["tinyblob", "mediumblob", "longblob"])
def test_my_blob_describes_each_blob_type(tmp_path: Path, data_type: str):
    """`mysql_rows` reads a BLOB alone, but the SQL holds for another client with the other three."""
    shapes = (
        "shape E:\n    id: Int\n    bl: Bytes | None\n\n"
        'source edge: E = mysql.table("extra.edge")\n'
    )
    root = cli.project(tmp_path, {"main.pietto": shapes})

    def other(document: dict) -> None:
        columns = contract.relation(document, "extra", "edge")["columns"]
        next(c for c in columns if c["name"] == "bl").update(
            type=data_type, data_type=data_type
        )

    blob = contract.write_snapshot(tmp_path, "mysql", name="blob.json")
    assert contract.draft(root, "mysql", "--from", blob, "--write").code == 0
    assert contract.check(root, blob).code == 0
    changed = contract.write_snapshot(tmp_path, "mysql", other)
    assert contract.check(root, changed).code == 0
    run = contract.draft(root, "mysql", "--from", changed, "--replace", "edge")
    (entry,) = run.json["contract"]["sources"]
    assert [field["name"] for field in entry["fields"]] == ["id", "bl"]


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
    shapes = 'shape S:\n    id: Int\n\nsource expr: S = sqlite.table("expr")\n'
    root = cli.project(tmp_path, {"main.pietto": shapes})

    def plain(document: dict) -> None:
        contract.relation(document, "main", "expr")["indexes"] = []

    believed = contract.write_snapshot(tmp_path, "sqlite", plain, name="plain.json")
    assert contract.draft(root, "sqlite", "--from", believed, "--write").code == 0
    actual = contract.write_snapshot(tmp_path, "sqlite")
    run = contract.check(root, actual, "--format", "json")
    assert run.code == 1
    assert [(f["detail"], f["note"]) for f in run.json["findings"]] == [
        (
            "source_object_mismatch",
            "sqlite_file does not read main.expr: its index expr_n has an expression key",
        )
    ]


def test_a_column_without_a_type_is_named_so(tmp_path: Path):
    root, _ = drafted(tmp_path, "sqlite")

    def untyped(document: dict) -> None:
        columns = contract.relation(document, "main", "region")["columns"]
        next(c for c in columns if c["name"] == "r_comment")["type"] = ""

    changed = contract.write_snapshot(tmp_path, "sqlite", untyped, name="untyped.json")
    run = contract.check(root, changed, "--format", "json")
    assert [(f["detail"], f["column"], f["note"]) for f in run.json["findings"]] == [
        (
            "source_column_type_mismatch",
            "r_comment",
            "the contract stores sqlite_text; the column has no declared type",
        )
    ]


@pytest.mark.parametrize(
    ("kind", "domain"),
    [
        ("Json", {"kind": "json"}),
        ("Decimal(20, 2)", {"kind": "decimal", "precision": 20, "scale": 2}),
    ],
)
@pytest.mark.parametrize("nullable", [False, True])
def test_sqlite_compares_only_the_nullable_of_a_field_that_no_query_can_read(
    tmp_path: Path, kind: str, domain: dict, nullable: bool
):
    root, snapshot = drafted(tmp_path, "sqlite")
    main, stated = root / "main.pietto", root / "contract.json"
    typed = kind + (" | None" if nullable else "")
    text = main.read_text(encoding="utf-8").replace(
        "    r_comment: Text\n", f"    r_comment: {typed}\n"
    )
    text += "\nquery result:\n    from region\n    select r_name\n"
    main.write_text(text, encoding="utf-8")
    document = json.loads(stated.read_text(encoding="utf-8"))
    fields = [f for entry in document["sources"] for f in entry["fields"]]
    [comment] = [f for f in fields if f["name"] == "r_comment"]
    comment["representation"]["domain"] = domain
    stated.write_text(json.dumps(document), encoding="utf-8")

    word = ["contract_nullability_mismatch"] if nullable else []
    found = contract.check(root, snapshot, "--format", "json").json["findings"]
    assert [f["detail"] for f in found] == word, found
    options = ("--module", "main.pietto", "--kind", "query", "--name", "result")
    options += ("--dialect", "sqlite", "--emission-contract", "contract.json")
    emitted = cli.run("emit-sql", "--project", root, *options, "--format", "json").json
    assert [b["subject"]["detail"] for b in emitted.get("blockers", ())] == word, (
        emitted
    )
