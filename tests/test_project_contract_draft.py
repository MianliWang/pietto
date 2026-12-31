"""`pietto contract draft` writes the contract entries a snapshot proves and reviews the rest."""

import json
import os
from pathlib import Path
import re
import shlex
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_project_contract as contract

RELEASES = {
    "postgres": "18.7",
    "mysql": "8.4.13",
    "duckdb": "2.0.1",
    "sqlite": "3.53.2",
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


def emitted(
    root: Path, dialect: str, file: str = "contract.json", module: str = "main.pietto"
) -> dict:
    """The document of `emit-sql` for the query `regions` of `module` with contract `file`."""
    return cli.run(
        "emit-sql",
        *("--project", root, "--module", module, "--kind", "query", "--name"),
        *("regions", "--dialect", dialect, "--emission-contract", file),
        *("--format", "json"),
    ).json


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

    assert emitted(root, dialect)["status"] == "VERIFIED"

    # A drafted Text domain is the widest that the column holds, so nothing tests it; a SQLite text
    # can hold a NUL, which no domain has.
    checked = cli.run(
        "emit-sql",
        *("--project", root, "--all", "--kind", "check", "--dialect", dialect),
        *("--emission-contract", "contract.json", "--format", "json"),
    )
    assert checked.json["status"] == "VERIFIED"
    names = [item["owner"]["name"] for item in checked.json["items"]]
    domains = [name for name in names if name.endswith(".domain")]
    assert bool(domains) == (dialect == "sqlite"), domains


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_an_entry_unlike_its_shape_has_one_blocker_and_is_drafted_again(
    tmp_path: Path, dialect: str
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    assert contract.draft(root, dialect, "--from", snapshot, "--write").code == 0
    written = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    key, name, _ = written["sources"][0]["fields"]
    for representation, word in (
        ({**key["representation"], "nullable": True}, "contract_nullability_mismatch"),
        (name["representation"], "contract_storage_mismatch"),
    ):
        key["representation"] = representation
        (root / "contract.json").write_text(json.dumps(written), encoding="utf-8")
        [blocker] = emitted(root, dialect)["blockers"]
        assert blocker["subject"]["detail"] == word
        # The field of the shape that the entry does not fit.
        assert blocker["location"]["line"] == 2
        assert "`pietto contract draft --replace NAME`" in blocker["suggestion"]
        again = ("--from", snapshot, "--replace", "region", "--write")
        assert contract.draft(root, dialect, *again).code == 0
        assert emitted(root, dialect)["status"] == "VERIFIED"


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_the_refusal_of_a_missing_contract_names_the_commands_that_write_it(
    tmp_path: Path, dialect: str
):
    snapshot = contract.write_snapshot(tmp_path, dialect)
    other = "duckdb" if dialect == "postgres" else "postgres"

    def follow(root: Path, message: str) -> None:
        """Run the draft that `message` names on the snapshot, and emit with what it writes."""
        query, draft = (
            re.search(r"`(pietto contract snapshot-query [^`]*)`", message),
            (re.search(r"`pietto (contract draft [^`]*)`", message)),
        )
        assert query is not None and draft is not None, message
        named = {"ROOT": root, "catalog.json": snapshot}
        words = [named.get(word, word) for word in shlex.split(draft[1])]
        printed = shlex.split(query[1])[1:]
        assert cli.run(*(named.get(word, word) for word in printed)).code == 0
        assert cli.run(*words).code == 0
        file = str(words[words.index("--emission-contract") + 1])
        assert emitted(root, dialect, file)["status"] == "VERIFIED"

    root = contract.project(tmp_path / "option", dialect)
    run = cli.run(
        *("emit-sql", "--project", root, "--module", "main.pietto", "--kind", "query"),
        *("--name", "regions", "--dialect", dialect, "--format", "json"),
    )
    [error] = run.json["cli_errors"]
    assert (run.code, error["kind"]) == (2, "usage")
    follow(root, error["message"])

    # The command makes the directories of the file, and quotes its name for a shell.
    for number, file in enumerate(
        ("contract.json", "contracts/live/first.json", "the owner's contract.json")
    ):
        root = contract.project(tmp_path / f"file-{number}", dialect)
        [error] = emitted(root, dialect, file)["cli_errors"]
        assert error["kind"] == "emission_contract_read"
        assert error["message"].startswith(f"The project has no file {file}. ")
        follow(root, error["message"])
        assert (root / file).is_file()

    # The contract of another target has other storages, all of them wrong here: one answer.
    root = contract.project(tmp_path / "other", dialect)
    foreign = {"contract_version": 1, "target": {"family": other, "release": "1"}}
    (root / "contract.json").write_text(json.dumps(foreign), encoding="utf-8")
    [error] = emitted(root, dialect)["cli_errors"]
    assert error["kind"] == "emission_contract_schema"
    assert error["message"].startswith(
        f"Emission contract contract.json is for {other}, not for {dialect}: "
        f"`pietto emit-sql --dialect {other}` takes it. For {dialect}, `pietto contract draft "
    )
    export = (
        "export-dbt",
        "--project",
        root,
        "--prefix",
        "p",
        "--output",
        tmp_path / "dbt",
    )
    refused = cli.run(*export, "--emission-contract", "contract.json")
    assert refused.code == 2
    # The exports read PostgreSQL contracts alone, and say the same of another one.
    assert (error["message"] in refused.err.decode()) == (dialect == "postgres")
    follow(root, error["message"])
    if dialect == "postgres":
        assert cli.run(*export, "--emission-contract", "FILE").code == 0


def test_each_command_that_reads_a_contract_names_the_draft_where_it_is_missing(
    tmp_path: Path,
):
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    root = contract.project(tmp_path / "p", "postgres")
    selection = ("--module", "main.pietto", "--kind", "query", "--name", "regions")
    commands = {
        "export-dbt": ("--project", root, "--prefix", "p", "--output", tmp_path / "d"),
        "export-cube": ("--project", root),
        "capabilities": ("--project", root, *selection, "--dialect", "postgres"),
        "contract check": ("--project", root, "--against", snapshot),
    }
    for command, options in commands.items():
        run = cli.run(*command.split(), *options)
        message = run.err.decode().split(" error: ", 1)[1]
        dialect = "DIALECT" if command == "contract check" else "postgres"
        assert (run.code, message) == (
            2,
            "the following arguments are required: --emission-contract; `pietto contract "
            f"draft --project ROOT --dialect {dialect} --from catalog.json "
            "--emission-contract contract.json --write` writes one from catalog.json, the "
            f"result of the query that `pietto contract snapshot-query --dialect {dialect}` "
            "prints\n",
        )
    # The draft itself names the file to write, not how to get one.
    run = cli.run("contract", "draft", "--project", root, "--dialect", "postgres")
    assert (run.code, b"snapshot-query" in run.err) == (2, False)
    assert contract.draft(root, "postgres", "--from", snapshot, "--write").code == 0
    for command, options in commands.items():
        with_it = ("--emission-contract", "contract.json")
        assert cli.run(*command.split(), *options, *with_it).code == 0, command


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_the_draft_writes_the_first_module_of_a_project(tmp_path: Path, dialect: str):
    root = cli.project(tmp_path, {})

    def region_only(document: dict) -> None:
        document["relations"] = [
            r for r in document["relations"] if r["name"] == "region"
        ]

    snapshot = contract.write_snapshot(tmp_path, dialect, region_only)
    without = contract.draft(root, dialect, "--from", snapshot)
    assert (without.code, without.json["errors"][0]["kind"]) == (2, "project_glob")
    assert (
        " --module PATH writes the project's first file"
        in (without.json["errors"][0]["message"])
    )
    module = ("--from", snapshot, "--module", "tables.pietto", "--write")
    # A contract is there and the files of its sources are gone: the draft writes a new one.
    (root / "contract.json").write_text("{}", encoding="utf-8")
    for options in (("--from", snapshot), module):
        [error] = contract.draft(root, dialect, *options).json["errors"]
        assert error["kind"] == "project_glob"
        assert error["message"].endswith(
            ", beside a new contract: name a file that does not exist with "
            "--emission-contract."
        )
    # The later option is the one that counts.
    run = contract.draft(root, dialect, *module, "--emission-contract", "new.json")
    assert (run.code, run.json["written"]) == (0, ["tables.pietto", "new.json"])
    for file in ("contract.json", "tables.pietto"):
        (root / file).unlink()
    run = contract.draft(root, dialect, *module)
    assert (run.code, run.json["errors"]) == (0, [])
    assert run.json["written"] == ["tables.pietto", "contract.json"]
    (root / "main.pietto").write_text(
        'from "tables.pietto" import source region\n\n'
        "query regions:\n    from region\n    select r_regionkey, r_name\n",
        encoding="utf-8",
    )
    assert emitted(root, dialect)["status"] == "VERIFIED"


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
        ("source_null_unproven", "edge", "d"),
        ("source_column_type_mismatch", "edge", "i4"),
        ("source_null_unproven", "edge", "nv"),
        ("source_column_missing", "edge", "gone"),
        # The digits of the field are a promise where the column has more than a Decimal.
        ("source_domain_unproven", "edge", "wide"),
        ("source_column_missing", "edge", "lost"),
    ]:
        assert item in reviewed
    keys = [
        i["note"] for i in run.json["review"] if i["detail"] == "source_key_unproven"
    ]
    assert keys == ["no valid key of the catalog proves edge_k"]
    fields = run.json["contract"]["sources"][0]["fields"]
    assert [f["name"] for f in fields] == [
        *("id", "t", "d", "v", "nv", "k", "ts", "ts6", "wide")
    ]
    assert fields[-1]["representation"]["storage"] == {
        "kind": "pg_numeric",
        "precision": None,
        "scale": None,
    }
    for field in fields[-3:-1]:  # A `timestamp` without a count holds 6 places.
        assert field["representation"]["storage"] == {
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
    assert contract.check(root, snapshot, "--format", "json").json["findings"] == []


def named(collation: str, *names: str, namespace: str = "pg_catalog"):
    """The measured PostgreSQL snapshot where `extra.edge.d` has this collation, which these
    names of `pg_catalog` prove."""

    def change(document):
        columns = contract.relation(document, "extra", "edge")["columns"]
        next(column for column in columns if column["name"] == "d").update(
            collation=collation,
            collation_namespace=namespace,
            collation_names=list(names),
        )

    return change


@pytest.mark.parametrize(
    "dialect, column, change, declared, note",
    [
        ("postgres", "d", None, "en_US.utf8", None),
        ("postgres", "p", None, "POSIX", None),
        ("postgres", "d", named("default", "C", "POSIX", "default"), "C", None),
        # A catalog without the locale of its database, as on musl, and an ICU rule of its own.
        ("postgres", "d", named("default", "default"), "default", None),
        ("postgres", "d", named("en_US", "en_US"), "en_US", None),
        (
            "postgres",
            "d",
            named("folded", namespace="extra"),
            "C",
            'the column\'s collation is "extra"."folded"; the contract declares C',
        ),
        (
            "postgres",
            "d",
            named("loose"),
            "C",
            "the column's collation is loose; the contract declares C",
        ),
        ("mysql", "c", None, "utf8mb4_0900_ai_ci", None),
    ],
)
def test_a_text_column_is_drafted_with_its_own_collation(
    tmp_path: Path, dialect: str, column: str, change, declared: str, note: str | None
):
    text = (
        f"shape Edge:\n    {column}: Text | None\n\n"
        f'source edge: Edge = {dialect}.table("extra.edge")\n'
    )
    root = cli.project(tmp_path, {"main.pietto": text})
    snapshot = contract.write_snapshot(tmp_path, dialect, change)
    run = contract.draft(root, dialect, "--from", snapshot, "--write")
    (field,) = run.json["contract"]["sources"][0]["fields"]
    assert field["representation"]["domain"]["collation"] == declared
    reviewed = [
        i["note"]
        for i in run.json["review"]
        if i["detail"] == "source_collation_mismatch"
    ]
    assert reviewed == ([] if note is None else [note])
    findings = contract.check(root, snapshot, "--format", "json").json["findings"]
    assert [i["note"] for i in findings] == reviewed


def test_a_check_takes_each_name_that_proves_a_collation(tmp_path: Path):
    text = (
        "shape Edge:\n    d: Text | None\n\n"
        'source edge: Edge = postgres.table("extra.edge")\n'
    )
    default = named("default", "en_US.utf8", "en_US", "default")

    def findings(declared: str, change) -> list[str]:
        directory = tmp_path / declared
        directory.mkdir(exist_ok=True)
        root = cli.project(directory, {"main.pietto": text})
        first = named("default", declared)
        drafted = contract.write_snapshot(
            directory, "postgres", first, name="first.json"
        )
        contract.draft(root, "postgres", "--from", drafted, "--write")
        snapshot = contract.write_snapshot(directory, "postgres", change)
        run = contract.check(root, snapshot, "--format", "json")
        return [item["note"] for item in run.json["findings"]]

    for declared in ("en_US.utf8", "en_US", "default"):
        assert findings(declared, default) == []
    # Two names of one rule are two collations to PostgreSQL, which refuses to compare them.
    assert findings("en_US.utf8", named("en_US", "en_US")) == [
        "the column's collation is en_US; the contract declares en_US.utf8"
    ]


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


@pytest.mark.parametrize(("sources", "fits"), [(700, True), (1500, False)])
def test_a_large_contract_is_written_only_as_a_file_that_reads(
    tmp_path: Path, sources: int, fits: bool
):
    # Indented, both exceed the 1 MiB that a contract may have; on one line the first fits.
    root = contract.project(tmp_path, "postgres")
    with (root / "main.pietto").open("a", encoding="utf-8") as main:
        for number in range(sources):
            main.write(f'\nsource r{number}: Region = postgres.table("region")\n')
    snapshot = contract.write_snapshot(root, "postgres")
    run = contract.draft(root, "postgres", "--from", snapshot, "--write")
    written = root / "contract.json"
    if fits:
        assert (run.code, run.json["written"]) == (0, ["contract.json"])
        assert len(json.dumps(run.json["contract"], indent=2)) > 2**20
        assert written.stat().st_size <= 2**20
        assert contract.check(root, snapshot).code == 0
    else:
        assert (run.code, run.json["written"], written.exists()) == (2, [], False)
        [error] = run.json["errors"]
        assert (error["kind"], error["path"]) == ("output_write", "contract.json")
        assert "a contract has at most 1048576" in error["message"]


def test_no_directory_is_made_outside_the_project(tmp_path: Path):
    """A link on the way of a missing directory can leave the project root."""
    outside = tmp_path / "outside"
    outside.mkdir()
    root = contract.project(tmp_path / "p", "postgres")
    os.symlink(outside, root / "link", target_is_directory=True)
    os.symlink(tmp_path / "gone", root / "dangling")
    for file, said in (
        ("link/a/b.json", "The file's directory is outside the project root."),
        ("dangling/a/b.json", "The file's directory does not exist."),
        ("main.pietto/a/b.json", "The file's directory could not be created."),
    ):
        run = contract.draft(
            root,
            "postgres",
            *("--from", contract.write_snapshot(tmp_path, "postgres"), "--write"),
            *("--emission-contract", file),
        )
        [error] = run.json["errors"]
        assert (run.code, error["kind"], error["message"]) == (2, "output_write", said)
    assert not any(outside.iterdir()) and not (tmp_path / "gone").exists()


@pytest.mark.skipif(os.name == "nt", reason="Windows replaces a file without a lock")
def test_a_draft_does_not_replace_a_locked_contract(tmp_path: Path):
    """The lock can be its caller's own, as in `flock contract.json pietto contract draft --write`,
    so the draft does not wait for it."""
    import fcntl

    root = contract.project(tmp_path, "postgres")
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    assert contract.draft(root, "postgres", "--from", snapshot, "--write").code == 0
    written = root / "contract.json"
    before = written.read_bytes()
    more = ("--from", snapshot, "--module", "tpch.pietto", "--write")
    with written.open() as held:
        fcntl.flock(held, fcntl.LOCK_SH)
        run = contract.draft(root, "postgres", *more)
    (error,) = run.json["errors"]
    assert (run.code, error["kind"], error["message"]) == (
        2,
        "output_write",
        "another program holds a lock on the emission contract; "
        "the emission contract was not changed",
    )
    assert written.read_bytes() == before and not (root / "tpch.pietto").exists()
    assert contract.draft(root, "postgres", *more).code == 0


def test_a_kept_duckdb_entry_reserves_its_arrow_key_even_with_a_wrong_namespace(
    tmp_path: Path,
):
    root = contract.project(tmp_path, "duckdb")
    snapshot = contract.write_snapshot(tmp_path, "duckdb")
    options = ("--from", snapshot)
    document = contract.draft(root, "duckdb", *options).json["contract"]
    region = document["sources"][0]
    region["relation"]["namespace"] = "main"
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    assert contract.check(root, snapshot).code == 1
    run = contract.draft(root, "duckdb", *options, "--module", "more.pietto")
    assert run.code == 0, run.text
    entries = run.json["contract"]["sources"]
    assert [e for e in entries if e["relation"]["name"] == "region"] == [region]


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


def test_columns_with_the_name_of_a_keyword_are_fields(tmp_path: Path):
    """The names of the grammar's fields: `type` and `order` are as common as `id`."""
    names = ["type", "source", "order", "from", "exists", "window"]
    whole = tmp_path / "words.sql"
    for word in names:
        whole.write_text(
            f'CREATE TABLE app.words (id bigint NOT NULL, "{word}" text, UNIQUE ("{word}"));\n',
            encoding="utf-8",
        )
        root = contract.project(tmp_path / word, "postgres", {})
        run = contract.draft(
            root, "postgres", "--from", whole, "--module", "all.pietto"
        )
        # `exists` and `window` begin an expression.
        field = f"{word}_" if word in ("exists", "window") else word
        assert run.code == 0, run.text
        source = run.json["module"]["source"]
        assert f"    {field}: Text | None\n" in source
        assert f" = unique({field})\n" in source


def test_a_connector_that_names_two_relations_is_refused(tmp_path: Path):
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

    # The entry of a source says which of the two it is, and the other one can be drafted.
    once = contract.write_snapshot(tmp_path, "postgres", public_only, "once.json")
    assert contract.draft(root, "postgres", "--from", once, "--write").code == 0

    def both(document: dict) -> None:
        public_only(document)
        twice(document)

    snapshot = contract.write_snapshot(tmp_path, "postgres", both, "both.json")
    (tmp_path / "old.sql").write_text("SELECT r_name FROM extra.region")
    options = ("--module", "old.pietto", "--queries", tmp_path / "old.sql")
    other = contract.draft(root, "postgres", "--from", snapshot, *options)
    assert other.code == 0, other.text
    assert 'postgres.table("extra.region")' in other.json["module"]["source"]
    again = contract.draft(root, "postgres", "--from", snapshot, "--replace", "region")
    assert again.code == 0, again.text
    assert again.json["contract"]["sources"][0]["relation"] == RELATIONS["postgres"]
    (root / "contract.json").unlink()


BARE = {"main.pietto": "shape Z:\n    z: Int\n"}


def _table(name: str, *columns: str, namespace: str = "public"):
    """A change of the PostgreSQL snapshot: `nation` alone, called `name`, with `bigint` columns
    of these names and a primary key of the first."""

    def change(document: dict) -> None:
        nation = contract.relation(document, "public", "nation")
        column = nation["columns"][0]
        nation.update(name=name, namespace=namespace)
        nation["columns"] = [
            {**column, "ordinal": n, "name": name} for n, name in enumerate(columns, 1)
        ]
        key = next(c for c in nation["constraints"] if c["type"] == "p")
        nation["constraints"] = [{**key, "columns": [columns[0]]}]
        document["relations"] = [nation]

    return change


def _mapped(run: cli.Run) -> list[tuple[str | None, str]]:
    return [
        (item["column"], item["note"])
        for item in run.json["review"]
        if item["detail"] == "source_name_mapped"
    ]


def _dotted_tables(document: dict) -> None:
    _table("c", "id", namespace="a.b")(document)
    [table] = document["relations"]
    document["relations"].append({**table, "namespace": "a", "name": "b.c"})


def _replacement_conflict(run: cli.Run, *relations: str) -> None:
    assert (run.code, run.json["contract"], run.json["written"]) == (2, None, [])
    [error] = run.json["errors"]
    assert error["kind"] == "draft_relation_conflict"
    for relation in relations:
        assert relation in error["message"]


@pytest.mark.parametrize(
    ("dialect", "fold"), [("postgres", None), ("mysql", 0), ("mysql", 1), ("mysql", 2)]
)
def test_replacing_a_bare_name_requires_its_original_schema(
    tmp_path: Path, dialect: str, fold: int | None
):
    name = 'Region "Q"'
    source = f"source region: Region = {dialect}.table({json.dumps(name)})\n"
    root = cli.project(tmp_path, {"main.pietto": contract.SHAPES + "\n" + source})
    schema = RELATIONS[dialect]["namespace"]

    def catalog(namespace: str, table: str) -> Path:
        def change(document: dict) -> None:
            if fold is not None:
                document["server"]["lower_case_table_names"] = fold
            region = contract.relation(document, schema, "region")
            region.update(namespace=namespace, name=table)
            document["relations"] = [region]

        return contract.write_snapshot(tmp_path, dialect, change)

    snapshot = catalog(schema, name)
    made = contract.draft(root, dialect, "--from", snapshot, "--write")
    assert made.code == 0, made.text
    path = root / "contract.json"
    before = path.read_bytes()
    again = ("--from", snapshot, "--replace", "region")

    # With folding both parts still identify the original table. Otherwise no table matches.
    catalog(schema.upper(), name.lower())
    run = contract.draft(root, dialect, *again)
    assert run.code == 0, run.text
    if fold:
        [entry] = run.json["contract"]["sources"]
        assert entry["relation"] == {"namespace": schema.upper(), "name": name.lower()}
    else:
        assert run.json["contract"]["sources"] == []
        assert ("source_relation_missing", "region", None) in contract.details(
            run.json["review"]
        )

    other = "extra" if fold else schema.upper()
    table = name.lower() if fold else name
    catalog(other, table)
    for _ in range(2):
        run = contract.draft(root, dialect, *again, "--write")
        _replacement_conflict(run, f"{schema}.{name}", f"{other}.{table}")
        assert path.read_bytes() == before

    document = made.json["contract"]
    document["sources"].clear()
    path.write_text(json.dumps(document), encoding="utf-8")
    run = contract.draft(root, dialect, *again, "--write")
    assert run.code == 0, run.text
    [entry] = json.loads(path.read_bytes())["sources"]
    assert entry["relation"] == {"namespace": other, "name": table}


@pytest.mark.parametrize(
    ("connector", "namespace", "fold"),
    [
        ("Region", "archive", 1),
        ("TPCH.Region", "TPCH", 2),
        ("TPCH.region", "TPCH", 1),
        ("tpch.Region", "tpch", 2),
    ],
)
def test_mysql_replacement_keeps_the_table_across_case_settings(
    tmp_path: Path, connector: str, namespace: str, fold: int
):
    source = (
        "shape Region:\n    r_regionkey: Int\n\n"
        f'source region: Region = mysql.table("{connector}")\n\n'
        "query regions:\n    from region\n    select r_regionkey\n"
    )
    root = cli.project(tmp_path, {"main.pietto": source})
    name = connector.split(".")[-1]
    rival = {"namespace": namespace, "name": name}

    def folded(document: dict) -> None:
        document["server"]["lower_case_table_names"] = fold

    snapshot = contract.write_snapshot(tmp_path, "mysql", folded)
    made = contract.draft(root, "mysql", "--from", snapshot, "--write")
    assert made.code == 0, made.text
    path = root / "contract.json"
    saved = path.read_bytes()
    before = emitted(root, "mysql")
    assert before["status"] == "VERIFIED" and "FROM `tpch`.`region`" in before["sql"]
    again = ("--replace", "region", "--write")

    # The exact lookup still finds nothing when only the original spelling remains.
    contract.write_snapshot(tmp_path, "mysql")
    missing = contract.draft(root, "mysql", "--from", snapshot, "--replace", "region")
    assert missing.code == 0 and missing.json["contract"]["sources"] == []
    assert ("source_relation_missing", "region", None) in contract.details(
        missing.json["review"]
    )

    def moved(document: dict) -> None:
        contract.relation(document, "tpch", "region").update(rival)

    contract.write_snapshot(tmp_path, "mysql", moved)
    dump = tmp_path / "moved.sql"
    dump.write_text(
        f"USE {namespace};\nCREATE TABLE {name} (r_regionkey BIGINT NOT NULL);\n",
        encoding="utf-8",
    )
    for catalog in (snapshot, dump):
        run = contract.draft(root, "mysql", "--from", catalog, *again)
        _replacement_conflict(run, "tpch.region", f"{namespace}.{name}")
        assert path.read_bytes() == saved
    assert emitted(root, "mysql")["sql"] == before["sql"]

    if "." in connector:
        document = made.json["contract"]
        document["sources"][0]["relation"] = rival
        path.write_text(json.dumps(document), encoding="utf-8")
    else:
        (root / "main.pietto").write_text(
            source.replace('"Region"', '"archive.Region"'), encoding="utf-8"
        )
    run = contract.draft(root, "mysql", "--from", snapshot, *again)
    assert run.code == 0, run.text
    [entry] = json.loads(path.read_bytes())["sources"]
    assert entry["relation"] == rival


def test_replacement_checks_sources_in_project_order_before_writing(tmp_path: Path):
    root = contract.project(tmp_path, "postgres")
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    options = ("--from", snapshot, "--write")
    made = contract.draft(root, "postgres", *options)
    assert made.code == 0, made.text
    path = root / "contract.json"
    saved = path.read_bytes()

    def moved(document: dict) -> None:
        for name in ("nation", "region"):
            contract.relation(document, "public", name)["namespace"] = "archive"

    contract.write_snapshot(tmp_path, "postgres", moved)
    run = contract.draft(
        root, "postgres", *options, "--replace", "region", "--replace", "unknown"
    )
    assert (run.code, run.json["errors"][0]["kind"]) == (2, "usage")
    run = contract.draft(
        root,
        "postgres",
        *options,
        "--replace",
        "nation",
        "--replace",
        "region",
        "--module",
        "more.pietto",
    )
    _replacement_conflict(run, "public.region", "archive.region")
    assert path.read_bytes() == saved
    assert not (root / "more.pietto").exists()

    # Without any namesake the ordinary removal still writes the other entry.
    contract.write_snapshot(tmp_path, "postgres", only(("public", "nation")))
    run = contract.draft(root, "postgres", *options, "--replace", "region")
    assert run.code == 0, run.text
    assert ("source_relation_missing", "region", None) in contract.details(
        run.json["review"]
    )
    assert (
        json.loads(path.read_bytes())["sources"] == made.json["contract"]["sources"][1:]
    )


@pytest.mark.parametrize("both", [False, True])
def test_replacing_a_source_keeps_the_dot_in_its_schema(tmp_path: Path, both: bool):
    root = cli.project(tmp_path, BARE)
    change = _dotted_tables if both else _table("c", "id", namespace="a.b")
    snapshot = contract.write_snapshot(tmp_path, "postgres", change)
    options = ("--from", snapshot, "--write")
    made = contract.draft(root, "postgres", *options, "--module", "tables.pietto")
    assert made.code == 0, made.text
    (root / "main.pietto").write_text(
        'from "tables.pietto" import source c\n\nquery regions:\n    from c\n    select:\n        id\n',
        encoding="utf-8",
    )
    before = emitted(root, "postgres")
    assert before["status"] == "VERIFIED" and 'FROM "a.b"."c"' in before["sql"]
    again = contract.draft(root, "postgres", *options, "--replace", "c")
    assert again.code == 0, again.text
    after = emitted(root, "postgres")
    assert after["status"] == "VERIFIED" and after["sql"] == before["sql"]
    assert after["columns"] == before["columns"]
    assert again.json["contract"] == made.json["contract"]

    # The other table alone cannot stand in for the missing one.
    gone = contract.write_snapshot(
        tmp_path, "postgres", _table("b.c", "id", namespace="a")
    )
    path = root / "contract.json"
    saved = path.read_bytes()
    for _ in range(2):
        run = contract.draft(
            root, "postgres", "--from", gone, "--replace", "c", "--write"
        )
        _replacement_conflict(run, '"a.b"."c"', '"a"."b.c"')
        assert path.read_bytes() == saved
    assert emitted(root, "postgres")["sql"] == before["sql"]

    # Changing the connector explicitly selects another table.
    tables = root / "tables.pietto"
    line = 'source c: C = postgres.table("a.b.c")'
    source = tables.read_text(encoding="utf-8")
    tables.write_text(
        source.replace(line, line.replace("a.b.c", "s.new_c")), encoding="utf-8"
    )
    moved = contract.write_snapshot(
        tmp_path, "postgres", _table("new_c", "id", namespace="s")
    )
    run = contract.draft(root, "postgres", "--from", moved, "--replace", "c", "--write")
    assert run.code == 0, run.text
    assert 'FROM "s"."new_c"' in emitted(root, "postgres")["sql"]


def test_a_connector_with_two_schema_boundaries_needs_one_entry(tmp_path: Path):
    source = 'shape C:\n    id: Int\n\nsource c: C = postgres.table("a.b.c")\n'
    root = cli.project(tmp_path, {"main.pietto": source})
    snapshot = contract.write_snapshot(tmp_path, "postgres", _dotted_tables)
    run = contract.draft(root, "postgres", "--from", snapshot, "--write")
    assert (run.code, run.json["contract"], run.json["written"]) == (2, None, [])
    [error] = run.json["errors"]
    assert error["kind"] == "draft_relation_conflict"
    assert '"a.b"."c"' in error["message"] and '"a"."b.c"' in error["message"]


def test_contradictory_entries_do_not_choose_a_schema_boundary(tmp_path: Path):
    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(tmp_path, "postgres", _dotted_tables)
    options = ("--from", snapshot, "--write")
    made = contract.draft(root, "postgres", *options, "--module", "tables.pietto")
    document = made.json["contract"]
    other, original = document["sources"]
    assert original["selector"]["name"] == "c"
    document["sources"].append({**original, "relation": other["relation"]})
    path = root / "contract.json"
    path.write_text(json.dumps(document), encoding="utf-8")
    run = contract.draft(root, "postgres", *options, "--replace", "c")
    assert (run.code, run.json["written"]) == (2, [])
    assert run.json["errors"][0]["kind"] == "draft_relation_conflict"
    assert json.loads(path.read_text(encoding="utf-8")) == document


def test_a_new_module_reads_a_table_of_any_name(tmp_path: Path):
    columns = (
        *("id", "Unit Price", "unit_price_2", "unit-price", "größe", "1st", "Größe"),
        *("exists", "from", "(net)", "%", "日本", "a\nb"),
    )
    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(tmp_path, "postgres", _table("User", *columns))
    options = ("--from", snapshot, "--module", "all.pietto", "--write")
    run = contract.draft(root, "postgres", *options)
    assert run.code == 0, run.text
    source = run.json["module"]["source"]
    fields = (
        *("id", "unit_price", "unit_price_2", "unit_price_3", "gr_e", "_1st", "gr_e_2"),
        *("exists_", "from", "net", "field", "field_2", "a_b"),
    )
    assert re.findall(r"^    (\w+): Int$", source, re.M) == list(fields)
    assert "\nshape User:\n" in source
    assert "    user_key = unique(id)\n" in source
    assert '\nsource user: User = postgres.table("public.User")\n' in source
    [entry] = run.json["contract"]["sources"]
    assert entry["relation"] == {"namespace": "public", "name": "User"}
    assert [(f["column"], f["name"]) for f in entry["fields"]] == list(
        zip(columns, fields)
    )
    assert _mapped(run) == [
        (None, "the source is user and its shape User"),
        *(
            (column, f"the field is {field}")
            for column, field in zip(columns, fields)
            if column != field
        ),
    ]
    # What the module and the contract say is what the SQL reads.
    query = 'from "all.pietto" import source user\n\nquery regions:\n    from user\n    select:\n'
    (root / "main.pietto").write_text(
        query + "".join(f"        {field}\n" for field in fields), encoding="utf-8"
    )
    assert cli.run("check", "--project", root).code == 0
    document = emitted(root, "postgres")
    assert document["status"] == "VERIFIED", document
    assert '"Unit Price" AS "unit_price"' in document["sql"]
    assert contract.check(root, snapshot).code == 0
    # A draft of the entry alone finds each column again.
    again = contract.draft(
        root, "postgres", "--from", snapshot, "--replace", "user", "--write"
    )
    assert again.code == 0, again.text
    assert again.json["contract"] == run.json["contract"]


def test_a_numbered_field_skips_a_column_of_that_name(tmp_path: Path):
    root = cli.project(tmp_path, BARE)
    table = _table("items", "id", "field_2", "语文", "英语")
    snapshot = contract.write_snapshot(tmp_path, "postgres", table)
    run = contract.draft(root, "postgres", "--from", snapshot, "--module", "all.pietto")
    assert run.code == 0, run.text
    assert _columns(run) == [
        ("id", "id"),
        ("field_2", "field_2"),
        ("field", "语文"),
        ("field_3", "英语"),
    ]


def test_a_column_has_one_field_whatever_the_queries_read(tmp_path: Path):
    root = cli.project(tmp_path, BARE)
    table = _table("Lines", "id", "Unit Price", "unit-price")
    snapshot = contract.write_snapshot(tmp_path, "postgres", table)
    queries = tmp_path / "old.sql"
    queries.write_text('SELECT "unit-price" FROM public."Lines"', encoding="utf-8")
    options = ("--module", "all.pietto", "--queries", queries)
    run = contract.draft(root, "postgres", "--from", snapshot, *options)
    assert run.code == 0, run.text
    [entry] = run.json["contract"]["sources"]
    fields = [(f["column"], f["name"]) for f in entry["fields"]]
    assert fields == [("unit-price", "unit_price_2")]


def _columns(run: cli.Run) -> list[tuple[str, str]]:
    [entry] = run.json["contract"]["sources"]
    return [(f["name"], f["column"]) for f in entry["fields"]]


def _left_out(run: cli.Run) -> list[tuple[str, str]]:
    return [
        (i["field"], i["note"].split(";")[0])
        for i in run.json["review"]
        if i["detail"] == "source_column_missing"
    ]


@pytest.mark.parametrize(
    ("before", "after", "added", "columns", "lost"),
    [
        (
            ("语文", "英语"),
            ("数学", "语文", "英语"),
            "field_3",
            [("field", "语文"), ("field_2", "英语")],
            [("field_3", "field_3")],
        ),
        (
            ("数学", "语文", "英语"),
            ("语文", "英语"),
            None,
            [("field_2", "语文"), ("field_3", "英语")],
            [("field", "数学")],
        ),
        (
            ("语文", "英语"),
            ("英语", "数学"),
            None,
            [("field_2", "英语")],
            [("field", "语文")],
        ),
        (
            ("Unit Price",),
            ("unit_price", "Unit Price"),
            None,
            [("unit_price", "Unit Price")],
            [],
        ),
        (
            ("Unit Price", "unit-price"),
            ("unit-price", "unit_price"),
            None,
            [("unit_price_2", "unit-price")],
            [("unit_price", "Unit Price")],
        ),
        (
            ("Unit Price",),
            ("Unit Price", "Order Date", "数"),
            "order_date",
            [("unit_price", "Unit Price"), ("order_date", "Order Date")],
            [],
        ),
    ],
    ids=["added", "dropped", "renamed", "own-name", "own-name-in-place", "new-field"],
)
def test_a_field_keeps_its_column_when_its_entry_is_drafted_again(
    tmp_path: Path,
    before: tuple[str, ...],
    after: tuple[str, ...],
    added: str | None,
    columns: list[tuple[str, str]],
    lost: list[tuple[str, str]],
):
    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(
        tmp_path, "postgres", _table("scores", "id", *before)
    )
    options = ("--from", snapshot, "--write")
    run = contract.draft(root, "postgres", *options, "--module", "all.pietto")
    assert run.code == 0, run.text
    contract.write_snapshot(tmp_path, "postgres", _table("scores", "id", *after))
    if added:
        path = root / "all.pietto"
        text = path.read_text(encoding="utf-8")
        key = "    scores_key"
        path.write_text(text.replace(key, f"    {added}: Int\n{key}"), "utf-8")
    again = contract.draft(root, "postgres", *options, "--replace", "scores")
    assert again.code == 0, again.text
    assert _columns(again) == [("id", "id"), *columns]
    assert _left_out(again) == [
        (field, f"public.scores has no column {column}") for field, column in lost
    ]
    named = [("Order Date", "the field is order_date")] if added == "order_date" else []
    assert _mapped(again) == named
    # What the field reads is what it read before, or the project does not compile.
    assert contract.check(root, snapshot).code == (1 if lost else 0)


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_an_entry_drafted_again_keeps_a_column_that_was_chosen_by_hand(
    tmp_path: Path, dialect: str
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    run = contract.draft(root, dialect, *options)
    assert run.code == 0, run.text
    document = run.json["contract"]
    region = document["sources"][0]["fields"]
    region[1]["column"], region[2]["column"] = "r_comment", "r_name"
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    again = contract.draft(root, dialect, *options, "--replace", "region")
    assert again.code == 0, again.text
    fields = again.json["contract"]["sources"][0]["fields"]
    assert [f["column"] for f in fields] == ["r_regionkey", "r_comment", "r_name"]
    assert _mapped(again) == _left_out(again) == []
    assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize("dialect", contract.DIALECTS)
@pytest.mark.parametrize("missing", ["relation", "namespace", "name"])
def test_an_incomplete_relation_does_not_release_a_chosen_column(
    tmp_path: Path, dialect: str, missing: str
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    region, nation = document["sources"]
    region["fields"][1]["column"] = "gone"
    if missing == "relation":
        del region["relation"]
    else:
        del region["relation"][missing]
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    run = contract.draft(root, dialect, *options, "--replace", "region")
    assert run.code == 0, run.text
    entry, kept = run.json["contract"]["sources"]
    assert kept == nation
    assert entry["fields"] == region["fields"][::2]
    [(field, why)] = _left_out(run)
    assert field == "r_name" and why.endswith("has no column gone")
    assert contract.check(root, snapshot).code == 1


@pytest.mark.parametrize("dialect", contract.DIALECTS)
@pytest.mark.parametrize("split", [False, True])
def test_a_removed_field_still_counts_in_a_duplicate_mapping(
    tmp_path: Path, dialect: str, split: bool
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    region, nation = document["sources"]
    key, name, comment = region["fields"]
    region["fields"] = [key, {**name, "column": "r_comment"}]
    if split:
        document["sources"].append({**region, "fields": [comment]})
    else:
        region["fields"].append(comment)
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8").replace("    r_comment: Text\n", "")
    main.write_text(text, encoding="utf-8")
    run = contract.draft(root, dialect, *options, "--replace", "region")
    assert run.code == 0, run.text
    entry, kept = run.json["contract"]["sources"]
    assert kept == nation
    assert entry["fields"] == [key, name]
    assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize("dialect", contract.DIALECTS)
@pytest.mark.parametrize("column", ["r_comment", "gone"])
def test_only_a_possible_field_can_repeat_a_chosen_column(
    tmp_path: Path, dialect: str, column: str
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    region, nation = document["sources"]
    key, name, comment = region["fields"]
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8").replace("    r_comment: Text\n", "")
    main.write_text(text, encoding="utf-8")
    for field in [None, "", "no.such", "window", "exists", "retired"]:
        old = {**comment, "column": column}
        if field is None:
            del old["name"]
        else:
            old["name"] = field
        region["fields"] = [key, {**name, "column": column}, old]
        (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
        run = contract.draft(root, dialect, *options, "--replace", "region")
        assert run.code == 0, run.text
        entry, kept = run.json["contract"]["sources"]
        assert kept == nation
        wanted = "r_name" if field in ("exists", "retired") else column
        columns = [f["column"] for f in entry["fields"]]
        assert columns == ["r_regionkey", *([] if wanted == "gone" else [wanted])], (
            field
        )
        assert contract.check(root, snapshot).code == (1 if wanted == "gone" else 0)


@pytest.mark.parametrize(
    ("dialect", "part", "invalid", "valid"),
    [
        ("postgres", "namespace", "public\0", "old.schema"),
        ("postgres", "name", "é" * 32, "é" * 31 + "x"),
        ("mysql", "namespace", "tpch\0", "old"),
        ("mysql", "name", "x" * 65, "é" * 64),
        ("mysql", "name", "old/table", "old"),
        ("mysql", "name", "old ", "old"),
        *(
            ("mysql", part, "old" + suffix, valid)
            for part, valid in (("name", "old\ttable"), ("namespace", "old\xa0"))
            for suffix in "\t\n\v\f\r "
        ),
        ("mysql", "namespace", "old💡", "old"),
        ("sqlite", "name", "sqLite_old", "old"),
        ("sqlite", "name", "old.table", "old"),
        ("sqlite", "name", "old\0", "old"),
        ("duckdb", "namespace", "main", "arrow"),
    ],
)
def test_only_a_valid_old_table_releases_a_missing_column(
    tmp_path: Path, dialect: str, part: str, invalid: str, valid: str
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    region = document["sources"][0]
    region["fields"][1]["column"] = "gone"
    if dialect == "duckdb":
        region["relation"]["name"] = "old.table"
    for value in (invalid, valid):
        region["relation"][part] = value
        path = root / "contract.json"
        path.write_text(json.dumps(document), encoding="utf-8")
        run = contract.draft(root, dialect, *options, "--replace", "region")
        if dialect == "postgres" and part == "namespace" and value == valid:
            _replacement_conflict(run, '"old.schema"."region"', "public.region")
            assert json.loads(path.read_bytes()) == document
            main = root / "main.pietto"
            text = main.read_text(encoding="utf-8").replace(
                '"region"', '"public.region"'
            )
            main.write_text(text, encoding="utf-8")
            run = contract.draft(root, dialect, *options, "--replace", "region")
        assert run.code == 0, run.text
        left = _left_out(run)
        if value == invalid:
            assert len(left) == 1 and left[0][0] == "r_name"
            assert left[0][1].endswith("has no column gone")
        else:
            assert not left
        assert contract.check(root, snapshot).code == (1 if value == invalid else 0)


def test_a_new_field_takes_no_column_that_another_field_reads(tmp_path: Path):
    shape = "shape S:\n    id: Int\n    price: Int\n"
    source = '\nsource scores: S = postgres.table("public.scores")\n'
    root = cli.project(tmp_path, {"main.pietto": shape + source})
    change = _table("scores", "id", "Unit Price")
    options = ("--from", contract.write_snapshot(tmp_path, "postgres", change))
    document = contract.draft(root, "postgres", *options).json["contract"]
    [entry] = document["sources"]
    price = {"ordinal": 1, "name": "price", "column": "Unit Price"}
    entry["fields"].append({**entry["fields"][0], **price})
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    text = shape + "    unit_price: Int\n" + source
    (root / "main.pietto").write_text(text, encoding="utf-8")
    run = contract.draft(root, "postgres", *options, "--replace", "scores")
    assert run.code == 0, run.text
    assert _columns(run) == [("id", "id"), ("price", "Unit Price")]
    why = "public.scores has one column Unit Price for the fields price, unit_price"
    assert _left_out(run) == [("unit_price", why)]


def test_conflict_notes_do_not_repeat_a_long_field_name(tmp_path: Path):
    root = contract.project(tmp_path, "sqlite")
    snapshot = contract.write_snapshot(tmp_path, "sqlite")
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, "sqlite", *options).json["contract"]
    region = document["sources"][0]
    key, name, comment = region["fields"]
    long = "a" * 16_384
    names = [long, "a" * 128, "a" * 129, *(f"b{i}" for i in range(128))]
    fields = "".join(f"    {field}: Text\n" for field in names)
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8").replace("    r_comment: Text\n", fields)
    main.write_text(text, encoding="utf-8")
    region["fields"] = [
        key,
        name,
        *({**comment, "name": field, "ordinal": i} for i, field in enumerate(names, 2)),
    ]
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    run = contract.draft(root, "sqlite", *options, "--replace", "region")
    assert run.code == 0, run.text[:200]
    notes = _left_out(run)
    assert [f for f, _ in notes] == names
    assert all("r_comment" in note for _, note in notes)
    assert len(run.out) < 4 * len(long)
    assert "a" * 128 in notes[0][1] and "a" * 129 not in notes[0][1]
    assert notes[0][1].endswith(f"and {len(names) - 10} more")


@pytest.mark.parametrize("dialect", ["mysql", "duckdb", "sqlite"])
def test_conflict_notes_name_the_field_that_reads_the_column(
    tmp_path: Path, dialect: str
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    region = document["sources"][0]
    region["fields"][2]["name"] = "zreading"
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    names = [
        f"r_{a}{b}{c}{d}ent" for a in "cC" for b in "oO" for c in "mM" for d in "mM"
    ]
    extra = "".join(f"    {name}: Text\n" for name in names)
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8").replace("r_comment", "zreading")
    main.write_text(
        text.replace("    region_key", extra + "    region_key"), encoding="utf-8"
    )
    run = contract.draft(root, dialect, *options, "--replace", "region")
    assert run.code == 0, run.text
    assert run.json["contract"]["sources"][0] == region
    notes = _left_out(run)
    assert [f for f, _ in notes] == names
    assert all("zreading" in note and f in note for f, note in notes)


@pytest.mark.parametrize("dialect", contract.DIALECTS)
@pytest.mark.parametrize(
    ("kind", "detail"),
    [
        ("Int", "source_column_type_mismatch"),
        ("Nation", "source_column_unrepresentable"),
    ],
)
def test_a_conflict_does_not_claim_an_omitted_field_reads_a_column(
    tmp_path: Path, dialect: str, kind: str, detail: str
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    region = document["sources"][0]
    key, name, comment = region["fields"]
    region["fields"] = [key, name, {**comment, "name": "x"}, {**comment, "name": "y"}]
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8").replace(
        "    r_comment: Text", f"    x: Text\n    y: Text\n    r_comment: {kind}"
    )
    main.write_text(text, encoding="utf-8")
    run = contract.draft(root, dialect, *options, "--replace", "region")
    assert run.code == 0, run.text
    assert run.json["contract"]["sources"][0]["fields"] == [key, name]
    assert (detail, "region", "r_comment") in contract.details(run.json["review"])
    notes = _left_out(run)
    assert [f for f, _ in notes] == ["x", "y"]
    assert all("r_comment" in note and "reads" not in note for _, note in notes)


ONE_COLUMN = "one column r_comment for the fields "


@pytest.mark.parametrize("dialect", contract.DIALECTS)
@pytest.mark.parametrize(
    ("fields", "given", "columns", "lost"),
    [
        # `r_comment` joined the shape after its column was given to `r_name`.
        (
            ("r_name", "r_comment"),
            ("r_comment", None),
            ("r_comment", None),
            ONE_COLUMN + "r_comment, r_name",
        ),
        # An entry that gives one column to two fields does not read, and says nothing of them.
        (
            ("r_name", "r_comment"),
            ("r_comment", "r_comment"),
            ("r_name", "r_comment"),
            None,
        ),
        (
            ("r_title", "r_comment"),
            ("r_comment", "r_comment"),
            (None, "r_comment"),
            ONE_COLUMN + "r_comment, r_title",
        ),
        (
            ("r_title", "r_note"),
            ("r_comment", "r_comment"),
            (None, None),
            ONE_COLUMN + "r_note, r_title",
        ),
    ],
    ids=["new-field", "twice", "twice-own-name", "twice-no-name"],
)
def test_an_entry_drafted_again_gives_no_two_fields_one_column(
    tmp_path: Path,
    dialect: str,
    fields: tuple[str, str],
    given: tuple[str | None, ...],
    columns: tuple[str | None, ...],
    lost: str | None,
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8")
    for old, new in zip(("r_name", "r_comment"), fields):
        text = text.replace(old, new)
    main.write_text(text, encoding="utf-8")
    region = document["sources"][0]
    region["fields"] = region["fields"][:1] + [
        {**was, "name": field, "column": column}
        for was, field, column in zip(region["fields"][1:], fields, given)
        if column
    ]
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    run = contract.draft(root, dialect, *options, "--replace", "region")
    assert run.code == 0, run.text
    read = run.json["contract"]["sources"][0]["fields"]
    kept = [(f, c) for f, c in zip(fields, columns) if c]
    assert [(f["name"], f["column"]) for f in read[1:]] == kept
    left = [(f, lost) for f, c in zip(fields, columns) if c is None]
    assert [(f, note.split(" has ")[1]) for f, note in _left_out(run)] == left
    # Every other source still compiles.
    assert contract.check(root, snapshot).code == (1 if left else 0)


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_two_fields_that_differ_in_letter_case_read_no_one_column(
    tmp_path: Path, dialect: str
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8").replace("r_name", "R_COMMENT")
    main.write_text(text, encoding="utf-8")
    options = ("--from", snapshot, "--write")
    run = contract.draft(root, dialect, *options)
    assert run.code == 0, run.text
    fields = run.json["contract"]["sources"][0]["fields"]
    left = [(field, note.split(" has ")[1]) for field, note in _left_out(run)]
    if dialect == "postgres":
        assert [f["column"] for f in fields] == ["r_regionkey", "r_comment"]
        assert left == [("R_COMMENT", "no column R_COMMENT")]
    else:
        assert [f["column"] for f in fields] == ["r_regionkey"]
        why = ONE_COLUMN + "R_COMMENT, r_comment"
        assert left == [("R_COMMENT", why), ("r_comment", why)]
    assert contract.check(root, snapshot).code == 1


@pytest.mark.parametrize("dialect", contract.DIALECTS)
@pytest.mark.parametrize("entries", [1, 2])
def test_both_spellings_count_when_two_fields_share_a_column(
    tmp_path: Path, dialect: str, entries: int
):
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    region, nation = document["sources"]
    key, name, comment = region["fields"]
    for first, second in [("R_COMMENT", "r_comment"), ("r_comment", "R_COMMENT")]:
        fields = [key, {**name, "column": first}, comment]
        other = {**name, "column": second}
        if entries == 1:
            fields.append({**other, "ordinal": 3})
        sources = [{**region, "fields": fields}, nation]
        if entries == 2:
            sources.append({**region, "fields": [key, other, comment]})
        document["sources"] = sources
        (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
        run = contract.draft(root, dialect, *options, "--replace", "region")
        assert run.code == 0, run.text
        read = run.json["contract"]["sources"][0]["fields"]
        if dialect == "postgres":
            assert [f["column"] for f in read] == ["r_regionkey", "r_comment"]
            [(field, why)] = _left_out(run)
            assert field == "r_name"
            assert why.endswith("the entry names R_COMMENT, r_comment")
            assert contract.check(root, snapshot).code == 1
        else:
            assert read == region["fields"]
            assert not _left_out(run)
            assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize("dialect", contract.DIALECTS)
@pytest.mark.parametrize("entries", [1, 2])
def test_a_field_with_two_columns_in_the_contract_reads_neither(
    tmp_path: Path, dialect: str, entries: int
):
    """As after a merge of `contract.json` that kept both sides."""
    root = contract.project(tmp_path, dialect)
    snapshot = contract.write_snapshot(tmp_path, dialect)
    options = ("--from", snapshot, "--write")
    document = contract.draft(root, dialect, *options).json["contract"]
    region = document["sources"][0]
    key, name, _ = region["fields"]
    other = {**name, "column": "r_comment"}
    if entries == 2:
        region["fields"] = [key, name]
        document["sources"].append({**region, "fields": [key, other]})
    else:
        region["fields"] = [key, name, {**other, "ordinal": 2}]
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    assert contract.check(root, snapshot).code == 2
    run = contract.draft(root, dialect, *options, "--replace", "region")
    assert run.code == 0, run.text
    drafted = run.json["contract"]["sources"]
    assert [s["selector"]["name"] for s in drafted] == ["region", "nation"]
    columns = [(f["name"], f["column"]) for f in drafted[0]["fields"]]
    assert columns == [("r_regionkey", "r_regionkey"), ("r_comment", "r_comment")]
    [(field, why)] = _left_out(run)
    assert field == "r_name"
    assert why.endswith("no one column for it: the entry names r_comment, r_name")
    assert contract.check(root, snapshot).code == 1


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_an_entry_of_another_table_gives_only_the_columns_that_the_new_one_has(
    tmp_path: Path, dialect: str
):
    root = contract.project(tmp_path, dialect)

    def copy(document: dict[str, Any]) -> None:
        space = {"postgres": "public", "mysql": "tpch"}.get(dialect, "main")
        region = contract.relation(document, space, "region")
        for column in region["columns"]:
            if column["name"] == "r_comment":
                column["name"] = "Remark"
        document["relations"].append(
            {**region, "name": "region_v2", "columns": [*region["columns"]]}
        )
        region["columns"] = [
            {**c, "name": "R Name"} if c["name"] == "r_name" else c
            for c in region["columns"]
        ]

    snapshot = contract.write_snapshot(tmp_path, dialect, copy)
    options = ("--from", snapshot, "--write")
    run = contract.draft(root, dialect, *options)
    assert [f for f, _ in _left_out(run)] == ["r_comment"], run.text
    document = run.json["contract"]
    key, name = document["sources"][0]["fields"]
    assert name["column"] == "R Name"
    remark = {**name, "ordinal": 2, "name": "r_comment", "column": "Remark"}
    document["sources"][0]["fields"] = [key, name, remark]
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    main = root / "main.pietto"
    connector = contract.CONNECTORS[dialect]
    text = main.read_text(encoding="utf-8")
    text = text.replace(connector.format("region"), connector.format("region_v2"))
    main.write_text(text, encoding="utf-8")
    run = contract.draft(root, dialect, *options, "--replace", "region")
    assert run.code == 0, run.text
    entry = run.json["contract"]["sources"][0]
    assert entry["relation"]["name"] == "region_v2"
    assert [f["column"] for f in entry["fields"]] == ["r_regionkey", "r_name", "Remark"]
    assert _left_out(run) == []
    assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize(
    ("columns", "fields", "expected"),
    [
        # A name with a number, and one that says nothing of its column, are those of no column.
        (("数学", "语文"), ("field", "field_2"), []),
        (("数学",), ("field",), []),
        (("Unit Price", "unit-price"), ("unit_price", "unit_price_2"), []),
        (("Unit Price", "Größe"), ("unit_price", "gr_e"), ["Unit Price", "Größe"]),
    ],
)
def test_a_field_without_an_entry_finds_only_the_one_column_of_its_name(
    tmp_path: Path, columns: tuple[str, ...], fields: tuple[str, ...], expected: list
):
    """A module that was drafted from another database than the one of the contract."""
    shape = "shape S:\n    id: Int\n" + "".join(f"    {f}: Int\n" for f in fields)
    source = '\nsource scores: S = postgres.table("public.scores")\n'
    root = cli.project(tmp_path, {"main.pietto": shape + source})
    change = _table("scores", "id", *columns)
    snapshot = contract.write_snapshot(tmp_path, "postgres", change)
    run = contract.draft(root, "postgres", "--from", snapshot)
    assert run.code == 0, run.text
    assert [column for _, column in _columns(run)] == ["id", *expected]
    assert [column for column, _ in _mapped(run)] == expected
    assert len(_left_out(run)) == len(fields) - len(expected)


@pytest.mark.parametrize(
    ("name", "shape", "source"),
    [
        ("orders", "Orders", "orders"),
        ("userAccounts", "UserAccounts", "userAccounts"),
        ("UserAccounts", "UserAccounts", "useraccounts"),
        ("select", "Select", "select_"),
        ("Select", "Select", "select_"),
        ("true", "True_", "true_"),
        ("date", "DateRow", "date"),
        ("Date", "DateRow", "date"),
        ("UUID", "Uuid", "uuid"),
        ("Decimal", "DecimalRow", "decimal"),
        ("2024 sales", "_2024Sales", "_2024_sales"),
        ("_2024", "_2024Row", "_2024"),
        ("Mixed Case", "MixedCase", "mixed_case"),
        ("a.b", "AB", "a_b"),
        ("日本", "Relation", "relation"),
        ('say "hi"\\\n', "SayHi", "say_hi"),
    ],
)
def test_a_source_and_its_shape_have_pietto_names(
    tmp_path: Path, name: str, shape: str, source: str
):
    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(tmp_path, "postgres", _table(name, "id"))
    options = ("--from", snapshot, "--module", "all.pietto", "--write")
    run = contract.draft(root, "postgres", *options)
    assert run.code == 0, run.text
    text = run.json["module"]["source"]
    assert f"export shape {shape}, source {source}\n" in text
    assert cli.run("check", "--project", root).code == 0
    [entry] = run.json["contract"]["sources"]
    assert entry["relation"]["name"] == name
    plain = name in ("orders", "userAccounts")
    assert len(_mapped(run)) == (0 if plain else 1)


@pytest.mark.parametrize(
    ("dialect", "dump", "declared", "fields"),
    [
        (
            "postgres",
            """CREATE TYPE app."Order state" AS ENUM ('open', 'paid');
CREATE TYPE app.mood AS ENUM ('sad', 'ok');
CREATE TYPE old.mood AS ENUM ('up', 'down');
CREATE TYPE app."true" AS ENUM ('a', 'b');
CREATE TYPE app.odd AS ENUM ('in progress');
CREATE TABLE app.alone (id app.odd NOT NULL);
CREATE TABLE app.mood ("My state" app."Order state" NOT NULL, a app.mood NOT NULL,
  b old.mood NOT NULL, c app."true" NOT NULL);
""",
            [
                ("OrderState", "open, paid"),
                ("AppMood", "sad, ok"),
                ("OldMood", "up, down"),
                ("True_", "a, b"),
            ],
            ["my_state: OrderState", "a: AppMood", "b: OldMood", "c: True_"],
        ),
        (
            "mysql",
            """CREATE DATABASE a; CREATE DATABASE b;
CREATE TABLE a.t (`the-kind` enum('x','y') NOT NULL, `the kind` enum('p','q') NOT NULL) DEFAULT CHARSET=utf8mb4;
CREATE TABLE b.t (`the-kind` enum('u','v') NOT NULL) DEFAULT CHARSET=utf8mb4;
""",
            [("TTheKind", "x, y"), ("TTheKind_2", "p, q"), ("TTheKind_3", "u, v")],
            [
                *("the_kind: TTheKind", "the_kind_2: TTheKind_2"),
                "the_kind: TTheKind_3",
            ],
        ),
    ],
)
def test_an_enum_has_a_name_that_is_free(
    tmp_path: Path,
    dialect: str,
    dump: str,
    declared: list[tuple[str, str]],
    fields: list[str],
):
    root = cli.project(tmp_path, BARE)
    path = tmp_path / "dump.sql"
    path.write_text(dump, encoding="utf-8")
    options = ("--from", path, "--module", "all.pietto", "--write")
    run = contract.draft(root, dialect, *options)
    assert run.code == 0, run.text
    source = run.json["module"]["source"]
    assert re.findall(r"^enum (\w+): (.*)$", source, re.M) == declared
    assert re.findall(r"^    (\w+: \w+)$", source, re.M) == fields
    assert "source alone" not in source
    assert cli.run("check", "--project", root).code == 0


@pytest.mark.parametrize(
    ("dialect", "dump", "way"),
    [
        (
            "postgres",
            """CREATE TYPE public.odd AS ENUM ('in progress');
CREATE TABLE public.a (id bigint NOT NULL, "Order ""State" public.odd NOT NULL);
""",
            'a view with "Order ""State"::text',
        ),
        (
            "mysql",
            """CREATE TABLE shop.a (id bigint NOT NULL, `Order ``State` enum('in progress') NOT NULL)
  DEFAULT CHARSET=utf8mb4;
""",
            "a column of its own, VARCHAR(11) CHARACTER SET utf8mb4 AS (CAST(`Order ``State` AS "
            "CHAR CHARACTER SET utf8mb4)) STORED",
        ),
    ],
)
def test_the_note_of_an_enum_quotes_the_column(
    tmp_path: Path, dialect: str, dump: str, way: str
):
    path = tmp_path / "dump.sql"
    path.write_text(dump, encoding="utf-8")
    root = cli.project(tmp_path, BARE)
    run = contract.draft(root, dialect, "--from", path, "--module", "all.pietto")
    assert run.code == 0, run.text
    notes = [i["note"] for i in run.json["review"]]
    assert any(f"read it as Text through {way}; the shape" in note for note in notes)


def test_a_foreign_key_between_two_enums_is_no_relationship(tmp_path: Path):
    """MySQL has a type for each `ENUM` column, and so has the module."""
    path = tmp_path / "dump.sql"
    path.write_text(
        """CREATE TABLE shop.a (kind enum('x','y') PRIMARY KEY) DEFAULT CHARSET=utf8mb4;
CREATE TABLE shop.b (kind enum('x','y') NOT NULL, FOREIGN KEY (kind) REFERENCES shop.a (kind))
  DEFAULT CHARSET=utf8mb4;
""",
        encoding="utf-8",
    )
    root = cli.project(tmp_path, BARE)
    options = ("--from", path, "--module", "all.pietto", "--write")
    run = contract.draft(root, "mysql", *options)
    assert run.code == 0, run.text
    assert cli.run("check", "--project", root).code == 0
    notes = [i["note"] for i in run.json["review"]]
    assert any("kind, which is BKind, to kind, which is AKind" in n for n in notes)


def test_names_that_two_relations_share_are_numbered(tmp_path: Path):
    def schemas(document: dict) -> None:
        region = contract.relation(document, "public", "region")
        document["relations"] = [
            {**region, "namespace": namespace, "name": name}
            for namespace, name in (
                *(("eu", "region"), ("public", "region"), ("public", "Region")),
                *(("us", "region"), ("us", "region_2")),
            )
        ]

    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(tmp_path, "postgres", schemas)
    options = ("--from", snapshot, "--module", "all.pietto", "--write")
    run = contract.draft(root, "postgres", *options)
    assert run.code == 0, run.text
    assert cli.run("check", "--project", root).code == 0
    declared = re.findall(
        r"^source (\w+): (\w+) = (.*)$", run.json["module"]["source"], re.M
    )
    assert declared == [
        ("region", "Region", 'postgres.table("eu.region")'),
        ("region_3", "Region_2", 'postgres.table("public.Region")'),
        ("region_4", "Region_3", 'postgres.table("public.region")'),
        ("region_5", "Region_4", 'postgres.table("us.region")'),
        ("region_2", "Region2", 'postgres.table("us.region_2")'),
    ]


def test_a_table_named_like_the_type_of_a_column_leaves_the_type(tmp_path: Path):
    def moments(document: dict) -> None:
        edge = contract.relation(document, "extra", "edge")
        edge["columns"] = [c for c in edge["columns"] if c["name"] in ("id", "tz")]
        edge["name"] = "instant"
        edge["constraints"] = []
        document["relations"] = [edge]

    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(tmp_path, "postgres", moments)
    options = ("--from", snapshot, "--module", "all.pietto", "--write")
    run = contract.draft(root, "postgres", *options)
    assert run.code == 0, run.text
    source = run.json["module"]["source"]
    assert "    tz: Instant" in source
    assert "source instant: InstantRow = " in source
    assert cli.run("check", "--project", root).code == 0


@pytest.mark.parametrize(
    ("dialect", "name"),
    [("mysql", "a.b"), ("mysql", "region\v"), ("sqlite", "a.b"), ("sqlite", "")],
)
def test_a_table_that_no_source_can_name_is_left_out(
    tmp_path: Path, dialect: str, name: str
):
    def renamed(document: dict) -> None:
        for relation in document["relations"]:
            if relation["name"] == "region":
                relation["name"] = name
                relation["columns"].sort(key=lambda c: c["ordinal"])
            elif relation["name"] == "nation":
                relation["columns"][-1]["name"] = "Note" if dialect == "mysql" else ""
        kept = [r for r in document["relations"] if r["name"] in (name, "nation")]
        document["relations"] = kept

    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(tmp_path, dialect, renamed)
    options = ("--from", snapshot, "--module", "all.pietto", "--write")
    run = contract.draft(root, dialect, *options)
    assert run.code == 0, run.text
    details = {(i["detail"], i["relation"]["name"]) for i in run.json["review"][:5]}
    assert ("source_identifier_unrepresentable", name) in details
    [entry] = run.json["contract"]["sources"]
    assert entry["selector"]["name"] == "nation"
    assert "" not in [f["column"] for f in entry["fields"]]
    assert cli.run("check", "--project", root).code == 0
    assert contract.check(root, snapshot).code == 0


def test_two_duckdb_tables_of_one_name_have_one_key(tmp_path: Path):
    def twice(document: dict) -> None:
        only(("main", "region"))(document)
        region = document["relations"][0]
        document["relations"].append({**region, "namespace": "old", "name": "Region"})

    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(tmp_path, "duckdb", twice)
    run = contract.draft(root, "duckdb", "--from", snapshot, "--module", "all.pietto")
    assert run.code == 2
    [error] = run.json["errors"]
    assert error["kind"] == "draft_relation_conflict"
    assert "main.region and old.Region share" in error["message"]
    queries = tmp_path / "old.sql"
    queries.write_text("SELECT r_name FROM main.region", encoding="utf-8")
    options = ("--module", "all.pietto", "--queries", queries)
    one = contract.draft(root, "duckdb", "--from", snapshot, *options)
    assert one.code == 0, one.text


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
            "a Decimal does not have the digits of numeric(70,2): declare the field as "
            "Decimal(p, s) and draft again; the shape leaves it out",
        ),
        (
            "wide",
            "a Decimal does not have the digits of numeric(70,2): declare the field as "
            "Decimal(p, s) and draft again; the shape leaves it out",
        ),
        (
            None,
            "no column of extra.wide has a postgres storage; the module declares no "
            "shape for it",
        ),
    ]
    assert "shape Wide" not in run.json["module"]["source"]


INTEGERS = {
    "stars": ("tinyint", "tinyint", "my_tinyint", -128, 127),
    "level": ("tinyint", "tinyint unsigned", "my_utinyint", 0, 255),
    "port": ("smallint", "smallint unsigned", "my_usmallint", 0, 65535),
    "tone": ("mediumint", "mediumint", "my_mediumint", -8388608, 8388607),
    "hue": ("mediumint", "mediumint unsigned", "my_umediumint", 0, 16777215),
    "code": ("int", "int(5) unsigned zerofill", "my_uint", 0, 4294967295),
    "owner": ("bigint", "bigint unsigned", "my_ubigint", 0, 9223372036854775807),
    "made": ("year", "year", "my_year", 0, 2155),
}


def test_a_declared_decimal_takes_a_numeric_without_digits(tmp_path: Path):
    def bare(document: dict) -> None:
        only(("extra", "edge"))(document)
        for column in document["relations"][0]["columns"]:
            if column["name"] == "wide":
                column |= {"typmod": -1, "type": "numeric"}

    snapshot = contract.write_snapshot(tmp_path, "postgres", bare)

    def drafted(kind: str):
        (tmp_path / kind[:3]).mkdir()
        root = contract.project(tmp_path / kind[:3], "postgres")
        (root / "main.pietto").write_text(
            f"shape Edge:\n    id: Int\n    wide: {kind} | None\n\n"
            'source edge: Edge = postgres.table("extra.edge")\n\n'
            "query regions:\n    from edge\n    where wide > 1\n    select id, wide\n"
        )
        return root, contract.draft(root, "postgres", "--from", snapshot, "--write")

    root, run = drafted("Decimal(20, 4)")
    assert run.code == 0, run
    field = run.json["contract"]["sources"][0]["fields"][1]["representation"]
    assert field["storage"] == {"kind": "pg_numeric", "precision": None, "scale": None}
    assert field["domain"] == {"kind": "decimal", "precision": 20, "scale": 4}
    notes = [i["note"] for i in run.json["review"] if i["field"] == "wide"]
    assert (
        "decimal(20, 4) promises that numeric holds no value of more than 4 decimal "
        "places or 16 digits before the point" in notes
    )
    assert contract.check(root, snapshot).code == 0
    sql = emitted(root, "postgres")["sql"]
    assert "Pietto Decimal misfit: 0/1!" in sql
    # No other type reads the column.
    _, run = drafted("Int")
    found = [
        (i["detail"], i["column"], i["note"])
        for i in run.json["review"]
        if i["field"] == "wide"
    ]
    assert found == [
        (
            "source_column_unrepresentable",
            "wide",
            "numeric without digits: declare the field as Decimal(p, s) and draft again",
        )
    ]


@pytest.mark.parametrize(
    "invalid",
    [
        # No precision 0 or 1001. Neither a scale of 1001 nor -1001 is valid.
        {"nu": 4, "nn": 65_601_540, "wide": 328_685},
        {"nu": -2, "nn": 328_731, "wide": 3},
        # Masking these bits would recover the measured numeric(10,3) or numeric(5,-2).
        {"n": 655_367 + (1 << 11), "nu": 0, "nn": 329_730 + (1 << 15)},
        {"n": 655_367 + (1 << 32), "nu": -(1 << 63)},
    ],
)
def test_invalid_numeric_typmods_have_no_storage(
    tmp_path: Path, invalid: dict[str, int]
):
    # Keep each column's displayed type unchanged. Only the catalog modifier differs.
    _no_numeric_storage(tmp_path, {k: {"typmod": v} for k, v in invalid.items()})


def test_contradictory_postgres_numeric_facts_have_no_storage(tmp_path: Path):
    _no_numeric_storage(
        tmp_path,
        {
            "n": {"type": "numeric(10,2)"},  # the modifier says numeric(10,3)
            "nu": {"type_name": "float8"},
            "nn": {"type": "numeric(5,-1)"},  # both scales require a declared Decimal
            "wide": {"type_type": "e"},
        },
    )


def _no_numeric_storage(tmp_path: Path, invalid: dict[str, dict]) -> None:
    source = """shape Edge:
    id: Int
    n: Decimal(10, 3) | None
    nu: Decimal(20, 4) | None
    nn: Decimal(20, 4) | None
    wide: Decimal(20, 4) | None

source edge: Edge = postgres.table("extra.edge")
"""
    root = cli.project(tmp_path, {"main.pietto": source})
    snapshot = contract.FIXTURES / "snapshot.postgres.json"
    run = contract.draft(root, "postgres", "--from", snapshot, "--write")
    assert run.code == 0, run.json["errors"]
    names = ("id", "n", "nu", "nn", "wide")
    assert _columns(run) == [(name, name) for name in names]
    assert contract.check(root, snapshot).code == 0

    def change(document: dict) -> None:
        for column in contract.relation(document, "extra", "edge")["columns"]:
            if column["name"] in invalid:
                column.update(invalid[column["name"]])

    bad = contract.write_snapshot(tmp_path, "postgres", change)
    checked = contract.check(root, bad, "--format", "json")
    assert checked.code == 1
    assert contract.details(checked.json["findings"]) == [
        ("source_column_type_mismatch", "edge", name) for name in invalid
    ]

    again = contract.draft(root, "postgres", "--from", bad, "--replace", "edge")
    assert again.code == 0, again.json["errors"]
    assert _columns(again) == [(name, name) for name in names if name not in invalid]
    assert [
        i["field"]
        for i in again.json["review"]
        if i["detail"] == "source_column_unrepresentable"
    ] == list(invalid)

    for first, second in ((snapshot, bad), (bad, snapshot)):
        pair = contract.draft(root, "postgres", "--from", first, "--from", second)
        assert (pair.code, pair.json["contract"]) == (2, None)
        (error,) = pair.json["errors"]
        assert error["kind"] == "draft_input_mismatch"
        assert "extra.edge" in error["message"]


def test_numeric_display_can_omit_digits_or_use_an_alias(tmp_path: Path):
    def changed(document: dict) -> None:
        columns = contract.relation(document, "extra", "edge")["columns"]
        next(c for c in columns if c["name"] == "n")["type"] = "numeric"
        next(c for c in columns if c["name"] == "nn")["type"] = "DECIMAL(5, -2)"

    snapshot = contract.write_snapshot(tmp_path, "postgres", changed)
    source = """shape Edge:
    n: Decimal(10, 3) | None
    nn: Decimal(20, 4) | None

source edge: Edge = postgres.table("extra.edge")
"""
    root = cli.project(tmp_path, {"main.pietto": source})
    run = contract.draft(root, "postgres", "--from", snapshot, "--write")
    assert run.code == 0, run.json["errors"]
    assert _columns(run) == [("n", "n"), ("nn", "nn")]
    assert contract.check(root, contract.FIXTURES / "snapshot.postgres.json").code == 0


def test_a_new_shape_does_not_mask_reserved_numeric_typmod_bits(tmp_path: Path):
    def change(document: dict) -> None:
        only(("extra", "edge"))(document)
        columns = document["relations"][0]["columns"]
        n = next(c for c in columns if c["name"] == "n")
        columns.append(
            n
            | {
                "ordinal": n["ordinal"] + 100,
                "name": "damaged",
                "typmod": n["typmod"] + (1 << 13),
            }
        )

    root = cli.project(tmp_path, {"main.pietto": "shape Unused:\n    a: Int\n"})
    snapshot = contract.write_snapshot(tmp_path, "postgres", change)
    query = tmp_path / "read.sql"
    query.write_text("SELECT n, damaged FROM extra.edge", encoding="utf-8")
    run = contract.draft(
        root,
        "postgres",
        "--from",
        snapshot,
        "--module",
        "edge.pietto",
        "--queries",
        query,
    )
    assert run.code == 0, run.json["errors"]
    assert _columns(run) == [("n", "n")]
    assert [
        (i["column"], i["note"])
        for i in run.json["review"]
        if i["detail"] == "source_column_unrepresentable"
    ] == [
        (
            "damaged",
            "no postgres storage describes numeric(10,3); the shape leaves it out",
        )
    ]


def test_each_mysql_integer_type_and_year_is_an_int(tmp_path: Path):
    """`tinyint(1)` is the width that MySQL keeps of `BOOL`; every other integer is an Int, and a
    declared type decides between the two."""

    def votes(document: dict) -> None:
        region = contract.relation(document, "tpch", "region")
        key = next(c for c in region["columns"] if c["name"] == "r_regionkey")
        region["name"] = "vote"
        region["columns"] = [
            key,
            {
                **key,
                **{"name": "seen", "ordinal": 2, "data_type": "tinyint"},
                **{"type": "tinyint(1)", "precision": 3},
            },
            *(
                {**key, "name": name, "ordinal": at, "data_type": kind, "type": text}
                for at, (name, (kind, text, *_)) in enumerate(INTEGERS.items(), 3)
            ),
        ]
        document["relations"] = [region]

    snapshot = contract.write_snapshot(tmp_path, "mysql", votes)
    root = cli.project(tmp_path / "new", {"main.pietto": "shape Z:\n    z: Int\n"})
    run = contract.draft(root, "mysql", "--from", snapshot, "--module", "vote.pietto")
    assert run.code == 0, run.json["errors"]
    module = run.json["module"]["source"]
    assert "    seen: Bool\n" in module
    assert all(f"    {name}: Int\n" in module for name in INTEGERS)
    fields = run.json["contract"]["sources"][0]["fields"]
    drafted = {f["name"]: f["representation"] for f in fields}
    for name, (_, _, kind, least, most) in INTEGERS.items():
        assert drafted[name]["storage"] == {"kind": kind}
        domain = {"kind": "int_range", "min": str(least), "max": str(most)}
        assert drafted[name]["domain"] == domain
    notes = {i["column"]: i["note"] for i in run.json["review"] if i.get("column")}
    assert "a larger value fails" in notes["owner"]

    for declared, kind in [("Bool", "my_bool01"), ("Int", "my_tinyint")]:
        source = f"shape Vote:\n    r_regionkey: Int\n    stars: {declared}\n"
        source += 'source vote: Vote = mysql.table("tpch.vote")\n'
        root = cli.project(tmp_path / declared, {"main.pietto": source})
        run = contract.draft(root, "mysql", "--from", snapshot, "--write")
        assert run.code == 0, run.json["errors"]
        unproven = ("source_domain_unproven", "vote", "stars")
        assert unproven in contract.details(run.json["review"])
        fields = run.json["contract"]["sources"][0]["fields"]
        drafted = {f["name"]: f["representation"]["storage"] for f in fields}
        assert drafted["stars"] == {"kind": kind}
        assert contract.check(root, snapshot).code == 0


INSTANTS = {
    "postgres": (
        {
            "type": "timestamp(6) with time zone",
            "type_oid": 1184,
            "typmod": 6,
            "type_name": "timestamptz",
        },
        {"kind": "pg_timestamptz", "fractional_seconds": 6},
    ),
    "mysql": (
        {"type": "timestamp(6)", "data_type": "timestamp", "datetime_precision": 6},
        {"kind": "my_timestamp", "fractional_seconds": 6},
    ),
    "duckdb": (
        {"type": "TIMESTAMP WITH TIME ZONE"},
        {"kind": "arrow_timestamp_us_utc"},
    ),
}


def _timed(column: dict):
    """A relation `event` of the key of `region` and the nullable `column` named `made`."""

    def change(document: dict) -> None:
        region = next(r for r in document["relations"] if r["name"] == "region")
        key = next(c for c in region["columns"] if c["name"] == "r_regionkey")
        key["ordinal"] = 1
        region["name"] = "event"
        region["columns"] = [
            key,
            {**key, "name": "made", "ordinal": 2, "not_null": False, **column},
        ]
        document["relations"] = [region]

    return change


@pytest.mark.parametrize("dialect", INSTANTS)
def test_a_column_of_an_absolute_time_is_drafted_as_an_instant(
    tmp_path: Path, dialect: str
):
    column, storage = INSTANTS[dialect]
    if dialect == "mysql":
        column = {"precision": None, "scale": None, **column}
    snapshot = contract.write_snapshot(tmp_path, dialect, _timed(column))
    root = cli.project(tmp_path / "new", {"main.pietto": "shape Z:\n    z: Int\n"})
    run = contract.draft(
        root, dialect, "--from", snapshot, "--module", "event.pietto", "--write"
    )
    assert run.code == 0, run.json["errors"]
    assert "    made: Instant | None\n" in run.json["module"]["source"]
    drafted = run.json["contract"]
    made = drafted["sources"][0]["fields"][1]["representation"]
    assert made == {
        "storage": storage,
        "nullable": True,
        "domain": {"kind": "instant"},
    }
    # MySQL shows a TIMESTAMP in the session's time zone: its contract states which.
    zones = [p for p in drafted["environment"] if p["key"] == "session_time_zone"]
    notes = [i for i in run.json["review"] if "session_time_zone" in i["note"]]
    assert [p["value"] for p in zones] == ["+00:00"] * (dialect == "mysql")
    assert [i["detail"] for i in notes] == ["premise_unproven"] * (dialect == "mysql")
    assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_the_note_of_an_absolute_time_under_another_field_names_the_type_to_declare(
    tmp_path: Path, dialect: str
):
    """MySQL calls the column `timestamp`, which reads as the field's own `Timestamp`."""
    column, _ = INSTANTS[dialect]
    column = (
        {"precision": None, "scale": None} | column if dialect == "mysql" else column
    )
    snapshot = contract.write_snapshot(tmp_path, dialect, _timed(column))
    namespace = "tpch" if dialect == "mysql" else "public"
    source = "shape Event:\n    r_regionkey: Int\n    made: Timestamp | None\n"
    source += f'source event: Event = {dialect}.table("{namespace}.event")\n'
    root = cli.project(tmp_path / "project", {"main.pietto": source})
    run = contract.draft(root, dialect, "--from", snapshot, "--write")
    assert run.code == 0, run.json["errors"]
    (note,) = [
        item["note"]
        for item in run.json["review"]
        if item["detail"] == "source_column_type_mismatch"
    ]
    assert note == (
        f"the field is Timestamp; the column is {column['type']}, an Instant: "
        "declare the field Instant"
    )


def test_a_draft_names_a_stated_zone_that_a_mysql_timestamp_does_not_take(
    tmp_path: Path,
):
    column, _ = INSTANTS["mysql"]
    column = {"precision": None, "scale": None} | column
    snapshot = contract.write_snapshot(tmp_path, "mysql", _timed(column))
    source = "shape Event:\n    r_regionkey: Int\n    made: Instant | None\n"
    source += 'source event: Event = mysql.table("tpch.event")\n'
    root = cli.project(tmp_path / "project", {"main.pietto": source})
    drafted = contract.draft(root, "mysql", "--from", snapshot, "--write")
    assert drafted.code == 0, drafted.json["errors"]
    path = root / "contract.json"
    for stated, noted in (("SYSTEM", True), ("+00:00", False)):
        document = drafted.json["contract"]
        for premise in document["environment"]:
            if premise["key"] == "session_time_zone":
                premise["value"] = stated
        path.write_text(json.dumps(document), "utf-8")
        run = contract.draft(
            root, "mysql", "--from", snapshot, "--write", "--replace", "event"
        )
        assert run.code == 0, run.json["errors"]
        zones = [
            premise["value"]
            for premise in run.json["contract"]["environment"]
            if premise["key"] == "session_time_zone"
        ]
        assert zones == [stated]
        notes = [
            item["note"]
            for item in run.json["review"]
            if f"states session_time_zone {stated}" in item["note"]
        ]
        assert len(notes) == noted


def test_a_mysql_datetime_is_an_instant_only_where_the_shape_says_so(tmp_path: Path):
    column = {"type": "datetime(6)", "data_type": "datetime", "datetime_precision": 6}
    column |= {"precision": None, "scale": None}
    snapshot = contract.write_snapshot(tmp_path, "mysql", _timed(column))
    for declared, domain in (("Timestamp", "timestamp"), ("Instant", "instant")):
        source = f"shape Event:\n    r_regionkey: Int\n    made: {declared} | None\n"
        source += 'source event: Event = mysql.table("tpch.event")\n'
        root = cli.project(tmp_path / declared, {"main.pietto": source})
        run = contract.draft(root, "mysql", "--from", snapshot, "--write")
        assert run.code == 0, run.json["errors"]
        made = run.json["contract"]["sources"][0]["fields"][1]["representation"]
        assert made["storage"] == {"kind": "my_datetime", "fractional_seconds": 6}
        assert made["domain"] == {"kind": domain}
        promised = "instant promises that datetime(6) holds a time in UTC"
        notes = [i["note"] for i in run.json["review"]]
        assert (promised in notes) == (declared == "Instant")
        assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize("name", ("duration", "instant"))
def test_a_module_declares_a_table_named_like_a_type_that_gives_way(
    tmp_path: Path, name: str
):
    def renamed(document: dict) -> None:
        public_only(document)
        contract.relation(document, "public", "region")["name"] = name

    root = cli.project(tmp_path, {"main.pietto": "shape Z:\n    z: Int\n"})
    snapshot = contract.write_snapshot(tmp_path, "postgres", renamed)
    run = contract.draft(
        root, "postgres", "--from", snapshot, "--module", "all.pietto", "--write"
    )
    assert run.code == 0, run.json["errors"]
    module = (root / "all.pietto").read_text(encoding="utf-8")
    assert f"source {name}: {name.capitalize()} = " in module
    assert cli.run("check", "--project", str(root)).code == 0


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


@pytest.mark.skipif(os.name == "nt", reason="a limit for the size of a file is POSIX's")
@pytest.mark.parametrize("fails", ["the module", "the contract"])
def test_a_write_that_is_cut_off_leaves_nothing_behind(tmp_path: Path, fails: str):
    import resource

    config = 'schema_version = 2\n\n[sources]\ninclude = ["**/*.pietto"]\n'
    root = cli.project(tmp_path, {}, config)
    # The module holds each column once in a short line, and the contract in a long entry.
    columns = ", ".join(f"column_{i} bigint" for i in range(60))
    dump = tmp_path / "wide.sql"
    dump.write_text(f"CREATE TABLE public.wide ({columns});\n", encoding="utf-8")
    limits = resource.getrlimit(resource.RLIMIT_FSIZE)
    size = 1024 if fails == "the module" else 4096
    resource.setrlimit(resource.RLIMIT_FSIZE, (size, limits[1]))
    try:
        run = contract.draft(
            *(root, "postgres", "--from", dump, "--module", "model/wide.pietto"),
            *("--emission-contract", "contracts/deep/new.json", "--write"),
        )
    finally:
        resource.setrlimit(resource.RLIMIT_FSIZE, limits)
    [error] = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "output_write"), run.text
    named = "model/wide.pietto" if fails == "the module" else "contracts/deep/new.json"
    assert (error["path"], run.json["written"]) == (named, [])
    assert [path.name for path in root.iterdir()] == ["pietto.toml"]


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


PEOPLE = (
    "CREATE TABLE {}users (id {} PRIMARY KEY, part {} NOT NULL, UNIQUE (id, part));\n"
)
ORDERS = (
    "CREATE TABLE {}orders (id {} PRIMARY KEY, user_id {} NOT NULL, part {} NOT NULL, "
)


@pytest.mark.parametrize(
    ("dialect", "keys", "names", "reviewed"),
    [
        (
            "postgres",
            "FOREIGN KEY (user_id) REFERENCES public.users (id), "
            "FOREIGN KEY (user_id) REFERENCES public.users (id)",
            ["OrdersUsers"],
            [],
        ),
        # The order of the columns says nothing, and another key still lengthens the name.
        (
            "postgres",
            "FOREIGN KEY (user_id, part) REFERENCES public.users (id, part), "
            "FOREIGN KEY (part, user_id) REFERENCES public.users (part, id), "
            "FOREIGN KEY (part) REFERENCES public.users (id)",
            ["OrdersUsersPart", "OrdersUsersPartUserId"],
            [],
        ),
        # Two keys over one column that take one name.
        (
            "postgres",
            "FOREIGN KEY (part) REFERENCES public.users (id), "
            "FOREIGN KEY (part) REFERENCES public.users (part)",
            ["OrdersUsersPart", "OrdersUsersPart_2"],
            [],
        ),
        # SQLite resolves a parent in any letters, and one without columns by its primary key.
        (
            "sqlite",
            "FOREIGN KEY (user_id) REFERENCES users (id), "
            "FOREIGN KEY (user_id) REFERENCES Users, "
            "FOREIGN KEY (user_id) REFERENCES USERS (ID)",
            ["OrdersUsers"],
            ["enforced per connection"],
        ),
    ],
)
def test_foreign_keys_that_say_the_same_are_one_relationship(
    tmp_path: Path, dialect: str, keys: str, names: list[str], reviewed: list[str]
):
    schema, kind = ("", "integer") if dialect == "sqlite" else ("public.", "bigint")
    users, orders = (x.format(schema, *[kind] * 3) for x in (PEOPLE, ORDERS))
    path = tmp_path / "dump.sql"
    path.write_text(f"{users}{orders}{keys});\n", encoding="utf-8")
    root = cli.project(tmp_path, BARE)
    options = ("--from", path, "--module", "all.pietto", "--write")
    run = contract.draft(root, dialect, *options)
    assert run.code == 0, run.text
    source = run.json["module"]["source"]
    assert sorted(re.findall(r"^relationship (\w+)", source, re.M)) == names
    notes = [
        i["note"] for i in run.json["review"] if i["detail"] == "relationship_unproven"
    ]
    assert len(notes) == len(reviewed)
    assert all(why in note for why, note in zip(reviewed, notes))
    assert cli.run("check", "--project", root).code == 0


def test_a_relationship_is_proven_by_one_of_its_foreign_keys(tmp_path: Path):
    def twice(valid: bool):
        def change(document: dict) -> None:
            nation = contract.relation(document, "public", "nation")
            key = next(k for k in nation["constraints"] if k["type"] == "f")
            others = [k for k in nation["constraints"] if k["type"] != "f"]
            unproven = {**key, "name": "a_first", "valid": False}
            nation["constraints"] = [*others, unproven, {**key, "valid": valid}]
            document["relations"] = [
                contract.relation(document, "public", "region"),
                nation,
            ]

        return change

    root = cli.project(tmp_path, BARE)
    for valid, count in ((True, 0), (False, 1)):
        snapshot = contract.write_snapshot(tmp_path, "postgres", twice(valid))
        run = contract.draft(
            root, "postgres", "--from", snapshot, "--module", "x.pietto"
        )
        assert run.code == 0, run.text
        source = run.json["module"]["source"]
        assert re.findall(r"^relationship (\w+)", source, re.M) == ["NationRegion"]
        found = [
            i for i in run.json["review"] if i["detail"] == "relationship_unproven"
        ]
        assert len(found) == count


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


@pytest.mark.parametrize("via", ["snapshot", "dump"])
def test_only_an_omitted_sqlite_reference_uses_the_primary_key(
    tmp_path: Path, via: str
):
    def references(document: dict) -> None:
        only(("main", "edge"), ("main", "textpk"))(document)
        edge = contract.relation(document, "main", "edge")
        edge["columns"] = edge["columns"][:2]
        edge["columns"][1].update(name="", type="INTEGER")
        edge["indexes"][0]["columns"] = [""]
        child = contract.relation(document, "main", "textpk")
        child["columns"][2]["type"] = "INTEGER"
        child["foreign_keys"][0]["references"] = {"name": "edge", "column": ""}

    if via == "snapshot":
        path = contract.write_snapshot(tmp_path, "sqlite", references)
    else:
        path = tmp_path / "dump.sql"
        path.write_text(
            'CREATE TABLE edge (id INTEGER PRIMARY KEY, "" INTEGER UNIQUE) STRICT;\n'
            "CREATE TABLE textpk (code TEXT PRIMARY KEY, parent INTEGER REFERENCES edge, "
            'other INTEGER REFERENCES edge("")) STRICT;\n',
            encoding="utf-8",
        )
    root = cli.project(tmp_path, BARE)
    run = contract.draft(root, "sqlite", "--from", path, "--module", "keys.pietto")
    assert run.code == 0, run.text
    joins = re.findall(r"^relationship .*: (.*)$", run.json["module"]["source"], re.M)
    assert joins == ["child.parent == parent.id"]
    assert any(
        i["detail"] == "relationship_unproven" and "no relationship" in i["note"]
        for i in run.json["review"]
    )


@pytest.mark.parametrize("second", [None, ""])
def test_a_composite_sqlite_reference_needs_each_column(
    tmp_path: Path, second: str | None
):
    def pair(document: dict) -> None:
        only(("main", "wr"), ("main", "textpk"))(document)
        child = contract.relation(document, "main", "textpk")
        child["foreign_keys"] = [
            {
                "id": 0,
                "position": i,
                "column": column,
                "references": {"name": "wr", "column": target},
            }
            for i, (column, target) in enumerate([("other", None), ("parent", second)])
        ]

    root = cli.project(tmp_path, BARE)
    path = contract.write_snapshot(tmp_path, "sqlite", pair)
    run = contract.draft(root, "sqlite", "--from", path, "--module", "keys.pietto")
    assert run.code == 0, run.text
    joins = re.findall(r"^relationship .*: (.*)$", run.json["module"]["source"], re.M)
    assert joins == (
        ["child.other == parent.a and child.parent == parent.b"]
        if second is None
        else []
    )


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
    # Two keys that join the same columns are one relationship.
    same = contract.write_snapshot(
        tmp_path, "sqlite", cased("parent", "id"), name="same.json"
    )
    other = cli.project(tmp_path / "same", {"main.pietto": "shape Z:\n    z: Int\n"})
    options = ("--from", same, "--module", "same.pietto", "--write")
    one = contract.draft(other, "sqlite", *options)
    assert one.code == 0, one.text
    source = one.json["module"]["source"]
    assert re.findall(r"^relationship (\w+)", source, re.M) == ["TextpkEdge"]
    assert cli.run("check", "--project", other).code == 0


@pytest.mark.parametrize(
    ("dialect", "fold"),
    [("duckdb", None), ("sqlite", None), ("mysql", 0), ("mysql", 1), ("mysql", 2)],
)
def test_a_constraint_may_spell_its_columns_in_another_letter_case(
    tmp_path: Path, dialect: str, fold: int | None
):
    namespace = "tpch" if dialect == "mysql" else "main"

    def spelled(document: dict) -> None:
        only((namespace, "region"), (namespace, "nation"))(document)
        nation = contract.relation(document, namespace, "nation")
        if dialect == "mysql":
            document["server"]["lower_case_table_names"] = fold
            to = nation["foreign_keys"][0]["references"]
            to["column"] = "R_REGIONKEY"
            if fold:
                to.update(namespace="TPCH", name="Region")
            return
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

    root = cli.project(tmp_path, BARE)
    snapshot = contract.write_snapshot(tmp_path, dialect, spelled)
    options = ("--module", "new.pietto")
    run = contract.draft(root, dialect, "--from", snapshot, *options)
    assert run.code == 0, run.json["errors"]
    source = run.json["module"]["source"]
    assert "    nation_key = unique(n_nationkey)\n" in source
    assert "    region_key = unique(r_regionkey)\n" in source
    assert "child.n_regionkey == parent.r_regionkey\n" in source

    document = json.loads(snapshot.read_text(encoding="utf-8"))
    child, parent = tmp_path / "child.json", tmp_path / "parent.json"
    for file, name in [(child, "nation"), (parent, "region")]:
        table = contract.relation(document, namespace, name)
        file.write_text(
            json.dumps({**document, "relations": [table]}), encoding="utf-8"
        )
    # The same child with and without the parent is still one input fact.
    for a, b in [(child, parent), (parent, child), (child, snapshot)]:
        split = contract.draft(root, dialect, "--from", a, "--from", b, *options)
        assert split.code == 0, split.text
        assert split.json["module"] == run.json["module"]
        assert split.json["review"] == run.json["review"]


@pytest.mark.parametrize("via", ["snapshot", "dump"])
@pytest.mark.parametrize("dialect", ["postgres", "sqlite"])
def test_an_index_that_names_a_column_twice_is_a_key_with_it_once(
    tmp_path: Path, dialect: str, via: str
):
    """PostgreSQL and SQLite take such an index, and `check` no such key."""
    namespace = RELATIONS[dialect]["namespace"]

    def twice(document: dict) -> None:
        only((namespace, "region"))(document)
        columns = ["r_name", "r_regionkey", "r_name"]
        region = contract.relation(document, namespace, "region")
        if dialect == "postgres":
            index = {"valid": True, "partial": False, "expressions": False}
            region["unique_indexes"] = [{**index, "name": "twice", "columns": columns}]
        else:
            index = {"unique": 1, "origin": "c", "partial": 0}
            region["indexes"] = [{**index, "name": "twice", "columns": columns}]

    if via == "snapshot":
        path = contract.write_snapshot(tmp_path, dialect, twice)
    else:
        table, name = (
            ("public.region", "r_name")
            if dialect == "postgres"
            else ("region", "R_Name")
        )
        path = tmp_path / "dump.sql"
        path.write_text(
            f"CREATE TABLE {table} (r_regionkey bigint NOT NULL, r_name text NOT NULL);\n"
            f"CREATE UNIQUE INDEX twice ON {table} (r_name, r_regionkey, {name} DESC);\n",
            encoding="utf-8",
        )
    root = cli.project(tmp_path, BARE)
    run = contract.draft(
        root, dialect, "--from", path, "--module", "keys.pietto", "--write"
    )
    assert run.code == 0, run.text
    source = run.json["module"]["source"]
    assert "    twice = unique(r_name, r_regionkey)\n" in source
    checked = cli.run("check", "--project", root)
    assert checked.code == 0, checked.text


@pytest.mark.parametrize(
    ("dialect", "fold", "ambiguous"),
    [
        ("sqlite", None, True),
        ("mysql", 1, True),
        ("mysql", 2, True),
        ("mysql", 0, False),
        ("postgres", None, False),
    ],
)
def test_a_foreign_key_needs_one_parent_across_inputs(
    tmp_path: Path, dialect: str, fold: int | None, ambiguous: bool
):
    namespace = RELATIONS[dialect]["namespace"]

    def tables(document: dict) -> None:
        only((namespace, "region"), (namespace, "nation"))(document)
        if dialect == "mysql":
            document["server"]["lower_case_table_names"] = fold
        if dialect == "sqlite":
            nation = contract.relation(document, namespace, "nation")
            to = {"name": "region", "column": "r_regionkey"}
            nation["foreign_keys"] = [
                {"id": 0, "position": 0, "column": "n_regionkey", "references": to}
            ]

    def twin(document: dict) -> None:
        tables(document)
        only((namespace, "region"))(document)
        document["relations"][0]["name"] = "REGION"

    root = cli.project(tmp_path, BARE)
    first = contract.write_snapshot(tmp_path, dialect, tables)
    second = contract.write_snapshot(tmp_path, dialect, twin, name="twin.json")
    run = contract.draft(
        root, dialect, "--from", first, "--from", second, "--module", "new.pietto"
    )
    assert run.code == 0, run.text
    source = run.json["module"]["source"]
    if ambiguous:
        assert not re.search(r"^relationship ", source, re.M)
        assert any(
            i["detail"] == "relationship_unproven"
            and "matches more than one relation" in i["note"]
            for i in run.json["review"]
        )
    else:
        assert "parent: Region): child.n_regionkey == parent.r_regionkey\n" in source


@pytest.mark.parametrize("side", ["child", "parent", "postgres"])
def test_a_foreign_key_needs_one_matching_column(tmp_path: Path, side: str):
    dialect = "postgres" if side == "postgres" else "mysql"
    namespace = RELATIONS[dialect]["namespace"]

    def columns(document: dict) -> None:
        only((namespace, "region"), (namespace, "nation"))(document)
        nation = contract.relation(document, namespace, "nation")
        if dialect == "postgres":
            key = next(k for k in nation["constraints"] if k["type"] == "f")
            key["references"]["columns"] = ["R_REGIONKEY"]
            return
        table = (
            nation
            if side == "child"
            else contract.relation(document, namespace, "region")
        )
        name = "n_regionkey" if side == "child" else "r_regionkey"
        column = next(c for c in table["columns"] if c["name"] == name)
        table["columns"].append({**column, "name": name.upper(), "ordinal": 5})

    root = cli.project(tmp_path, BARE)
    path = contract.write_snapshot(tmp_path, dialect, columns)
    run = contract.draft(root, dialect, "--from", path, "--module", "new.pietto")
    assert run.code == 0, run.text
    assert not re.search(r"^relationship ", run.json["module"]["source"], re.M)
    assert any(i["detail"] == "relationship_unproven" for i in run.json["review"])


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


def test_sqlite_file_reads_views_and_plain_tables(tmp_path: Path):
    root = cli.project(tmp_path, {"main.pietto": SQLITE_SOURCES})
    snapshot = contract.write_snapshot(tmp_path, "sqlite")
    run = contract.draft(root, "sqlite", "--from", snapshot)
    assert run.code == 0
    entries = [s["selector"]["name"] for s in run.json["contract"]["sources"]]
    assert entries == ["edge", "loose", "v_edge"]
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
    ]
    rests = "main.v_edge is a view; row_domain_matches and read_only_object rest on its definition"
    assert rests in [i["note"] for i in run.json["review"]]


def test_a_field_reads_a_column_that_a_sqlite_view_computes(tmp_path: Path):
    """SQLite states no type for `total`, `BLOB` for `label`, whose arms have two types, and `NUM`
    for a CAST to REAL in both arms of a UNION."""
    types = {"id": "INTEGER", "total": "", "label": "BLOB", "price": "", "at": "NUM"}
    types["rate"] = "NUM"

    def with_view(document: dict[str, Any]) -> None:
        columns = [
            {"ordinal": i, "name": name, "type": declared, "not_null": 0}
            | {"primary_key_position": 0, "hidden": 0}
            for i, (name, declared) in enumerate(types.items(), 1)
        ]
        view = {"namespace": "main", "name": "sums", "kind": "view", "strict": 0}
        view |= {"without_rowid": 0, "columns": columns}
        document["relations"].append(view | {"indexes": [], "foreign_keys": []})

    snapshot = contract.write_snapshot(tmp_path, "sqlite", with_view)
    fields = "id: Int\n    total: Int | None\n    label: Text | None\n    price: Decimal(9, 2)\n"
    fields += "    at: Text\n    rate: Float\n"
    source = f'shape Sum:\n    {fields}\nsource sums: Sum = sqlite.table("sums")\n'
    root = cli.project(tmp_path, {"main.pietto": source})
    run = contract.draft(root, "sqlite", "--from", snapshot)
    assert run.code == 0, run.json["errors"]
    entry = run.json["contract"]["sources"][0]
    kinds = {f["name"]: f["representation"]["storage"]["kind"] for f in entry["fields"]}
    assert kinds == {
        "id": "sqlite_integer",
        "total": "sqlite_integer",
        "label": "sqlite_text",
        "rate": "sqlite_real",
    }
    notes = {i["field"]: i["note"] for i in run.json["review"] if i["field"]}
    assert "write the storage of a Decimal field in the contract" in notes["price"]
    assert "for which SQLite states NUM, as for a CAST to REAL" in notes["at"]
    assert "one of the types Date, Timestamp, Instant, Bool, Int, Float" in notes["at"]
    assert ("source_null_unproven", "sums", "id") in contract.details(
        run.json["review"]
    )
    # Any of the three storages of a Decimal can stand over it, and `sqlite_file` checks the values.
    for storage in ("integer", "text", "real"):
        price = {"storage": {"kind": f"sqlite_decimal_{storage}"}, "nullable": False}
        price["domain"] = {"kind": "decimal", "precision": 9, "scale": 2}
        written = {"ordinal": 3, "name": "price", "column": "price"}
        written["representation"] = price
        document = run.json["contract"]
        document["sources"][0]["fields"] = [*entry["fields"][:3], written]
        (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
        checked = contract.check(root, snapshot, "--format", "json")
        found = [i for i in checked.json["findings"] if i["field"] == "price"]
        assert [i["detail"] for i in found] == ["source_null_unproven"]
    # A new shape has a field for a column whose type SQLite states.
    empty = cli.project(tmp_path / "new", {"main.pietto": "shape Z:\n    z: Int\n"})
    new = contract.draft(empty, "sqlite", "--from", snapshot, "--module", "m.pietto")
    assert "shape Sums:\n    id: Int | None\n\n" in new.json["module"]["source"] + "\n"


def test_a_decimal_field_takes_the_storage_of_its_sqlite_column(tmp_path: Path):
    """The digits are the shape's: the declared type says only how the file can keep them."""
    source = """shape Edge:
    i: Decimal(18, 2)
    k: Decimal(18, 2)
    r: Decimal(15, 2)
    n: Decimal(19, 2)

source edge: Edge = sqlite.table("edge")
"""
    root = cli.project(tmp_path, {"main.pietto": source})
    snapshot = contract.write_snapshot(tmp_path, "sqlite")
    run = contract.draft(root, "sqlite", "--from", snapshot)
    assert run.code == 0, run.json["errors"]
    fields = run.json["contract"]["sources"][0]["fields"]
    assert {f["name"]: f["representation"]["storage"]["kind"] for f in fields} == {
        "i": "sqlite_decimal_integer",
        "k": "sqlite_decimal_text",
        "r": "sqlite_decimal_real",
    }
    domain = {"kind": "decimal", "precision": 18, "scale": 2}
    assert fields[0]["representation"]["domain"] == domain
    notes = {
        i["field"]: i["note"]
        for i in run.json["review"]
        if i["detail"] == "source_domain_unproven"
    }
    assert notes == {
        "i": "decimal(18, 2) promises that INT holds each value times 10^2 as an integer",
        "k": "decimal(18, 2) promises that TEXT holds each value as text with exactly 2 "
        "decimal places",
        "r": "decimal(15, 2) promises that REAL holds the binary64 nearest to each value",
    }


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
        ("gen", "source_columns_mismatch"),
        ("filtered", "source_object_mismatch"),
        ("expr", "source_object_mismatch"),
    }
    # `loose` is not STRICT. SQLite turns the text of a number in NUMERIC into the number.
    assert (
        "shape Loose:\n    id: Int\n    v: Text | None\n    dt: Date | None\n"
        "    b: Bool | None\n    loose_key = unique(id)\n"
    ) in source
    left = {
        i["column"]: i["note"]
        for i in run.json["review"]
        if i["relation"] and i["relation"]["name"] == "loose" and "leaves" in i["note"]
    }
    assert left == {
        "nu": "a column declared NUMERIC is read only by a field of one of the types Date, "
        "Timestamp, Instant, Bool, Int, since SQLite can turn a text such as '10.10' into the number "
        "10.1 there; "
        "the shape leaves it out",
        "untyped": "a column without a type is read only by a field of one of the types "
        "Bytes, UUID; the shape leaves it out",
    }
    for name, shape in [
        ("gen", "Gen"),
        ("filtered", "Filtered"),
        ("expr", "Expr"),
    ]:
        assert f"shape {shape}:" not in source and name not in entries
    assert "shape VEdge:\n    id: Int | None\n    k: Text | None\n" in source
    assert "v_edge" in entries
    assert "shape Textpk:" in source and "textpk" in entries
    # The fixture's REFERENCES Edge names main.edge: SQLite resolves it without letter case.
    assert (
        "relationship TextpkEdge(child: Textpk, parent: Edge): child.parent == parent.id\n"
    ) in source
