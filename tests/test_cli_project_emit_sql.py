"""Installed Project emit-SQL: explicit contract input, public output, legacy compatibility.

Every positive document below is produced by the public command over an
ordinary authored project and is compared byte-for-byte with the installed
API pipeline's artifact for the same source, contract and policy; the data-only
public decoder is the only reader of command output. Real-filesystem checks
(symlinks, hard links, FIFOs, oversize files, atomic replacement) run against
real files; injected I/O faults are labelled as stubs. Installed-console and
native-target evidence live in the package smoke and the target facility.
"""

from __future__ import annotations

import contextlib
import errno
import io
import json
import os
import re
import shutil
import stat
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

from _pietto_repo_examples import guide_commands
import _pietto_sql_check_project as checks_model
import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission as probe
import _pietto_sql_emission_parameters as emission_parameters
import _pietto_sql_emission_public as emission_public
import _pietto_sql_sqlite as sqlite
from pietto import cli
import _pietto_project_package as package_tree
from _pietto_cli_public import invalid_kind, run as public_run

REPO_ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("postgres", "mysql")
# Where batch directory output is published: Linux by descriptor, Windows by
# path (owner-only os.mkdir, CPython 3.12.4 and later).
BATCH_PUBLICATION = sys.platform in ("linux", "win32")
SENTINEL = "SECRET_SENTINEL_9f3a"
# WHERE conditions past PostgreSQL's realization depth (326 expression
# levels) and within the analysis' (450).
PLANNED_DEPTH = 340
LEGACY_INPUT = (
    REPO_ROOT / "tests/fixtures/postgres/compatibility_ordering_metadata.pietto"
)
LEGACY_GOLDEN = (
    REPO_ROOT / "tests/fixtures/golden/emit_sql_compatibility_ordering_metadata.sql"
)
MYSQL_LEGACY_INPUT = (
    REPO_ROOT / "tests/fixtures/mysql/compatibility_ordering_metadata.pietto"
)


def run(argv: list[str]) -> tuple[int, bytes, str]:
    out = io.TextIOWrapper(io.BytesIO(), encoding="utf-8", newline="")
    err = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cli.main(list(argv))
    out.flush()
    return code, out.buffer.getvalue(), err.getvalue()


def project(
    tmp_path: Path,
    target: str,
    case: str = "G_emission_table_bag",
    variant: str = "bag",
    name: str = "project",
) -> tuple[Path, dict[str, Any]]:
    item = probe.fixture(target, case, variant)
    root = tmp_path / name
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    return root, item


def argv(root: Path | str, target: str, kind: str = "table", **extra: str) -> list[str]:
    result = [
        "emit-sql",
        "--project",
        str(root),
        "--module",
        "main.pietto",
        "--kind",
        kind,
        "--name",
        "result",
        "--dialect",
        target,
        "--emission-contract",
        "contract.json",
    ]
    if "emission_contract" in extra:
        result[12] = extra.pop("emission_contract")
    for key, value in extra.items():
        result += ["--" + key.replace("_", "-"), value]
    return result


def api_bytes(tmp_path: Path, item: dict[str, Any], policy: str | None = None) -> bytes:
    """The same source, contract and policy emitted afresh from another root."""
    root = tmp_path / "api"
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    kind = re.search(
        r"^(table|query) result\b",
        (root / "main.pietto").read_text(encoding="utf-8"),
        re.M,
    )
    assert kind is not None
    literal = {"preserve_literals": "preserve", "bind_safe_literals": "bind-safe"}
    target = json.loads(item["contract"])["target"]["family"]
    arguments = argv(root, target, kind=kind.group(1))
    arguments += ["--literal-policy", literal[policy or item["policy"]]]
    return run(arguments)[1]


def batch_argv(root: Path | str, target: str, **extra: str) -> list[str]:
    arguments = argv(root, target)
    for option in ("--module", "--kind", "--name"):
        index = arguments.index(option)
        del arguments[index : index + 2]
    arguments.append("--all")
    for key, value in extra.items():
        arguments += ["--" + key.replace("_", "-"), value]
    return arguments


@pytest.mark.parametrize("batch", [False, True])
def test_session_reopens_inputs_flushes_and_recovers(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, batch: bool
) -> None:
    root, _ = project(tmp_path, "postgres")
    args = (batch_argv if batch else argv)(root, "postgres", format="json")
    contract = root / "contract.json"
    source = root / "main.pietto"
    original = source.read_bytes()
    valid = contract.read_bytes()
    expected = bytearray()

    class Requests:
        def __init__(self) -> None:
            self.buffer = self
            self.frames = iter(
                [
                    (original, valid),
                    (original, valid),
                    (original.replace(b"result", b"absent"), valid),
                    (b"query broken:\n", valid),
                    (original, b"{}"),
                    (original, valid),
                ]
            )

        def readline(self, size: int) -> bytes:
            # The caller can wait for a response before editing the next input.
            buffer = sys.stdout.buffer
            assert isinstance(buffer, io.BytesIO) and buffer.getvalue() == expected
            frame = next(self.frames, None)
            if frame is None:
                return b""
            text, data = frame
            if source.read_bytes() != text:
                source.write_bytes(text)
            if contract.read_bytes() != data:
                contract.write_bytes(data)
            _, document, err = run(args)
            assert not err and len(document.splitlines()) == 1
            expected.extend(document)
            return b"compile\r\n" if data == valid else b"compile\n"

    monkeypatch.setattr(sys, "stdin", Requests())
    assert run([*args, "--session"]) == (0, bytes(expected), "")
    assert len(expected.splitlines()) == 6


def test_session_rejects_output_stdin_requests_and_malformed_frames(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root, _ = project(tmp_path, "postgres")
    args = argv(root, "postgres")
    json_args = [*args, "--format", "json"]
    request = [*batch_argv(root, "postgres")[:-1], "--request", "-", "--format", "json"]
    target = tmp_path / "absent"
    for invalid in (
        args,
        [*args, "--format", "text"],
        [*json_args, "--output", str(target)],
        [*json_args, "--session"],
        request,
    ):
        code, out, err = run([*invalid, "--session"])
        assert code == 2 and "--session" in (out.decode() + err)
    assert not target.exists()
    for line in (b"compile", b"\n", b"other\n", b"compile --all\n", b"x" * 100):
        stream = io.TextIOWrapper(io.BytesIO(line))
        monkeypatch.setattr(sys, "stdin", stream)
        code, out, err = run([*json_args, "--session"])
        assert code == 2 and not out and "expected a compile line" in err
        assert stream.buffer.tell() <= 10


def batch_document(data: bytes) -> dict[str, Any]:
    document = emission_public.decode_batch_public(data)
    for index, item in enumerate(document["items"]):
        assert item["path"] == f"artifacts/{index:06d}.json"
    return document


def batch_project(tmp_path: Path, target: str) -> tuple[Path, dict[str, Any]]:
    root, item = project(tmp_path, target, name="batch-project")
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8")
        + "\nquery selected:\n    from rows\n    select:\n        selected_id = id\n",
        encoding="utf-8",
    )
    return root, item


def failure(out: bytes) -> dict[str, Any]:
    document = emission_public.decode_public(out)
    assert document["status"] != "VERIFIED" and document["artifact"] is None
    for key in ("sql", "fixed_values", "parameter_uses", "columns", "ranges"):
        assert key not in document
    return document


def kinds(out: bytes) -> list[tuple[str, str | None]]:
    return [(e["kind"], e["path"]) for e in failure(out)["cli_errors"]]


def open_descriptors() -> int:
    return len(os.listdir("/proc/self/fd")) if os.path.isdir("/proc/self/fd") else 0


# --- dispatch, defaults and legacy precedence -----------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_project_default_json_preserve_is_the_installed_api_artifact(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target)
    code, out, err = run(argv(root, target))
    assert (code, err) == (0, "")
    assert out == api_bytes(tmp_path, item)
    assert out.endswith(b"\n") and out.count(b"\n") == 1
    document = emission_public.decode_public(out)
    assert document["status"] == "VERIFIED"
    assert document["request"]["literal_policy"] == "preserve_literals"
    assert document["request"]["owner"] == {
        "module": "main.pietto",
        "kind": "table",
        "name": "result",
    }
    assert document["target"] == {
        "family": target,
        "release": "18.7" if target == "postgres" else "8.4.13",
        "environment": json.loads(item["contract"])["environment"],
    }
    # Explicit spellings, option order and `--` select the same document.
    for spelling in (
        ["emit-sql", f"--project={root}", "--emission-contract=contract.json"]
        + argv(root, target)[3:11],
        argv(root, target)[:1]
        + argv(root, target)[3:]
        + argv(root, target)[1:3]
        + ["--"],
        argv(root, target, format="json", literal_policy="preserve"),
    ):
        assert run(spelling) == (0, out, "")


@pytest.mark.parametrize("target", TARGETS)
def test_project_batch_emission_reuses_each_single_document_once(
    tmp_path: Path, target: str
) -> None:
    root, fixture = batch_project(tmp_path, target)
    contract = json.loads(fixture["contract"])
    code, out, err = run(batch_argv(root, target))
    assert (code, err) == (0, "")
    batch = batch_document(out)
    assert batch["status"] == "VERIFIED" and batch["failure"] is None
    assert [item["owner"] for item in batch["items"]] == [
        {"module": "main.pietto", "kind": "table", "name": "result"},
        {"module": "main.pietto", "kind": "query", "name": "selected"},
    ]
    for item in batch["items"]:
        assert item["document"]["request"]["contract"] == contract
        assert item["document"]["target"]["environment"] == contract["environment"]
        arguments = argv(root, target, item["owner"]["kind"])
        for key in ("module", "name"):
            arguments[arguments.index("--" + key) + 1] = item["owner"][key]
        single = run(arguments)
        assert single[0:3:2] == (0, "")
        assert single[1] == probe.encoded(item["document"])


@pytest.mark.skipif(
    not BATCH_PUBLICATION, reason="Linux or Windows publication required"
)
@pytest.mark.parametrize("target", TARGETS)
def test_project_batch_output_directory_has_artifacts_before_its_manifest(
    tmp_path: Path, target: str
) -> None:
    root, _ = batch_project(tmp_path, target)
    output = tmp_path / "batch"
    code, out, err = run(batch_argv(root, target, output=str(output)))
    assert (code, err) == (0, "")
    batch = batch_document(out)
    assert (output / "manifest.json").read_bytes() == out
    assert [path.name for path in sorted((output / "artifacts").iterdir())] == [
        item["path"].removeprefix("artifacts/") for item in batch["items"]
    ]
    for item in batch["items"]:
        assert (output / item["path"]).read_bytes() == probe.encoded(item["document"])
    code, repeat, err = run(batch_argv(root, target, output=str(output)))
    assert (code, err) == (2, "")
    assert batch_document(repeat)["items"] == []


def test_project_batch_selector_zero_match_is_input_rejected(tmp_path: Path) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    code, out, err = run(batch_argv(root, "postgres", name="missing"))
    assert (code, err) == (2, "")
    document = batch_document(out)
    assert document["status"] == "INPUT_REJECTED" and document["items"] == []


@pytest.mark.parametrize("case", ("missing_contract", "unknown_option"))
def test_project_batch_usage_errors_keep_the_batch_envelope(
    tmp_path: Path, case: str
) -> None:
    # A usage failure reads no project, so an absent root is never reported.
    root = tmp_path / "absent"
    arguments = batch_argv(root, "postgres")
    if case == "missing_contract":
        position = arguments.index("--emission-contract")
        del arguments[position : position + 2]
    else:
        arguments.append("--not-an-option")
    code, out, err = run(arguments)
    document = batch_document(out)
    assert (code, err) == (2, "")
    assert document["status"] == "INPUT_REJECTED" and document["items"] == []
    assert document["failure"]["cli_errors"][0]["kind"] == "usage"
    code, out, err = run([*arguments, "--format", "text"])
    assert (code, out) == (2, b"")
    assert err.startswith("usage: pietto emit-sql")
    assert not root.exists()


def test_batch_help_is_explicit_and_does_not_change_single_help() -> None:
    code, single, error = run(["emit-sql", "--project", "not-opened", "--help"])
    assert (code, error) == (0, "")
    assert b"--all" not in single and b"[--output FILE | --session]" in single
    assert b"[--statistics JSON] [--index-advice]" in single
    code, batch, error = run(["emit-sql", "--project", "not-opened", "--all", "--help"])
    assert (code, error) == (0, "")
    assert b"--all" in batch and b"[--output DIR | --session]" in batch
    assert b"--statistics" not in batch and b"--index-advice" not in batch
    assert b"[--module LOGICAL_MODULE]" in batch


def test_all_without_project_keeps_the_legacy_emit_route() -> None:
    code, out, err = run(
        ["emit-sql", "not-opened.pietto", "--all", "--dialect", "postgres"]
    )
    assert (code, out) == (2, b"")
    assert "unrecognized arguments: --all" in err


def test_project_batch_common_semantic_failure_and_text_keep_existing_streams(
    tmp_path: Path,
) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8")
        + "\nquery invalid:\n    from result\n    select:\n        missing\n",
        encoding="utf-8",
    )
    code, out, err = run(batch_argv(root, "postgres"))
    assert (code, err) == (1, "")
    document = batch_document(out)
    assert document["status"] == "BLOCKED" and document["items"] == []
    assert document["failure"]["status"] == "BLOCKED"
    code, out, err = run(batch_argv(root, "postgres", format="text"))
    assert code == 1 and out == b""
    assert err.startswith("pietto.sql-emission.v1 BLOCKED\n")


def test_an_unimported_broken_module_blocks_every_owner_until_excluded(
    tmp_path: Path,
) -> None:
    """A semantic error in a selected module that no module imports blocks
    every owner of the project, and `[sources].exclude` lifts it."""
    root, _ = batch_project(tmp_path, "postgres")
    (root / "scratch.pietto").write_text(
        "query broken:\n    from missing_rows\n    select:\n        id\n",
        encoding="utf-8",
    )
    code, out, err = run(argv(root, "postgres"))
    assert (code, err) == (1, "")
    document = failure(out)
    assert document["status"] == "BLOCKED" and document["blockers"] == []
    assert {item["location"]["path"] for item in document["diagnostics"]} == {
        "scratch.pietto"
    }
    code, out, err = run(batch_argv(root, "postgres"))
    batch = batch_document(out)
    assert (code, err, batch["status"], batch["items"]) == (1, "", "BLOCKED", [])
    assert batch["failure"]["diagnostics"] == document["diagnostics"]
    (root / "pietto.toml").write_text(probe.CONFIG + 'exclude = ["scratch.pietto"]\n')
    code, out, err = run(batch_argv(root, "postgres"))
    assert (code, err, batch_document(out)["status"]) == (0, "", "VERIFIED")


_HALVED = (
    "shape Order:\n    id: Int\n    n: Int\n    order_key = unique(id)\n"
    "    half = check(n / 2 < 100)\n\n"
)


def _halves(root: Path, modules: dict[str, str], source: str) -> Path:
    """A project over `source` orders of `modules`, with its contract."""
    fields = {"id": "Int", "n": "Int"}
    described = checks_model.source("postgres", source, "orders", fields)
    return checks_model.write(
        root, modules, checks_model.contract("postgres", described)
    )


def _listed(document: dict[str, Any]) -> list[tuple[str, int]]:
    """The place of each warning in `document`, all of them of one division."""
    assert {item["code"] for item in document["diagnostics"]} <= {"PIE-S2106"}
    return [
        (item["location"]["path"], item["location"]["line"])
        for item in document["diagnostics"]
    ]


def test_a_document_lists_the_warnings_of_what_its_statement_reads(
    tmp_path: Path,
) -> None:
    shop = _HALVED + (
        'source orders: Order = postgres.table("app.orders")\n\n'
        "def part(x: Int, y: Int) -> Int | None:\n    return x / y\n\n"
        "query recent:\n    from orders\n    select id, r = n / id\n\n"
        "query spare:\n    from orders\n    select id, r = n / id\n\n"
        "check halves:\n    from recent\n    ensure r > 1\n\n"
        "export source orders, def part, query recent\n"
    )
    main = (
        'from "package:example/model/shop.pietto" import source orders, def part, '
        "query recent\n\n"
        "query read:\n    from recent\n    select id, r = r / 2, s = part(id, 3)\n\n"
        "query aside:\n    let kept:\n        from orders\n"
        "        select id, r = n / 2\n    from kept\n    select id, r\n\n"
        "query refused:\n    from recent\n    let k = r / 3\n"
        "    select r = lag(k) ignore nulls window(order by id)\n"
    )
    lib = "deps/model/shop.pietto"
    root = _halves(tmp_path, {"main.pietto": main}, lib)
    package_tree._write_package_tree(
        root,
        package_tree._TreePackage(
            "deps/model", "model", (("shop.pietto", shop.encode()),)
        ),
        package_tree._TreePackage(
            ".", "root", (("main.pietto", main.encode()),), ("deps/model",)
        ),
    )
    everywhere = [(lib, 10)]
    expected = {
        "read": [*everywhere, (lib, 14), ("main.pietto", 5)],
        "aside": [*everywhere, ("main.pietto", 10)],
        "refused": [*everywhere, (lib, 14), ("main.pietto", 16)],
    }
    code, out, _ = run(batch_argv(root, "postgres"))
    items = batch_document(out)["items"]
    text = run(batch_argv(root, "postgres", format="text"))

    def rule(module: str, name: str) -> list[tuple[str, int]]:
        result = public_run(
            *(
                "emit-sql",
                "--project",
                root,
                "--dialect",
                "postgres",
                "--kind",
                "check",
            ),
            *("--module", module, "--name", name, "--format", "json"),
            *("--emission-contract", "contract.json"),
        )
        assert result.json["status"] == "VERIFIED"
        return _listed(result.json)

    assert code == 1
    for item in items:
        document = dict(item["document"])
        document["diagnostics"] = [
            found for found in document["diagnostics"] if found["code"] != "PIE-S2385"
        ]
        assert _listed(document) == expected[item["owner"]["name"]]
    # A warning in the dependency's other query stands in no document, and one in a data rule
    # in those of the rule: `check` and `explain` list all.
    for command in ("check", "explain"):
        whole = public_run(command, "--project", root, "--format", "json").json
        places = {
            (item["location"]["path"], item["location"]["line"])
            for item in whole["diagnostics"]
            if item["code"] == "PIE-S2106"
        }
        rules = {(lib, 5), (lib, 18)}
        assert places == {*sum(expected.values(), []), *rules}, command
    assert (text[1] + text[2].encode()).count(b"main.pietto:10:") == 1
    assert rule(lib, "orders.half") == [(lib, 5), *everywhere]
    assert rule(lib, "halves") == [*everywhere, (lib, 14)]
    assert rule("main.pietto", "read") == expected["read"]


@pytest.mark.parametrize("form", ["queries", "chain", "rules"])
def test_a_batch_grows_with_its_statements_and_not_with_its_warnings(
    tmp_path: Path, form: str
) -> None:
    # Each document of a chain holds the SQL of all the queries before it.
    count = 60 if form == "chain" else 470
    chain, rules = form == "chain", form == "rules"

    def emitted(operator: str) -> tuple[int, int]:
        queries = "".join(
            f"check c{at}:\n    from orders\n    ensure n {operator} 2 > {at}\n\n"
            if rules
            else f"query q{at}:\n    from {f'q{at - 1}' if chain and at else 'orders'}\n"
            f"    select id, n, r = n {operator} 2\n\n"
            for at in range(count)
        )
        source = 'source orders: Order = postgres.table("app.orders")\n\n'
        text = _HALVED.replace("n / 2 < 100", "n < 100") + source + queries
        root = _halves(
            tmp_path / ("div" if operator == "/" else "times"),
            {"main.pietto": text},
            "main.pietto",
        )
        kind = {"kind": "check"} if rules else {}
        code, out, _ = run(batch_argv(root, "postgres", **kind))
        return code, len(out)

    code, size = emitted("/")
    assert code == 0
    # At most one warning for each query whose SQL a document holds, or for its rule, whose
    # document is shorter.
    assert size < emitted("*")[1] * (1.25 if rules else 1.1)


def test_project_batch_keeps_each_owner_outcome_when_one_is_blocked(
    tmp_path: Path,
) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8")
        + "\nquery blocked:\n    from result\n    select:\n        record_id\n",
        encoding="utf-8",
    )
    code, out, err = run(batch_argv(root, "postgres"))
    document = batch_document(out)
    assert (code, err, document["status"], document["failure"]) == (
        1,
        "",
        "BLOCKED",
        None,
    )
    assert [item["document"]["status"] for item in document["items"]] == [
        "VERIFIED",
        "VERIFIED",
        "BLOCKED",
    ]


# --- the Windows path writer; elsewhere its Windows calls are simulated -------


def listing(directory: Path) -> list[str]:
    return sorted(
        path.relative_to(directory).as_posix() for path in directory.rglob("*")
    )


@pytest.mark.parametrize("name", ("U1_cross", "U2_inner_true", "U4_left_true"))
def test_batch_preserves_public_unnest_documents(tmp_path, name):
    from _pietto_execution_api import write_nested_unnest

    root = write_nested_unnest(tmp_path / "project", name)
    single_arguments = argv(root, "postgres", kind="query")
    code, single, error = run(single_arguments)
    assert (code, error) == (0, "")
    code, data, error = run([*single_arguments, "--all"])
    assert (code, error) == (0, "")
    items = batch_document(data)["items"]
    assert len(items) == 1 and probe.encoded(items[0]["document"]) == single
    if BATCH_PUBLICATION:
        output = tmp_path / "batch"
        assert run([*single_arguments, "--all", "--output", str(output)])[0] == 0
        assert (output / "artifacts/000000.json").read_bytes() == single
    damaged = json.loads(data)
    damaged["items"][0]["document"]["request"]["owner"]["name"] = "foreign"
    with pytest.raises(ValueError):
        emission_public.decode_batch_public(probe.encoded(damaged))


def test_batch_owner_recursion_keeps_later_owners_and_single_diagnostic(tmp_path):
    root, _ = batch_project(tmp_path, "postgres")
    main = root / "main.pietto"
    source = main.read_text(encoding="utf-8").split("table result:", 1)[0]
    deep = " and ".join(["id == 1"] * PLANNED_DEPTH)
    main.write_text(
        source
        + f"table result:\n    from rows\n    where {deep}\n    select:\n        id\n"
        + "\nquery selected:\n    from rows\n    select:\n        selected_id = id\n",
        encoding="utf-8",
    )
    code, single, error = run(argv(root, "postgres"))
    assert (code, error) == (1, "")
    code, data, error = run(batch_argv(root, "postgres"))
    assert (code, error) == (1, "")
    items = batch_document(data)["items"]
    assert [item["document"]["status"] for item in items] == ["BLOCKED", "VERIFIED"]
    assert probe.encoded(items[0]["document"]) == single
    assert items[0]["document"]["diagnostics"][0]["code"] == "PIE-S2006"


def test_strict_batch_reader_rejects_oversize_before_parsing():
    with pytest.raises(ValueError):
        emission_public.decode_batch_public(b" " * (64 * 1024 * 1024 + 1))


def test_strict_batch_reader_rejects_a_duplicate_owner(tmp_path: Path) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    _, data, _ = run(batch_argv(root, "postgres"))
    document = batch_document(data)
    duplicate = dict(document["items"][0])
    duplicate["path"] = f"artifacts/{len(document['items']):06d}.json"
    document["items"].append(duplicate)
    with pytest.raises(ValueError, match="invalid batch public emission document"):
        emission_public.decode_batch_public(
            json.dumps(document, sort_keys=True, separators=(",", ":")).encode() + b"\n"
        )


def test_legacy_single_file_forms_are_unchanged(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    code, out, err = run(["emit-sql", str(LEGACY_INPUT), "--dialect", "postgres"])
    assert (code, err) == (0, "") and out == LEGACY_GOLDEN.read_bytes()
    code, out, err = run(
        ["emit-sql", str(MYSQL_LEGACY_INPUT), "--dialect", "mysql", "--format", "json"]
    )
    document = json.loads(out)
    assert code == 0 and document["schema_version"] == 1
    assert document["command"] == "emit-sql" and document["ok"] is True
    assert set(document) == {
        "schema_version",
        "command",
        "ok",
        "path",
        "dialect",
        "diagnostics",
        "cli_errors",
        "artifacts",
        "output",
    }
    output = tmp_path / "legacy.sql"
    code, out, err = run(
        [
            "emit-sql",
            str(LEGACY_INPUT),
            "--dialect",
            "postgres",
            "--output",
            str(output),
        ]
    )
    assert (code, out, err) == (0, b"", "")
    assert output.read_bytes() == LEGACY_GOLDEN.read_bytes()
    # A positional value that merely contains an option-like string is legacy.
    code, out, err = run(["emit-sql", "--dialect", "postgres", "--", "--project"])
    assert code == 2 and out == b"" and err.startswith("--project: error:")
    code, out, err = run(
        ["emit-sql", str(LEGACY_INPUT), "--dialect", "postgres", "--module", "x"]
    )
    assert code == 2 and out == b"" and "unrecognized arguments" in err
    # A file has the default rule set and the authored form; v1 is a project's.
    single = ["emit-sql", str(LEGACY_INPUT), "--dialect", "postgres", "--rewrite-rules"]
    assert run([*single, "off"]) == run([*single, "v2"]) == run(single[:-1])
    code, out, err = run([*single, "v1", "--format", "json"])
    assert code == 2 and not err
    [error] = json.loads(out)["cli_errors"]
    assert error["kind"] == "usage" and "invalid choice: 'v1'" in error["message"]
    code, out, err = run(["emit-sql", "missing.pietto", "--dialect", "sqlite"])
    assert code == 2 and out == b""
    # argparse wraps help to COLUMNS and may break inside a hyphenated option.
    monkeypatch.setenv("COLUMNS", "80")
    assert run(["emit-sql", "--help"])[0] == 0
    help_text = b" ".join(run(["emit-sql", "--help"])[1].split())
    assert b"project mode: pietto emit-sql --project" in help_text
    # Project mode --output always writes the JSON artifact (Slice13).
    assert b"In project mode --output writes the JSON artifact in either --format." in (
        help_text
    )
    # It lists the batch form too, as `--project PATH --all --help` prints it.
    batch = (
        "pietto emit-sql --project PATH --all --dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift}"
        " --emission-contract FILE [--module LOGICAL_MODULE] [--kind {table,query,check}]"
        " [--name NAME] [--literal-policy {preserve,bind-safe}]"
        " [--rewrite-rules {off,v1,v2}] [--set NAME=VALUE] [--format {text,json}]"
        " [--output DIR | --session]"
    )
    # Compared without whitespace: the wrap may also break inside `emit-sql`.
    squeezed = b"".join(run(["emit-sql", "--help"])[1].split())
    assert (
        "".join(f"Project batch mode: {batch} emits every".split()).encode() in squeezed
    )
    assert run([])[0] == 0 and run(["--version"])[0] == 0
    assert run(["check", str(LEGACY_INPUT)])[0] == 0
    assert run(["explain", str(LEGACY_INPUT), "--format", "json"])[0] == 0


@pytest.mark.parametrize(
    ("arguments", "fragment"),
    (
        ([], "required: --module, --kind, --name, --dialect, --emission-contract"),
        (["--module", "m", "--kind", "table", "--name", "r"], "required: --dialect"),
        pytest.param(
            ["--kind", "view"],
            invalid_kind("view", "table", "query", "check"),
            id="invalid-kind",
        ),
        (["--literal-policy", "rebind"], "invalid choice"),
        (["--rewrite-rules", "v3"], "invalid choice"),
        (["--rewrite-rules", "v1", "--rewrite-rules", "v1"], "given more than once"),
        (["--rewrite", "v1"], "unrecognized arguments"),
        (["--format", "yaml"], "invalid choice"),
        (["--dialect", "sqlserver"], "invalid choice"),
        (["--module", "a", "--module", "b"], "given more than once"),
        (["--format", "json", "--format", "json"], "given more than once"),
        (["--output", "a", "--output", "a"], "given more than once"),
        (["--dialect", "postgres", "--dialect", "postgres"], "given more than once"),
        (["--emission-contract"], "expected one argument"),
        (["--verbose"], "unrecognized arguments"),
        (["file.pietto"], "path and --project are mutually exclusive"),
        (["--", "file.pietto"], "path and --project are mutually exclusive"),
        (["--proj", "x"], "unrecognized arguments"),
    ),
)
def test_project_usage_errors_are_the_new_failure_family_without_side_effects(
    tmp_path: Path, arguments: list[str], fragment: str
) -> None:
    root = tmp_path / "absent"
    output = tmp_path / "never.json"
    code, out, err = run(
        ["emit-sql", "--project", str(root), "--output", str(output), *arguments]
    )
    assert (code, err) == (2, "")
    document = failure(out)
    assert document["status"] == "INPUT_REJECTED" and document["blockers"] == []
    assert [e["kind"] for e in document["cli_errors"]] == ["usage"]
    assert fragment in document["cli_errors"][0]["message"]
    assert not root.exists() and not output.exists()
    assert str(tmp_path) not in out.decode()


def test_text_usage_error_uses_stderr_banner_and_help_opens_nothing(
    tmp_path: Path,
) -> None:
    root = tmp_path / "absent"
    code, out, err = run(["emit-sql", "--project", str(root), "--format", "text"])
    assert (code, out) == (2, b"")
    assert err.startswith("usage: pietto emit-sql --project PATH")
    assert "pietto emit-sql: error: the following arguments are required" in err
    # An ambiguous text request (repeated --format) falls back to the JSON document.
    code, out, err = run(
        ["emit-sql", "--project", str(root), "--format", "text", "--format", "text"]
    )
    assert code == 2 and err == "" and kinds(out) == [("usage", None)]
    code, out, err = run(["emit-sql", "--project", str(root), "--help"])
    assert (code, err) == (0, "") and out.startswith(
        b"usage: pietto emit-sql --project PATH"
    )
    assert not root.exists()


def test_project_dialects_in_help_and_contract_family_checks(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    choices = (
        "--dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift}"
    )
    for form in ([], ["--all"]):
        code, usage, _ = run(["emit-sql", "--project", "not-opened", *form, "--help"])
        assert code == 0 and choices in " ".join(usage.decode().split())
    monkeypatch.setenv("COLUMNS", "80")
    help_text = " ".join(run(["emit-sql", "--help"])[1].decode().split())
    assert help_text.count(choices) == 2  # the single and the batch form
    # The argument parser takes each adapter dialect; its adapter refuses the
    # postgres contract's target family as contract structure.
    root, _ = project(tmp_path, "postgres")
    for dialect in ("duckdb", "sqlite", "snowflake", "bigquery", "trino", "redshift"):
        _, out, err = run(argv(root, dialect))
        assert err == "" and "usage" not in dict(kinds(out))
        assert ("emission_contract_schema", "target/family") in kinds(out)
        _, out, err = run(batch_argv(root, dialect))
        refused = json.loads(out)["failure"] or {"cli_errors": []}
        assert err == "" and "usage" not in [e["kind"] for e in refused["cli_errors"]]


def test_duckdb_emission_prints_writes_and_batches_its_own_document(
    tmp_path: Path,
) -> None:
    root = duckdb.write(tmp_path / "duckdb", duckdb.PROJECTION, duckdb.contract())
    code, out, err = run(argv(root, "duckdb"))
    document = json.loads(out)
    assert (code, err, document["sql"]) == (0, "", duckdb.PROJECTION_SQL)
    target = tmp_path / "artifact.json"
    code, text, err = run(argv(root, "duckdb", format="text", output=str(target)))
    assert (code, err, target.read_bytes()) == (0, "", out)
    assert text.decode().startswith(
        "pietto.sql-emission.v1 VERIFIED\ntarget: duckdb 2.0.1\n"
    )
    assert f"\nsql:\n{duckdb.PROJECTION_SQL}\nend sql\n" in text.decode()
    code, data, err = run(batch_argv(root, "duckdb"))
    batch = json.loads(data)
    assert (code, err, batch["status"]) == (0, "", "VERIFIED")
    assert [item["document"] for item in batch["items"]] == [document]
    blocked = duckdb.contract()
    blocked["target"]["release"] = "1.4.0"
    root = duckdb.write(tmp_path / "blocked", duckdb.PROJECTION, blocked)
    code, out, err = run(argv(root, "duckdb", format="text"))
    assert (code, out) == (1, b"")
    assert err == (
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1003 UNSUPPORTED_RULE: target_release_mismatch\n"
        '  hint: the reviewed duckdb release is "2.0.1"\n'
    )


# --- rewrite rules (PL.161 (6)) ----------------------------------------------------

REWRITES_REFUSED = "rewrite_rules_not_admitted"


def refused_rewrites_hint(target: str) -> str:
    return (
        f"{target} emission does not take --rewrite-rules v1;"
        " leave the option out, as its rules are reviewed for PostgreSQL 18.7"
    )


def statement_at(root: Path, kind: str = "table", name: str = "result") -> str:
    """`main.pietto:line:1` of the owner's declaration."""
    lines = (root / "main.pietto").read_text(encoding="utf-8").splitlines()
    return f"main.pietto:{lines.index(f'{kind} {name}:') + 1}:1"


def blockers(out: bytes) -> list[tuple[str, str]]:
    return [(b["code"], b["subject"]["detail"]) for b in failure(out)["blockers"]]


def test_rewrite_rules_v1_keeps_postgres_bytes_and_echoes_once_in_text(
    tmp_path: Path,
) -> None:
    root, _ = project(tmp_path, "postgres")
    default = run(argv(root, "postgres"))
    assert default[0] == 0
    for extra in (
        ["--rewrite-rules", "off"],
        ["--rewrite-rules", "v1"],
        ["--rewrite-rules=v1"],
    ):
        assert run([*argv(root, "postgres"), *extra]) == default
    assert (
        run(["emit-sql", "--rewrite-rules", "v1", *argv(root, "postgres")[1:]])
        == default
    )
    text = run(argv(root, "postgres", format="text"))
    assert run(argv(root, "postgres", format="text", rewrite_rules="off")) == text
    target = tmp_path / "artifact.json"
    code, out, err = run(
        argv(root, "postgres", format="text", rewrite_rules="v1", output=str(target))
    )
    echoed = re.sub(rb"(?m)^(literal_policy: .*\n)", rb"\1rewrite_rules: v1\n", text[1])
    assert (code, out, err) == (0, echoed, "") and out.count(b"rewrite_rules") == 1
    assert target.read_bytes() == default[1]
    # The batch: JSON unchanged, one echo line in each VERIFIED item's text.
    root, _ = batch_project(tmp_path, "postgres")
    batch = run(batch_argv(root, "postgres"))
    assert run(batch_argv(root, "postgres", rewrite_rules="v1")) == batch
    text = run(batch_argv(root, "postgres", format="text"))
    code, out, err = run(
        batch_argv(root, "postgres", format="text", rewrite_rules="v1")
    )
    assert out.count(b"\nliteral_policy: preserve_literals\nrewrite_rules: v1\n") == 2
    assert (code, out.replace(b"rewrite_rules: v1\n", b""), err) == text


def test_rewrite_rules_v1_blocks_mysql_beside_the_default_blockers(
    tmp_path: Path,
) -> None:
    root, item = project(tmp_path, "mysql")
    hint = refused_rewrites_hint("MySQL")
    # A statement the default verifies: the one blocker alone, at the statement.
    assert run(argv(root, "mysql"))[0] == 0
    code, out, err = run(argv(root, "mysql", rewrite_rules="v1"))
    assert (code, err, blockers(out)) == (1, "", [("PIE-B1003", REWRITES_REFUSED)])
    [blocker] = failure(out)["blockers"]
    assert blocker["suggestion"] == hint
    code, out, err = run(argv(root, "mysql", rewrite_rules="v1", format="text"))
    assert (code, out) == (1, b"")
    assert err == (
        "pietto.sql-emission.v1 BLOCKED\n"
        f"blocker PIE-B1003 UNSUPPORTED_RULE: {REWRITES_REFUSED} ({statement_at(root)})\n"
        f"  hint: {hint}\n"
    )
    # A statement the default blocks keeps its blockers, after this one.
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8")
        + "\nquery halved:\n    from rows\n    select:\n        half = ratio / None\n",
        encoding="utf-8",
    )
    halved = argv(root, "mysql", kind="query")
    halved[halved.index("--name") + 1] = "halved"
    default = run(halved)
    assert default[0] == 1
    code, out, err = run([*halved, "--rewrite-rules", "v1"])
    assert (code, err) == (1, "")
    assert blockers(out) == [("PIE-B1003", REWRITES_REFUSED), *blockers(default[1])]
    # After the contract's scope conflict and release refusals, before every other.
    contract = json.loads(item["contract"])
    contract["environment"].append(
        {"key": "operator_environment", "scope": "statement", "value": "other"}
    )
    contract["target"]["release"] = "8.0.0"
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    default = blockers(run(argv(root, "mysql"))[1])
    assert default[:2] == [
        ("PIE-B1005", "declared_scope_conflict"),
        ("PIE-B1003", "target_release_mismatch"),
    ]
    found = blockers(run(argv(root, "mysql", rewrite_rules="v1"))[1])
    assert found == [*default[:2], ("PIE-B1003", REWRITES_REFUSED), *default[2:]]
    # Off, or no option, is the default document; a batch item is refused alike.
    assert run(argv(root, "mysql", rewrite_rules="off")) == run(argv(root, "mysql"))
    code, data, err = run(batch_argv(root, "mysql", rewrite_rules="v1"))
    items = batch_document(data)["items"]
    assert (code, err) == (1, "") and all(
        REWRITES_REFUSED in [b["subject"]["detail"] for b in i["document"]["blockers"]]
        for i in items
    )


@pytest.mark.parametrize("family", ("postgres", "mysql", "duckdb", "sqlite"))
def test_only_a_postgres_source_names_the_role_of_its_row_security(
    tmp_path: Path, family: str
) -> None:
    if family in ("postgres", "mysql"):
        root, item = project(tmp_path, family)
        contract = json.loads(item["contract"])
    else:
        adapter: Any = {"duckdb": duckdb, "sqlite": sqlite}[family]
        contract = adapter.contract()
        root = adapter.write(tmp_path / "verified", adapter.PROJECTION, contract)

    def emitted(*added: dict[str, Any]) -> tuple[int, bytes, str]:
        document = json.loads(json.dumps(contract))
        document["sources"][0]["premises"] += added
        (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
        return run(argv(root, family))

    def role(value: Any, scope: Any = "source") -> dict[str, Any]:
        return {"key": "row_security", "scope": scope, "value": value}

    plain = emitted()
    code, out, err = emitted(role("app_reader"))
    if family == "postgres":
        assert (plain[0], code, err) == (0, 0, "")
        texts = [emission_public.decode_public(each)["sql"] for each in (plain[1], out)]
        assert texts[0] == texts[1]
        # One role for one source; the same one twice is an exact repeat.
        assert emitted(role("app_reader"), role("app_reader"))[0] == 0
        code, out, _ = emitted(role("app_reader"), role("app_owner"))
        assert (code, blockers(out)) == (1, [("PIE-B1005", "declared_scope_conflict")])
    else:
        assert (code, err) == (1, "")
        assert blockers(out) == [("PIE-B1003", "premise_not_admitted")]
    # The contract's reader refuses what is no name of a role, and any scope but a whole source.
    for value in ("", None, True, 3, ["app_reader"]):
        code, out, _ = emitted(role(value))
        [(kind, path)] = kinds(out)
        assert (code, kind) == (2, "emission_contract_schema"), value
        assert path is not None and path.endswith("/value")
    code, out, _ = emitted(role("app_reader", "statement"))
    [(kind, path)] = kinds(out)
    assert (code, kind) == (2, "emission_contract_schema")
    assert path is not None and path.endswith("/scope")


@pytest.mark.parametrize(
    ("adapter", "name", "family"),
    ((duckdb, "DuckDB", "duckdb"), (sqlite, "SQLite", "sqlite")),
)
def test_rewrite_rules_v1_is_rule_3a_on_duckdb_and_sqlite(
    tmp_path: Path, adapter: Any, name: str, family: str
) -> None:
    root = adapter.write(tmp_path / "verified", adapter.PROJECTION, adapter.contract())
    assert run(argv(root, family))[0] == 0
    code, out, err = run(argv(root, family, rewrite_rules="v1", format="text"))
    assert (code, out) == (1, b"")
    assert err == (
        "pietto.sql-emission.v1 BLOCKED\n"
        f"blocker PIE-B1003 UNSUPPORTED_RULE: {REWRITES_REFUSED} ({statement_at(root)})\n"
        f"  hint: {refused_rewrites_hint(name)}\n"
    )
    # Rule 3a: after the release (2) and the literal policy (3), before the rest.
    unreviewed = adapter.contract()
    unreviewed["target"]["release"] = "1.0.0"
    root = adapter.write(tmp_path / "blocked", adapter.PROJECTION, unreviewed)
    code, out, err = run(
        argv(root, family, rewrite_rules="v1", literal_policy="bind-safe")
    )
    assert (code, err) == (1, "")
    assert blockers(out) == [
        ("PIE-B1003", "target_release_mismatch"),
        ("PIE-B1003", "literal_policy_not_admitted"),
        ("PIE-B1003", REWRITES_REFUSED),
    ]
    assert run(argv(root, family, rewrite_rules="off")) == run(argv(root, family))


# --- explicit project boundary ---------------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_explicit_project_requires_configured_explicit_modules(
    tmp_path: Path, target: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    root, item = project(tmp_path, target)
    # Relative root from an unrelated working directory; no ancestor discovery.
    elsewhere = tmp_path / "elsewhere"
    elsewhere.mkdir()
    monkeypatch.chdir(elsewhere)
    expected = api_bytes(tmp_path, item)
    assert run(argv(Path("..") / "project", target)) == (0, expected, "")
    nested = root / "nested"
    nested.mkdir()
    assert kinds(run(argv(nested, target))[1]) == [("config_read", "pietto.toml")]
    assert kinds(run(argv(tmp_path / "missing", target))[1]) == [("project_root", None)]
    assert kinds(run(argv(root / "pietto.toml", target))[1]) == [("project_root", None)]
    legacy = tmp_path / "legacy"
    legacy.mkdir()
    (legacy / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (legacy / "main.pietto").write_text((root / "main.pietto").read_text())
    (legacy / "contract.json").write_text(item["contract"])
    assert kinds(run(argv(legacy, target))[1]) == [("config_schema", "pietto.toml")]
    broken = tmp_path / "broken"
    broken.mkdir()
    (broken / "pietto.toml").write_text("schema_version = [\n")
    code, out, err = run(argv(broken, target))
    assert code == 2 and err == "" and [k for k, _ in kinds(out)] == ["config_parse"]
    # Environment variables never select a project or a target.
    monkeypatch.setenv("PIETTO_PROJECT", str(root))
    assert kinds(run(argv(tmp_path / "missing", target))[1]) == [("project_root", None)]


@pytest.mark.parametrize(
    ("query", "error"),
    [
        (
            "query q:\n    from result\n    let r = nowhere\n"
            "    inner join r on True\n    select:\n        x = 1\n",
            ("PIE-S2301", "Unknown relation: nowhere"),
        ),
        (
            "query q(n: Int):\n    from result\n    select:\n        x = 1\n"
            "    order by n\n",
            ("PIE-S2355", "Query parameters are not available in this position."),
        ),
    ],
)
@pytest.mark.parametrize("target", TARGETS)
def test_a_naming_error_never_masks_a_module_error_in_emission(
    tmp_path: Path, target: str, query: str, error: tuple[str, str]
) -> None:
    root, _ = project(tmp_path, target)
    (root / "other.pietto").write_text(
        'from "missing.pietto" import (\n    shape Row)\n' + query,
        encoding="utf-8",
    )
    code, out, err = run(argv(root, target))
    document = failure(out)
    assert (code, err, document["status"]) == (1, "", "BLOCKED")
    assert [
        (item["code"], item["message"], item["location"]["path"])
        for item in document["diagnostics"]
    ] == [
        (
            "PIE-S2701",
            'Unresolved module import target: "missing.pietto"',
            "other.pietto",
        ),
        (*error, "other.pietto"),
    ]


@pytest.mark.parametrize("target", TARGETS)
def test_a_selected_file_name_that_is_not_utf8_rejects_emission(
    tmp_path: Path, target: str
) -> None:
    root, _ = project(tmp_path, target)
    try:
        Path(os.fsdecode(os.fsencode(root) + b"/\xff.pietto")).write_bytes(b"")
    except (OSError, UnicodeError):
        pytest.skip("this file system refuses a file name that is not UTF-8")
    # Check reads the file, but an emission document, which is UTF-8 and names
    # every selected source, cannot: a document says so, never a traceback.
    assert cli.main(["check", "--project", str(root)]) == 0
    code, out, err = run(argv(root, target))
    document = failure(out)
    rejected = [
        {
            "kind": "project_path",
            "message": "Project source path must be valid UTF-8 to emit SQL:"
            ' "\\udcff.pietto"; rename it.',
            "path": None,
        }
    ]
    assert (code, err, document["status"], document["cli_errors"]) == (
        2,
        "",
        "INPUT_REJECTED",
        rejected,
    )
    code, out, err = run(batch_argv(root, target))
    batch = batch_document(out)
    assert (code, err, batch["status"], batch["failure"]) == (
        2,
        "",
        "INPUT_REJECTED",
        None,
    )
    assert [item["document"]["cli_errors"] for item in batch["items"]] == [rejected]
    # A diagnostic located in that file cannot be carried either: the error
    # names the file in its place.
    unnamed = Path(os.fsdecode(os.fsencode(root) + b"/\xff.pietto"))
    unnamed.write_text("query bad:\n    from\n")
    code, out, err = run(argv(root, target))
    document = failure(out)
    assert (code, document["cli_errors"], document["diagnostics"]) == (
        2,
        rejected,
        [],
    )
    # An input error about that file keeps its kind and message, path null.
    unnamed.write_bytes(b"\xff")
    assert kinds(run(argv(root, target))[1]) == [
        ("source_read", None),
        ("project_path", None),
    ]
    # A project refused for another reason reports it as before: a refusal
    # of the selected owner (its blocker, its selector, its contract or the
    # target family), a parse or semantic error located elsewhere with exit 1
    # and its diagnostics, or its own input error.
    unnamed.write_bytes(b"")
    main = root / "main.pietto"

    def changed(position: int, value: str, kind: str = "table") -> list[str]:
        arguments = argv(root, target, kind)
        arguments[position] = value
        return arguments

    main.write_text(
        main.read_text() + "\nquery counted:\n    from rows\n    select:\n"
        "        n = sum(money)\n"
    )
    if target == "postgres":
        contract_path = root / "contract.json"
        contract = json.loads(contract_path.read_text())
        contract["environment"].append(
            {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}
        )
        contract_path.write_text(json.dumps(contract))
        # Qualify the SUM before restoring the invalid source filename.
        unnamed.unlink()
        try:
            code, out, err = run(changed(8, "counted", "query"))
            admitted = json.loads(out)
            assert (code, err, admitted["status"]) == (0, "", "VERIFIED")
            assert admitted["columns"][0]["representation"]["storage"] == {
                "kind": "pg_numeric",
                "precision": 28,
                "scale": 2,
            }
        finally:
            unnamed.write_bytes(b"")
    code, out, err = run(changed(8, "counted", "query"))
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (
        (2, "INPUT_REJECTED", rejected) if target == "postgres" else (1, "BLOCKED", [])
    )
    if target == "mysql":
        assert [item["subject"]["detail"] for item in document["blockers"]] == [
            "identifier_case_premise_missing",
        ]
    # A sum of a window's Float results is refused before the source path is serialized,
    # on both targets.
    main.write_text(
        main.read_text().replace(
            "query counted:\n    from rows\n    select:\n        n = sum(money)\n",
            "table ranked:\n    from rows\n    select:\n"
            "        part = percent_rank() window(order by money)\n\n"
            "query counted:\n    from ranked\n    select:\n        n = sum(part)\n",
        )
    )
    code, out, err = run(changed(8, "counted", "query"))
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
    # Only the PostgreSQL contract above gained the identifier_case it needs.
    assert [item["subject"]["detail"] for item in document["blockers"]] == [
        "float_aggregate_range_proof_missing",
        *(["identifier_case_premise_missing"] if target == "mysql" else []),
    ]
    assert kinds(run(changed(8, "nosuch"))[1]) == [("emission_selector", None)]
    (root / "empty.json").write_text("{}")
    assert [kind for kind, _ in kinds(run(changed(12, "empty.json"))[1])] == [
        "emission_contract_schema"
    ]
    other = "mysql" if target == "postgres" else "postgres"
    assert kinds(run(changed(10, other))[1]) == [
        ("emission_contract_schema", "target/family")
    ]
    # A selector listing names the file escaped, as project_path does.
    assert failure(run(changed(4, "nosuch.pietto"))[1])["cli_errors"] == [
        {
            "kind": "emission_selector",
            "message": "No project module matches --module; project modules:"
            " main.pietto, \\udcff.pietto.",
            "path": None,
        }
    ]
    main.write_text(main.read_text().partition("\nquery counted:")[0])
    main.write_text(
        main.read_text() + "\nquery bad:\n    from nosuch\n    select:\n        id\n"
    )
    code, out, err = run(argv(root, target))
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
    assert [item["code"] for item in document["diagnostics"]] == ["PIE-S2301"]
    (root / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    assert kinds(run(argv(root, target))[1]) == [("config_schema", "pietto.toml")]


def test_a_diagnostic_naming_a_path_that_is_not_utf8_shows_it_escaped(
    tmp_path: Path,
) -> None:
    root, _ = project(tmp_path, "postgres")
    try:
        directory = Path(os.fsdecode(os.fsencode(root) + b"/m\xff"))
        directory.mkdir()
    except (OSError, UnicodeError):
        pytest.skip("this file system refuses a file name that is not UTF-8")
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["**/*.pietto"]\n'
    )
    (directory / "a.pietto").write_text(
        "shape A:\n    id: Int\n"
        'source items: A = postgres.table("items")\n'
        "def twice(x: Int) -> Int:\n    return x * 2\n"
        "export (\n    shape A,\n    source items)\n"
    )

    def diagnostics(source: str) -> list[tuple[str, str, str]]:
        (root / "b.pietto").write_text(source)
        code, out, err = run(argv(root, "postgres"))
        document = failure(out)
        assert (code, err, document["status"], document["cli_errors"]) == (
            1,
            "",
            "BLOCKED",
            [],
        )
        return [
            (item["code"], item["message"], item["location"]["path"])
            for item in document["diagnostics"]
        ]

    # No Pietto string spells that path, so neither b.pietto's PIE-S2701 nor
    # an import hint suggests it. A def hint names it, escaped as
    # project_path names it, and the error located in b.pietto is kept.
    assert diagnostics('from "a.pietto" import (\n    shape A)\n') == [
        ("PIE-S2701", 'Unresolved module import target: "a.pietto"', "b.pietto")
    ]
    assert diagnostics(
        "shape B:\n    id: Int\n"
        'source bs: B = postgres.table("b")\n'
        "query q:\n    from items\n    select:\n        id\n"
        "query p:\n    from bs\n    select:\n        doubled = twice(id)\n"
    ) == [
        ("PIE-S2301", "Unknown relation: items", "b.pietto"),
        (
            "PIE-S2103",
            "Unknown function: twice; twice is a def of m\\udcff/a.pietto, whose"
            " path no Pietto string spells: move it to a module that both import",
            "b.pietto",
        ),
    ]
    # A source directory that is not valid UTF-8 and cannot be read is named
    # beside its own error, whose path is then null.
    (root / "b.pietto").unlink()
    (directory / "a.pietto").unlink()
    directory.chmod(0)
    try:
        if os.access(directory, os.R_OK):
            pytest.skip("this process reads a directory without permission")
        assert kinds(run(argv(root, "postgres"))[1]) == [
            ("project_glob", None),
            ("project_path", None),
        ]
        assert failure(run(argv(root, "postgres"))[1])["cli_errors"][1]["message"] == (
            'Project source path must be valid UTF-8 to emit SQL: "m\\udcff";'
            " rename it."
        )
    finally:
        directory.chmod(0o700)


@pytest.mark.skipif(sys.platform == "win32", reason="needs undecodable bytes in names")
def test_an_unopened_contract_path_that_is_not_utf8_is_named_by_null(
    tmp_path: Path,
) -> None:
    root, _ = project(tmp_path, "postgres")
    # The document is UTF-8 text, where that path has none.
    contract = os.fsdecode(b"c\xff.json")
    for text in ("json", "text"):
        code, out, err = run(
            argv(root, "postgres", emission_contract=contract, format=text)
        )
        assert code == 2
    assert kinds(run(argv(root, "postgres", emission_contract=contract))[1]) == [
        ("emission_contract_read", None)
    ]
    assert err == (
        "pietto.sql-emission.v1 INPUT_REJECTED\nerror emission_contract_read:"
        " Emission contract file could not be opened inside the project root.\n"
    )


@pytest.mark.parametrize("target", TARGETS)
def test_owner_selection_is_exact_and_never_first_match(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "N_imported_chain", "bag")
    expected = api_bytes(tmp_path, item)
    assert run(argv(root, target, kind="query")) == (0, expected, "")
    selector = [("emission_selector", None)]
    assert kinds(run(argv(root, target, kind="table"))[1]) == selector
    for module, kind, name in (
        ("main.pietto", "table", "Alias"),  # an import facade is not an owner
        ("b.pietto", "table", "Public"),
        ("b.pietto", "table", "first"),
        ("a.pietto", "query", "first"),
        ("missing.pietto", "table", "first"),
        ("main.pietto", "query", "absent"),
        ("main.pietto", "query", ""),
    ):
        arguments = argv(root, target, kind=kind)
        arguments[4], arguments[8] = module, name
        assert kinds(run(arguments)[1]) == selector, (module, kind, name)
    # The exact defining occurrence in another module is its own owner.
    arguments = argv(root, target, kind="table")
    arguments[4], arguments[8] = "a.pietto", "first"
    code, out, err = run(arguments)
    document = emission_public.decode_public(out)
    assert code == 0 and document["request"]["owner"] == {
        "module": "a.pietto",
        "kind": "table",
        "name": "first",
    }
    # The same spelling in a different module is a different owner: the contract
    # binds only main.pietto's source, so other.pietto's result lacks realization.
    root, item = project(tmp_path, target, name="twin")
    (root / "other.pietto").write_text(
        (root / "main.pietto").read_text(), encoding="utf-8"
    )
    code, main_output, err = run(argv(root, target))
    assert (
        code == 0
        and emission_public.decode_public(main_output)["request"]["owner"]["module"]
        == "main.pietto"
    )
    arguments = argv(root, target)
    arguments[4] = "other.pietto"
    code, out, err = run(arguments)
    document = failure(out)
    assert code == 1 and document["status"] == "BLOCKED"
    assert [b["code"] for b in document["blockers"]] == ["PIE-B1001"]
    # The batch can share a parse, but each module still binds its own source.
    code, batch, err = run(batch_argv(root, target))
    assert (code, err) == (1, "")
    assert [probe.encoded(i["document"]) for i in batch_document(batch)["items"]] == [
        main_output,
        out,
    ]


@pytest.mark.parametrize("target", TARGETS)
def test_relation_lets_emit_with_their_declaration_and_are_never_selected(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "L_let_relations", "chain")
    expected = api_bytes(tmp_path, item)
    assert item["policy"] == "bind_safe_literals"
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = emission_public.decode_public(expected)
    assert document["request"]["owner"] == {
        "module": "main.pietto",
        "kind": "query",
        "name": "result",
    }
    # A let is a block of its declaration: its name is no owner, in any kind.
    for kind, name in (("query", "first"), ("query", "second"), ("table", "first")):
        arguments = argv(root, target, kind=kind)
        arguments[8] = name
        assert kinds(run(arguments)[1]) == [("emission_selector", None)], name


@pytest.mark.parametrize("target", TARGETS)
def test_existence_reads_emit_through_the_project_command(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "L_relation_exists", "kept")
    expected = api_bytes(tmp_path, item)
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = emission_public.decode_public(expected)
    # Each read is its own EXISTS subquery over a complete named producer.
    assert document["sql"].count("EXISTS (SELECT 1 FROM ") == 2


@pytest.mark.parametrize("target", TARGETS)
def test_a_correlated_existence_read_emits_through_the_project_command(
    tmp_path: Path, target: str
) -> None:
    # Phase70 S10: the let with a capture line is the derived relation of its
    # own read, correlated to the reading body's FROM row.
    item = probe.join_witness(
        target,
        "query result:\n    let matched:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key and rhs.id > 0\n        select:\n"
        "            id\n    from lhs\n    where exists matched\n    select:\n"
        "        a = lhs.id\n",
        policy="bind_safe_literals",
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    expected = api_bytes(tmp_path, item)
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = json.loads(expected)
    quote = '"' if target == "postgres" else "`"
    outer = f"{quote}s1{quote}.{quote}key value{quote}"
    assert document["status"] == "VERIFIED" and len(document["parameter_uses"]) == 1
    assert document["sql"].count("EXISTS (SELECT 1 FROM (SELECT ") == 1
    # The test reads the captured column, and nothing reads that column of the let itself.
    assert document["sql"].count(outer) == 1


@pytest.mark.parametrize("target", TARGETS)
def test_a_captured_shape_field_blocks_only_its_own_query(
    tmp_path: Path, target: str
) -> None:
    """check reads a captured field of a shape as that shape. The check of the
    plan expected an unknown type and refused every owner of the project."""
    root, _ = batch_project(tmp_path, target)
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8")
        + f"""
shape Home:
    city: Text

shape Person:
    id: Int
    home: Home | None

source people: Person = {target}.table("people")

query settled:
    let placed:
        capture people
        from rows
        where rows.id == people.id and people.home is not None
        select id
    from people
    where exists placed
    select id
""",
        encoding="utf-8",
    )
    _, out, _ = run(batch_argv(root, target))
    documents = {
        item["owner"]["name"]: item["document"] for item in batch_document(out)["items"]
    }
    assert {name: document["status"] for name, document in documents.items()} == {
        "result": "VERIFIED",
        "selected": "VERIFIED",
        "settled": "BLOCKED",
    }
    (code, detail), *_ = (
        (b["code"], b["subject"]["detail"]) for b in documents["settled"]["blockers"]
    )
    assert (code, detail) == ("PIE-B1001", "source_mapping_missing")


@pytest.mark.parametrize("target", TARGETS)
def test_a_lateral_join_emits_through_the_project_command(
    tmp_path: Path, target: str
) -> None:
    # Phase70 S12: the let with a capture line is the JOIN's LATERAL derived
    # relation, correlated to the JOIN's left input alias.
    item = probe.join_witness(
        target,
        "query result:\n    let m:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key and rhs.id > 0\n        select:\n"
        "            id\n    from lhs\n    let m1 = m\n    cross join m1\n"
        "    select:\n        a = lhs.id\n        b = m1.id\n",
        policy="bind_safe_literals",
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    expected = api_bytes(tmp_path, item)
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = json.loads(expected)
    quote = '"' if target == "postgres" else "`"
    outer = f"= {quote}m0{quote}.{quote}key value{quote})"
    assert document["status"] == "VERIFIED" and len(document["parameter_uses"]) == 1
    assert document["sql"].count(" CROSS JOIN LATERAL (SELECT ") == 1
    assert document["sql"].count(outer) == 1


@pytest.mark.parametrize("target", TARGETS)
def test_correlated_scalar_and_in_reads_emit_through_the_project_command(
    tmp_path: Path, target: str
) -> None:
    # Phase70 S14: a NOT IN and a scalar read of two lets with capture lines;
    # each let is the derived relation of its own read.
    item = probe.join_witness(
        target,
        "query result:\n    let matched:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key and rhs.id > 0\n        select:\n"
        "            id\n    let keyed:\n        capture lhs\n        from rhs\n"
        "        where rhs.id == lhs.id\n        select:\n            key\n"
        "    from lhs\n    where lhs.id not in matched\n    select:\n"
        "        a = lhs.id\n        k = scalar keyed.key\n",
        policy="bind_safe_literals",
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    expected = api_bytes(tmp_path, item)
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = json.loads(expected)
    q = '"' if target == "postgres" else "`"
    assert document["status"] == "VERIFIED" and len(document["parameter_uses"]) == 1
    assert (
        document["sql"].count(f" NOT IN (SELECT {q}e0{q}.{q}c0{q} FROM (SELECT ") == 1
    )
    assert document["sql"].count(f"(SELECT {q}e1{q}.{q}c0{q} FROM (SELECT ") == 1
    assert [(c["label"], c["nullable"]) for c in document["columns"]] == [
        ("a", False),
        ("k", True),
    ]


@pytest.mark.parametrize("target", TARGETS)
def test_a_correlated_order_and_limit_read_emits_for_both_targets(
    tmp_path: Path, target: str
) -> None:
    # Owner decisions 2026-10-15 (D70.05) and 2026-12-21: a scalar read of a let
    # ending in ORDER BY and LIMIT wraps the let's result body in its own
    # derived table, on MySQL too.
    item = probe.join_witness(
        target,
        "query result:\n    let last:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key\n        select:\n            id\n"
        "        order by:\n            id desc\n        limit 1\n"
        "    from lhs\n    select:\n        a = lhs.id\n        k = scalar last.id\n",
        policy="bind_safe_literals",
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    expected = api_bytes(tmp_path, item)
    code, out, err = run(argv(root, target, kind="query", literal_policy="bind-safe"))
    assert (out, err) == (expected, "")
    document = json.loads(out)
    assert (code, document["status"]) == (0, "VERIFIED")
    sql = document["sql"].replace("`", '"')
    assert sql.count(' ORDER BY "t0"."c1" DESC LIMIT 1) AS "e0")') == 1


# --- contract read boundary ------------------------------------------------------


# --- strict input and compiler outcomes -------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_strict_contract_input_and_target_agreement(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target)
    contract = json.loads(item["contract"])
    schema = "emission_contract_schema"

    def with_bytes(data: bytes) -> tuple[int, bytes, str]:
        (root / "variant.json").write_bytes(data)
        return run(argv(root, target, emission_contract="variant.json"))

    def encoded(value: Any) -> bytes:
        return json.dumps(value, ensure_ascii=False).encode("utf-8")

    for data in (
        b"\xef\xbb\xbf" + item["contract"].encode(),
        item["contract"].encode()[:-1] + b'"',
        item["contract"].encode() + b" {}",
        b'{"format": 1, "format": "pietto.emission-contract.v1", "target": {}, "sources": [], "environment": []}',
        item["contract"].encode().replace(b'"scan"', '"scán"'.encode("latin-1")),
        encoded({**contract, "extra": 1}),
        encoded({k: v for k, v in contract.items() if k != "environment"}),
        encoded({**contract, "target": {"family": target, "release": " 18.7"}}),
    ):
        code, out, err = with_bytes(data)
        assert (code, err) == (2, ""), data[:40]
        assert {k for k, _ in kinds(out)} == {schema}, data[:40]
    # Bool-as-ordinal and a malformed unused description are rejected even when
    # the selected closure is otherwise complete.
    bad_ordinal = json.loads(item["contract"])
    bad_ordinal["sources"][0]["fields"][0]["ordinal"] = True
    assert kinds(with_bytes(encoded(bad_ordinal))[1]) == [
        ("emission_selector", "sources/0/fields/0/ordinal")
    ]
    unused = json.loads(item["contract"])
    unused["sources"].append(
        {
            **unused["sources"][0],
            "selector": {"module": "main.pietto", "kind": "source", "name": "ghost"},
        }
    )
    assert kinds(with_bytes(encoded(unused))[1]) == [
        ("emission_selector", "sources/1/selector")
    ]
    # A well-formed release outside the allowlist is BLOCKED, never negotiated.
    unsupported = {**contract, "target": {"family": target, "release": "17.0"}}
    code, out, err = with_bytes(encoded(unsupported))
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
    assert [b["code"] for b in document["blockers"]] == ["PIE-B1003"]
    # CLI/file target families must agree; neither wins.
    other = "mysql" if target == "postgres" else "postgres"
    arguments = argv(root, target)
    arguments[10] = other
    assert kinds(run(arguments)[1]) == [(schema, "target/family")]
    # A same-scope declaration conflict is a premise conflict, not a repair.
    conflict = json.loads(item["contract"])
    conflict["environment"].append(
        {"key": "client_encoding", "scope": "statement", "value": "LATIN1"}
    )
    code, out, err = with_bytes(encoded(conflict))
    document = failure(out)
    assert code == 1 and {b["code"] for b in document["blockers"]} == {"PIE-B1005"}
    assert document["cli_errors"] == [] and err == ""


@pytest.mark.parametrize("target", TARGETS)
def test_compiler_outcomes_keep_complete_diagnostics_without_candidate_sql(
    tmp_path: Path, target: str
) -> None:
    for case, variant, kind, code in (
        ("K_emission_rejected", "duplicate_selector", "query", 2),
        ("K_emission_rejected", "stale_selector", "query", 2),
        ("L_emission_blocked", "missing_source", "query", 1),
        ("L_emission_blocked", "timestamp_meaning", "query", 0),
        ("L_emission_blocked", "uuid_meaning", "query", 0),
        ("L_emission_blocked", "decimal_mismatch", "query", 1),
        ("V_result_blocked", "hidden_strict_fd", "query", 1),
        ("S_set_boundaries", "limit_zero_operand", "query", 0),
        ("M_named_chain", "table_bag", "table", 0),
        ("S_set_forms", "union_all", "query", 0),
        ("O_result_order", "ordinary_desc", "query", 0),
        ("Z_aggregate_joined", "inner_fanout", "query", 0),
        ("V_join_full", "restricted", "query", 0),
        ("A_window_frame", "rows", "query", 0),
    ):
        root, item = project(tmp_path, target, case, variant, name=f"{case}-{variant}")
        expected = api_bytes(root.parent / f"{case}-{variant}-api", item)
        arguments = argv(root, target, kind=kind)
        if item["policy"] == "bind_safe_literals":
            arguments += ["--literal-policy", "bind-safe"]
        actual, out, err = run(arguments)
        assert (actual, out, err) == (code, expected, ""), (case, variant)
        document = emission_public.decode_public(out)
        assert document["status"] == (
            "VERIFIED" if code == 0 else probe.expected_status(case, variant, target)
        )
        if document["status"] == "VERIFIED":
            assert (
                document["columns"] and document["requirements"] and document["ranges"]
            )
            assert "blockers" not in document and "cli_errors" not in document
    # A whole-project parse or semantic ERROR blocks emission with every
    # diagnostic in order and no cli_errors. A cross-family comparison is such
    # an ERROR rather than an emission blocker, also for a sibling declaration.
    for name, body, prefix in (
        ("parse", "table result:\n    from rows\n    select\n        id\n", "PIE-P"),
        (
            "semantic",
            "table result:\n    from rows\n    select:\n        missing\n",
            "PIE-S",
        ),
        (
            "comparison",
            'table result:\n    from rows\n    where id == "x"\n    select:\n        id\n',
            "PIE-S2105",
        ),
        (
            "sibling_comparison",
            "table result:\n    from rows\n    select:\n        id\n"
            'query other:\n    from rows\n    where id == "x"\n    select:\n        id\n',
            "PIE-S2105",
        ),
        # A declaration error blocks emission as it fails a check.
        (
            "sibling_declaration",
            "table result:\n    from rows\n    select:\n        id\n"
            "constraint other(x: Int) -> Int:\n    return x > 0\n",
            "PIE-S2401",
        ),
        # A sibling's header beside a table-function let stays unadmitted.
        (
            "unadmitted_sibling_header_beside_table_function",
            "table result:\n    from rows\n    select:\n        id\n"
            "query other(k: Int):\n    let l:\n"
            "        from generate_series(1, 3, 1) as n\n"
            "        select:\n            n\n    from l\n    select:\n        n\n",
            "PIE-S2346",
        ),
    ):
        root, item = project(tmp_path, target, name=name)
        source = (root / "main.pietto").read_text().split("table result:", 1)[0]
        (root / "main.pietto").write_text(source + body)
        code, out, err = run(argv(root, target))
        document = failure(out)
        assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
        assert document["diagnostics"] and all(
            d["code"].startswith(prefix) and d["severity"] == "error"
            for d in document["diagnostics"]
        )
        if prefix in ("PIE-S2105", "PIE-S2346", "PIE-S2401"):
            assert len(document["diagnostics"]) == 1
        assert emission_public.decode_public(out)["blockers"] == []
        code, out, err = run(argv(root, target, format="text"))
        assert (code, out) == (1, b"")
        assert err.startswith("pietto.sql-emission.v1 BLOCKED\n") and prefix in err


@pytest.mark.parametrize(
    ("target", "stage"),
    [
        *((target, stage) for target in TARGETS for stage in ("semantics", "def")),
        # Only PostgreSQL's realization recurses deeper than the analysis admits.
        ("postgres", "planning"),
    ],
)
def test_the_recursion_limit_blocks_emission_with_one_diagnostic(
    tmp_path: Path, target: str, stage: str
) -> None:
    # A WHERE of 3,000 conditions used to raise RecursionError out of emit-sql;
    # planning or emitting a shallower one may exhaust the limit first, and
    # is reported over the selected module even beside a module that nests
    # deeper but is neither planned nor emitted. Def calls count as inlined.
    root, _ = project(tmp_path, target)
    source = (root / "main.pietto").read_text().split("table result:", 1)[0]
    if stage == "semantics":
        condition = " and ".join(["id == 1"] * 3000)
    elif stage == "def":
        source = "def one(x: Int) -> Bool | None: return x == 1\n" + source
        condition = " and ".join(["one(id)"] * 3000)
    else:
        condition = " and ".join(["id == 1"] * PLANNED_DEPTH)
        (root / "a.pietto").write_text(
            source
            + "table other:\n    from rows\n"
            + f"    where {' and '.join(['id == 1'] * (PLANNED_DEPTH + 20))}\n"
            + "    select:\n        id\n"
        )
    (root / "main.pietto").write_text(
        source
        + f"table result:\n    from rows\n    where {condition}\n"
        + "    select:\n        id\n"
    )

    code, out, err = run(argv(root, target))

    document = failure(out)
    assert (code, err, document["status"], document["cli_errors"]) == (
        1,
        "",
        "BLOCKED",
        [],
    )
    assert emission_public.decode_public(out)["blockers"] == []
    assert document["diagnostics"] == [
        {
            "code": "PIE-S2006",
            "severity": "error",
            "message": "Semantic analysis recursion limit exceeded while "
            "processing source.",
            "location": {
                "path": "main.pietto",
                "line": 1,
                "column": 1,
                "end_line": 14 if stage == "def" else 13,
                "end_column": 11,
            },
            "suggestion": None,
        }
    ]
    code, out, err = run(argv(root, target, format="text"))
    assert (code, out, err) == (
        1,
        b"",
        "pietto.sql-emission.v1 BLOCKED\nmain.pietto:1:1 PIE-S2006 error: "
        "Semantic analysis recursion limit exceeded while processing source.\n",
    )


@pytest.mark.parametrize("target", TARGETS)
def test_c03_fixed_values_preserve_and_bind_safe(tmp_path: Path, target: str) -> None:
    documents = {}
    for variant, policy in (
        ("table_preserve", "preserve"),
        ("table_bind", "bind-safe"),
    ):
        root, item = project(tmp_path, target, "R_fixed_direct", variant, name=variant)
        expected = api_bytes(root.parent / f"{variant}-api", item)
        code, out, err = run(argv(root, target, literal_policy=policy))
        assert (code, out, err) == (0, expected, "")
        documents[policy] = emission_public.decode_public(out)
    preserve, bind = documents["preserve"], documents["bind-safe"]
    assert preserve["parameter_uses"] == [] and bind["parameter_uses"]
    values = [(v["tag"], v["value"]) for v in bind["fixed_values"]]
    assert ("Int", "9007199254740993") in values
    assert ("Bool", True) in values and ("Bool", False) in values
    # Equal values keep their own positional slots; nothing is deduplicated.
    assert values.count(("Int", "17")) == 2 and values.count(("Int", "2")) == 2
    # The authored sign is unary SQL structure, never folded into the value:
    # +0.0 and -0.0 both transport the positive-zero binary64 payload.
    assert values.count(("Float", (0.0).hex())) == 2
    assert ("Float", (-0.0).hex()) not in values
    assert ("Float", (1.5).hex()) in values and ("Float", (-1.5).hex()) not in values
    assert bind["sql"].count("(-") == 3 and bind["sql"].count("(+") == 2
    assert preserve["sql"].count("(-") == 3 and preserve["sql"].count("(+") == 2
    assert ("Text", "雪e\u0301😀") in values and ("Text", "? %s $1") in values
    assert all(type(value) is str for tag, value in values if tag != "Bool")
    sql = bind["sql"].encode("utf-8")
    for use in bind["parameter_uses"]:
        token = sql[use["range"]["start"] : use["range"]["end"]].decode("utf-8")
        assert token == (
            "$" + str(use["server_index"]) if target == "postgres" else "?"
        )
    if target == "mysql":
        assert [u["server_index"] for u in bind["parameter_uses"]] == list(
            range(1, len(bind["parameter_uses"]) + 1)
        )
    assert (
        "9007199254740993" in preserve["sql"] and "9007199254740993" not in bind["sql"]
    )
    # The large Int is exact in the decoded native arguments, never a float.
    assert 9007199254740993 in emission_parameters.decoded_arguments(bind)
    # Text presentation carries the same tagged records and the complete SQL.
    root, item = project(tmp_path, target, "R_fixed_direct", "table_bind", name="text")
    code, out, err = run(argv(root, target, literal_policy="bind-safe", format="text"))
    text = out.decode("utf-8")
    assert (code, err) == (0, "") and text.startswith(
        "pietto.sql-emission.v1 VERIFIED\n"
    )
    assert "\nsql:\n" + bind["sql"] + "\nend sql\n" in text
    assert f"fixed_values ({len(bind['fixed_values'])}):\n" in text
    assert f"parameter_uses ({len(bind['parameter_uses'])}):\n" in text
    for record in bind["fixed_values"]:
        assert (
            "  "
            + json.dumps(
                record, ensure_ascii=False, sort_keys=True, separators=(",", ":")
            )
            + "\n"
            in text
        )
    assert "literal_policy: bind_safe_literals\n" in text
    assert (
        "contract: "
        + json.dumps(
            json.loads(item["contract"]),
            ensure_ascii=False,
            sort_keys=True,
            separators=(",", ":"),
        )
        + "\n"
        in text
    )
    assert f"columns ({len(bind['columns'])}):\n" in text
    assert f"requirements ({len(bind['requirements'])}):\n" in text
    assert f"ranges ({len(bind['ranges'])}):\n" in text
    assert text.endswith("diagnostics (0):\n")


# --- channels, privacy and files -------------------------------------------------


@pytest.mark.skipif(sys.platform == "win32", reason="needs control characters in names")
def test_verified_text_escapes_controls_in_paths_and_canonical_records(
    tmp_path: Path,
) -> None:
    root, item = project(tmp_path, "postgres")
    # ESC, DEL, C1 CSI and RIGHT-TO-LEFT OVERRIDE in the module file name.
    module = "m\x1b[31m\x7f\u009b\u202e.pietto"
    (root / "main.pietto").rename(root / module)
    (root / "contract.json").write_text(
        item["contract"].replace('"main.pietto"', json.dumps(module))
    )
    arguments = argv(root, "postgres")
    arguments[arguments.index("main.pietto")] = module

    code, out, err = run(arguments + ["--format", "text"])
    text = out.decode("utf-8")
    assert (code, err) == (0, "")
    assert not any(control in text for control in "\x1b\x7f\u009b\u202e")
    lines = text.splitlines()
    assert "owner: m\\x1b[31m\\x7f\\u009b\\u202e.pietto table result" in lines
    # Every canonical record line still decodes to the JSON document's values.
    document = emission_public.decode_public(run(arguments)[1])
    request = document["request"]
    start = lines.index(f"sources ({len(request['sources'])}):") + 1
    sources = lines[start : start + len(request["sources"])]
    assert [json.loads(line) for line in sources] == request["sources"]
    contract = next(line for line in lines if line.startswith("contract: "))
    assert json.loads(contract.removeprefix("contract: ")) == request["contract"]
    assert [source["module"] for source in request["sources"]] == [module]
    assert "\\u001b[31m\\u007f\\u009b\\u202e.pietto" in sources[0]


@pytest.mark.parametrize("target", TARGETS)
def test_failure_messages_never_echo_roots_or_raw_input(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, name=SENTINEL)
    (root / "contract.json").write_text('{"format": "' + SENTINEL + '"')
    code, out, err = run(argv(root, target))
    assert code == 2 and SENTINEL not in out.decode() and err == ""
    code, out, err = run(argv(root, target, format="text"))
    assert (code, out) == (2, b"") and SENTINEL not in err
    assert err.startswith(
        "pietto.sql-emission.v1 INPUT_REJECTED\nerror emission_contract_schema:"
    )
    code, out, err = run(argv(tmp_path / ("nope-" + SENTINEL), target))
    assert code == 2 and SENTINEL not in out.decode()
    # Control characters in a source diagnostic are escaped in text presentation.
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    (root / "main.pietto").write_text(
        (root / "main.pietto").read_text(encoding="utf-8") + "table \x1b[31mbad:\n",
        encoding="utf-8",
    )
    code, out, err = run(argv(root, target, format="text"))
    assert code == 1 and "\x1b" not in err and "\\x1b" in err
    # So are C1 controls (CSI here) and bidi controls (RIGHT-TO-LEFT OVERRIDE).
    source = (root / "main.pietto").read_text(encoding="utf-8")
    for control in ("\u009b", "\u202e"):
        (root / "main.pietto").write_text(
            source.replace("\x1b[31m", control), encoding="utf-8"
        )
        code, out, err = run(argv(root, target, format="text"))
        assert code == 1 and control not in err
        assert f"Unexpected '\\u{ord(control):04x}'" in err


@pytest.mark.parametrize("target", TARGETS)
def test_output_file_is_the_exact_artifact_and_replacement_is_atomic(
    tmp_path: Path, target: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    root, item = project(tmp_path, target)
    expected = api_bytes(tmp_path, item)
    elsewhere = tmp_path / "cwd"
    elsewhere.mkdir()
    monkeypatch.chdir(elsewhere)
    # Ordinary cwd-relative output interpretation, not project containment.
    code, out, err = run(argv(root, target, output="out/artifact.json"))
    assert code == 2 and kinds(out) == [("output_path", None)]
    (elsewhere / "out").mkdir()
    code, out, err = run(argv(root, target, output="out/artifact.json"))
    assert (code, out, err) == (0, expected, "")
    assert (elsewhere / "out" / "artifact.json").read_bytes() == expected
    assert (
        emission_public.decode_public(
            (elsewhere / "out" / "artifact.json").read_bytes()
        )["status"]
        == "VERIFIED"
    )
    assert sorted(p.name for p in (elsewhere / "out").iterdir()) == ["artifact.json"]
    # Existing destination is replaced; text stdout with the JSON file.
    existing = tmp_path / "existing.json"
    existing.write_bytes(b"stale")
    code, out, err = run(argv(root, target, format="text", output=str(existing)))
    assert (code, err) == (0, "") and out.startswith(
        b"pietto.sql-emission.v1 VERIFIED\n"
    )
    assert existing.read_bytes() == expected
    assert not tuple(tmp_path.glob("*.tmp"))
    # Only VERIFIED publishes: a failure leaves an existing destination unchanged.
    existing.write_bytes(b"stale")
    arguments = argv(root, target, kind="query", output=str(existing))
    assert run(arguments)[0] == 2 and existing.read_bytes() == b"stale"
    absent = tmp_path / "absent.json"
    arguments = argv(root, target, kind="query", output=str(absent))
    assert run(arguments)[0] == 2 and not absent.exists()
    # Unsuitable destinations are rejected before compilation or mutation.
    (tmp_path / "dir.json").mkdir()
    os.symlink(existing, tmp_path / "link.json")
    for destination in (
        tmp_path / "dir.json",
        tmp_path / "link.json",
        tmp_path / "missing" / "x.json",
    ):
        code, out, err = run(argv(root, target, output=str(destination)))
        assert code == 2 and kinds(out) == [("output_path", None)]
    assert existing.read_bytes() == b"stale"


@pytest.mark.skipif(
    sys.platform == "win32", reason="needs POSIX directory permissions and names"
)
@pytest.mark.parametrize("presentation", ["json", "text"])
@pytest.mark.parametrize(
    "case", ["unsearchable-parent", "link-loop-parent", "name-too-long"]
)
def test_an_uninspectable_destination_is_an_output_write_error(
    tmp_path: Path, case: str, presentation: str
) -> None:
    root, _ = project(tmp_path, "postgres")
    locked = tmp_path / "locked"
    if case == "unsearchable-parent":
        if os.geteuid() == 0:
            pytest.skip("needs POSIX directory permissions that bind the user")
        locked.mkdir()
        (locked / "artifact.json").write_bytes(b"stale")
        locked.chmod(0)
        destination = locked / "artifact.json"
    elif case == "link-loop-parent":
        os.symlink(tmp_path / "loop-b", tmp_path / "loop-a")
        os.symlink(tmp_path / "loop-a", tmp_path / "loop-b")
        destination = tmp_path / "loop-a" / "artifact.json"
    else:
        longest = os.pathconf(tmp_path, "PC_NAME_MAX")
        destination = tmp_path / f"{'a' * (longest + 1 - len('.json'))}.json"
    arguments = argv(root, "postgres", output=str(destination))
    if presentation == "text":
        arguments += ["--format", "text"]
    try:
        code, out, err = run(arguments)
    finally:
        if locked.exists():
            locked.chmod(0o700)
    if case == "unsearchable-parent":
        assert (locked / "artifact.json").read_bytes() == b"stale"
    if presentation == "json":
        assert (code, err) == (2, "")
        assert [(e["kind"], e["message"]) for e in failure(out)["cli_errors"]] == [
            ("output_write", "Output file could not be written.")
        ]
    else:
        assert (code, out) == (2, b"")
        assert err.startswith(
            "pietto.sql-emission.v1 INPUT_REJECTED\n"
            "error output_write: Output file could not be written.\n"
        )
    assert not tuple(tmp_path.rglob("*.tmp"))


@pytest.mark.skipif(
    sys.platform == "win32", reason="Windows limits the whole path, not one name"
)
def test_output_file_accepts_the_longest_file_name_the_os_accepts(
    tmp_path: Path,
) -> None:
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    longest = os.pathconf(tmp_path, "PC_NAME_MAX")
    output = tmp_path / f"{'a' * (longest - len('.json'))}.json"
    assert run(argv(root, "postgres", output=str(output))) == (0, expected, "")
    assert output.read_bytes() == expected
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX permission bits")
def test_output_file_mode_follows_the_umask_and_a_replaced_file_keeps_its_bits(
    tmp_path: Path,
) -> None:
    if sys.platform == "linux":
        # A default ACL a shared base directory passes on would override the
        # umask and mask the group bits of every new file.
        for name in ("system.posix_acl_default", "system.posix_acl_access"):
            try:
                os.removexattr(tmp_path, name)
            except OSError as error:
                if error.errno not in {errno.ENODATA, errno.ENOTSUP, errno.EOPNOTSUPP}:
                    raise
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    # A new file gets 0o666 less the umask; a replaced file keeps its own bits,
    # neither narrowed by the umask nor widened to it (only its owner bits
    # elsewhere than on Linux).
    cases = ((0o022, None, 0o644), (0o077, None, 0o600))
    cases += ((0o077, 0o664, 0o664 if sys.platform == "linux" else 0o600),)
    cases += ((0o022, 0o600, 0o600),)
    for umask, existing, mode in cases:
        output = tmp_path / f"artifact-{umask:03o}-{existing}.json"
        if existing is not None:
            output.write_bytes(b"stale")
            output.chmod(existing)
        previous = os.umask(umask)
        try:
            result = run(argv(root, "postgres", output=str(output)))
        finally:
            os.umask(previous)
        assert result == (0, expected, "")
        assert output.read_bytes() == expected
        assert stat.S_IMODE(output.stat().st_mode) == mode, (umask, existing)
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.parametrize("presentation", ["json", "text"])
def test_a_read_only_destination_is_refused_as_an_output_write_error(
    tmp_path: Path, presentation: str
) -> None:
    root, _ = project(tmp_path, "postgres")
    output = tmp_path / "artifact.json"
    output.write_bytes(b"stale")
    output.chmod(0o444)
    if os.access(output, os.W_OK):
        pytest.skip("this user may write a read-only file")
    before = output.stat()
    arguments = argv(root, "postgres", output=str(output))
    if presentation == "text":
        arguments += ["--format", "text"]
    code, out, err = run(arguments)
    if presentation == "json":
        assert (code, err) == (2, "")
        assert out == (
            b'{"artifact":null,"blockers":[],"cli_errors":[{"kind":"output_write",'
            b'"message":"Output file is read-only.","path":null}],"diagnostics":[],'
            b'"format":"pietto.sql-emission.v1","status":"INPUT_REJECTED"}\n'
        )
        assert failure(out)["status"] == "INPUT_REJECTED"
    else:
        assert (code, out, err) == (
            2,
            b"",
            "pietto.sql-emission.v1 INPUT_REJECTED\n"
            "error output_write: Output file is read-only.\n",
        )
    assert output.read_bytes() == b"stale"
    after = output.stat()
    assert (after.st_mode, after.st_ino) == (before.st_mode, before.st_ino)
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.parametrize("target", TARGETS)
def test_protected_inputs_and_their_aliases_are_never_replaced(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "N_imported_chain", "bag")
    (root / "unrelated.pietto").write_text(
        "shape Extra:\n    id: Int\n", encoding="utf-8"
    )
    os.symlink(root, tmp_path / "alias")
    (tmp_path / "hard-main.pietto").hardlink_to(root / "main.pietto")
    (tmp_path / "hard-contract.json").hardlink_to(root / "contract.json")
    (tmp_path / "hard-config.toml").hardlink_to(root / "pietto.toml")
    protected = [
        root / "pietto.toml",
        root / "main.pietto",
        root / "a.pietto",
        root / "b.pietto",
        root / "unrelated.pietto",
        root / "contract.json",
        tmp_path / "hard-main.pietto",
        tmp_path / "hard-contract.json",
        tmp_path / "hard-config.toml",
        tmp_path / "alias" / "pietto.toml",
        tmp_path / "alias" / "a.pietto",
        tmp_path / "alias" / "contract.json",
        tmp_path / "project" / ".." / "project" / "b.pietto",
        Path(os.path.relpath(root / "main.pietto")),
    ]
    facts = {path: (path.read_bytes(), os.stat(path).st_ino) for path in protected}
    for destination in protected:
        code, out, err = run(argv(root, target, kind="query", output=str(destination)))
        assert (code, err) == (2, ""), destination
        assert kinds(out) == [("output_path", None)], destination
        assert (
            "differ from the project configuration"
            in failure(out)["cli_errors"][0]["message"]
        )
    assert {
        path: (path.read_bytes(), os.stat(path).st_ino) for path in protected
    } == facts
    # A different file with the same spelling elsewhere is not protected.
    other = tmp_path / "other"
    other.mkdir()
    code, out, err = run(
        argv(root, target, kind="query", output=str(other / "main.pietto"))
    )
    assert code == 0 and (other / "main.pietto").read_bytes() == out


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX directory permissions")
@pytest.mark.parametrize("present", [True, False])
def test_a_refused_temporary_file_open_leaves_nothing_to_remove(
    tmp_path: Path, present: bool
) -> None:
    """A directory that refuses the temporary file: one write error, nothing to remove."""
    if os.geteuid() == 0:
        pytest.skip("needs POSIX directory permissions that bind the user")
    root, _ = project(tmp_path, "postgres")
    sealed = tmp_path / "sealed"
    sealed.mkdir()
    destination = sealed / "artifact.json"
    if present:
        destination.write_bytes(b"stale")
    sealed.chmod(0o500)
    try:
        code, out, err = run(argv(root, "postgres", output=str(destination)))
    finally:
        sealed.chmod(0o700)
    assert (code, err) == (2, "")
    assert [(e["kind"], e["message"]) for e in failure(out)["cli_errors"]] == [
        ("output_write", "Output file could not be written.")
    ]
    assert sorted(p.name for p in sealed.iterdir()) == (
        ["artifact.json"] if present else []
    )
    if present:
        assert destination.read_bytes() == b"stale"


def test_stdout_failure_is_not_success_and_never_rolls_back_a_replaced_file(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Stubbed stream fault: the write/flush of the presentation fails."""
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    destination = tmp_path / "artifact.json"

    class BrokenBuffer:
        def write(self, data: bytes) -> int:
            raise OSError(errno.EPIPE, "broken pipe")

    class BrokenStdout:
        buffer = BrokenBuffer()

        def write(self, text: str) -> int:
            raise OSError(errno.EPIPE, "broken pipe")

        def flush(self) -> None:
            return None

    err = io.StringIO()
    monkeypatch.setattr(sys, "stdout", BrokenStdout())
    with contextlib.redirect_stderr(err):
        code = cli.main(argv(root, "postgres", output=str(destination)))
    assert code == 2 and destination.read_bytes() == expected
    assert err.getvalue() == (
        "pietto emit-sql: error: standard output could not be written;"
        " the replaced artifact file is kept\n"
    )
    err = io.StringIO()
    with contextlib.redirect_stderr(err):
        code = cli.main(argv(root, "postgres"))
    assert code == 2 and err.getvalue() == (
        "pietto emit-sql: error: standard output could not be written\n"
    )

    # A closed descriptor 1 leaves sys.stdout None, and a stream may fail only
    # in every flush: each is the same failure, reported exactly once.
    class FullStdout(io.StringIO):
        def flush(self) -> None:
            raise OSError(errno.ENOSPC, "no space")

    for stdout in (None, FullStdout()):
        monkeypatch.setattr(sys, "stdout", stdout)
        for arguments in (argv(root, "postgres"), argv(root, "postgres") + ["--help"]):
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                code = cli.main(arguments)
            assert code == 2 and err.getvalue() == (
                "pietto emit-sql: error: standard output could not be written\n"
            )
    # A stream without a binary buffer still receives the exact UTF-8 text.
    plain = io.StringIO()
    monkeypatch.setattr(sys, "stdout", plain)
    assert cli.main(argv(root, "postgres")) == 0
    assert plain.getvalue().encode("utf-8") == expected


@pytest.mark.parametrize("target", TARGETS)
def test_independent_decoder_refuses_corrupted_console_output(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "R_fixed_direct", "table_bind")
    code, out, err = run(argv(root, target, literal_policy="bind-safe"))
    document = json.loads(out)

    def corrupted(**changes: Any) -> bytes:
        value = json.loads(out)
        for key, change in changes.items():
            value[key] = change(value[key])
        return json.dumps(value, ensure_ascii=False).encode("utf-8")

    for data in (
        corrupted(sql=lambda s: s.replace("SELECT", "DELETE", 1)),
        corrupted(sql=lambda s: s + " "),
        corrupted(fixed_values=lambda v: []),
        corrupted(fixed_values=lambda v: v[:-1]),
        corrupted(parameter_uses=lambda v: v[1:]),
        corrupted(parameter_uses=lambda v: [{**v[0], "server_index": 99}, *v[1:]]),
        corrupted(ranges=lambda v: [{**v[0], "end": v[0]["end"] + 1}, *v[1:]]),
        corrupted(columns=lambda v: []),
        json.dumps({**json.loads(out), "extra": 1}).encode(),
        b'{"format": "pietto.sql-emission.v1", "status": "INPUT_REJECTED", "artifact": null, "blockers": [], "diagnostics": [], "cli_errors": [{"kind": "surprise", "message": "m", "path": null}]}',
    ):
        with pytest.raises(ValueError):
            emission_public.decode_public(data)
    assert emission_public.decode_public(out)["sql"] == document["sql"]


def test_real_subprocess_streams_and_exit_codes(tmp_path: Path) -> None:
    """A genuine child process from an unrelated working directory."""
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    elsewhere = tmp_path / "cwd"
    elsewhere.mkdir()
    command = [
        sys.executable,
        "-c",
        "from pietto.cli import main; raise SystemExit(main())",
    ]
    env = {**os.environ, "PYTHONIOENCODING": "ascii"}
    result = subprocess.run(
        command + argv(root, "postgres", output="artifact.json"),
        cwd=elsewhere,
        env=env,
        capture_output=True,
        check=False,
    )
    assert (result.returncode, result.stderr) == (0, b"")
    assert (
        result.stdout == expected
        and (elsewhere / "artifact.json").read_bytes() == expected
    )
    result = subprocess.run(
        command + argv(root, "postgres", format="text"),
        cwd=elsewhere,
        env=env,
        capture_output=True,
        check=False,
    )
    assert result.returncode == 0 and result.stderr == b""
    assert result.stdout.decode("utf-8").startswith("pietto.sql-emission.v1 VERIFIED\n")
    assert json.loads(expected)["sql"].encode("utf-8") in result.stdout
    result = subprocess.run(
        command + argv(root, "postgres", kind="query", format="text"),
        cwd=elsewhere,
        env=env,
        capture_output=True,
        check=False,
    )
    assert (result.returncode, result.stdout) == (2, b"")
    # stderr is a text stream, so it keeps the platform's newline convention.
    assert result.stderr.startswith(
        b"pietto.sql-emission.v1 INPUT_REJECTED" + os.linesep.encode("ascii")
    )
    result = subprocess.run(
        command + argv(root, "postgres", kind="query"),
        cwd=elsewhere,
        env=env,
        capture_output=True,
        check=False,
    )
    assert (result.returncode, result.stderr) == (2, b"")
    assert kinds(result.stdout) == [("emission_selector", None)]


def test_postgres_example_exports_the_document_reported_by_capabilities(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Copy the documented project and run its commands outside the checkout."""
    commands = guide_commands()
    (report,) = (args for _, *args in commands if args[0] == "capabilities")
    project = Path(report[report.index("--project") + 1])
    (emit,) = (
        args
        for _, *args in commands
        if args[0] == "emit-sql" and project.as_posix() in args
    )
    shutil.copytree(REPO_ROOT / project, tmp_path / project)
    monkeypatch.chdir(tmp_path)
    code, out, err = run(emit)
    assert (code, err) == (0, "")
    document = emission_public.decode_public(out)
    assert document["request"]["owner"] == {
        "module": "main.pietto",
        "kind": "query",
        "name": "order_totals",
    }
    code, text, err = run([*emit, "--format", "text", "--output", "totals.json"])
    assert (code, err) == (0, "") and text.startswith(
        b"pietto.sql-emission.v1 VERIFIED\n"
    )
    assert (tmp_path / "totals.json").read_bytes() == out
    code, report_out, err = run(report)
    assert (code, err) == (0, "")
    facts = json.loads(report_out)
    assert facts["check"]["ok"] is True
    assert facts["sql_emission"]["status"] == document["status"] == "VERIFIED"
    assert (
        facts["execution"]["limitation"]
        == facts["result_reading"]["limitation"]
        == "unknown"
    )


# --- precise refusal reasons, places and remedies --------------------------------

REASONS_SOURCE = """shape Item:
    id: Int
    label: Text
    qty: Int
    price: Float
    amount: Decimal(10, 2)
    item_key = unique(id)

source items: Item = postgres.table("fixture.items")

query aggregates:
    from items
    group by qty
    select:
        qty
        a = sum(amount)
        b = count_distinct(price)
        c = max(amount)
        d = sum(amount * qty)

query ratio_group:
    from ranked
    group by pr
    select:
        pr
        n = count()

query renamed:
    from items
    select:
        item = label
    order by item, None is None

query arithmetic:
    from items
    select:
        d = qty * 0 + 9223372036854775807 + 1

query plain:
    from items
    select:
        id

table ranked:
    from items
    select:
        pr = percent_rank() window(order by qty)
"""


def _reasons_contract(**changes: Any) -> dict[str, Any]:
    int_range = {"kind": "int_range", "min": "0", "max": "100"}
    representations = {
        "id": {"storage": {"kind": "pg_int8"}, "domain": int_range},
        "label": {
            "storage": {"kind": "pg_text"},
            "domain": {
                "kind": "text",
                "max_characters": 64,
                "encoding": "UTF8",
                "collation": "C",
                "padding": "NO PAD",
            },
        },
        "qty": {"storage": {"kind": "pg_int8"}, "domain": int_range},
        "price": {
            "storage": {"kind": "pg_float8"},
            "domain": {"kind": "finite_float", "format": "binary64"},
        },
        "amount": {
            "storage": {"kind": "pg_numeric", "precision": 10, "scale": 2},
            "domain": {"kind": "decimal", "precision": 10, "scale": 2},
        },
    }
    contract: dict[str, Any] = {
        "format": "pietto.emission-contract.v1",
        "target": {"family": "postgres", "release": "18.7"},
        "sources": [
            {
                "selector": {
                    "module": "main.pietto",
                    "kind": "source",
                    "name": "items",
                },
                "relation": {"namespace": "fixture", "name": "items"},
                "scan": "relation_rows",
                "fields": [
                    {
                        "ordinal": ordinal,
                        "name": name,
                        "column": name,
                        "representation": {**value, "nullable": False},
                    }
                    for ordinal, (name, value) in enumerate(representations.items())
                ],
                "premises": [
                    {"key": "row_domain_matches", "scope": "source", "value": True},
                    {"key": "read_only_object", "scope": "source", "value": True},
                ],
            }
        ],
        "environment": [
            {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
            {
                "key": "operator_environment",
                "scope": "statement",
                "value": "builtin_only",
            },
            {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"},
        ],
    }
    contract.update(changes)
    return contract


def _reasons_project(tmp_path: Path, contract: dict[str, Any]) -> Path:
    root = tmp_path / "reasons"
    root.mkdir(exist_ok=True)
    (root / "pietto.toml").write_text(probe.CONFIG)
    (root / "main.pietto").write_text(REASONS_SOURCE, encoding="utf-8")
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    return root


def _reasons(tmp_path: Path, name: str, contract: dict[str, Any]) -> tuple[int, str]:
    arguments = argv(_reasons_project(tmp_path, contract), "postgres", kind="query")
    arguments[8] = name
    code, out, err = run([*arguments, "--format", "text"])
    assert out == b""
    return code, err


REASONS_REFUSED = """
query compared:
    from items
    where now() >= "2024-3-1"
    select id

query joined_forms:
    from items
    let other = items
    left join other on items.id == other.id and lower(other.label) == "x"
    where lower(other.label) == "x" or other.id is None
    select a = items.id, b = other.qty
"""


def test_a_refused_form_is_named_at_its_place_with_the_way_past_it(
    tmp_path: Path,
) -> None:
    root = _reasons_project(tmp_path, _reasons_contract())
    (root / "main.pietto").write_text(
        REASONS_SOURCE + REASONS_REFUSED, encoding="utf-8"
    )
    arguments = argv(root, "postgres", kind="query")

    # The refused form is the one blocker, at the form, and its word names the
    # clause: no operator, SELECT item or `on` blocker follows from it.
    arguments[8] = "compared"
    assert run([*arguments, "--format", "text"])[::2] == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1003 UNSUPPORTED_RULE: comparison_types_not_admitted (main.pietto:51:5)\n"
        "  hint: Compare two values of one type and carrier, or two numbers: an Int, a"
        " Decimal and a Float compare with each other. A Date"
        " or Timestamp also compares with the other of the two and with a Text literal"
        ' that writes its value in full, such as "2024-03-01" or "2024-03-01 12:30:00".'
        " In place of any other Text literal beside a Date field, read a header"
        " parameter of the field's type, such as"
        " `query q(since: Date):` with `where shipped >= since`;"
        f" otherwise, {probe.SINGLE_FILE}.\n",
    )
    arguments[8] = "joined_forms"
    code, out, err = run(arguments)
    assert (code, err) == (0, ""), err
    assert out.count(b"lower(") == 2


def test_blockers_name_their_own_reason_place_and_remedy(tmp_path: Path) -> None:
    contract = _reasons_contract()
    # A window distribution result groups on PostgreSQL (E6), as a plain
    # Float field does.
    # So does every aggregate of Decimals.
    arguments = argv(_reasons_project(tmp_path, contract), "postgres", kind="query")
    for name in ("ratio_group", "aggregates"):
        arguments[8] = name
        code, text, err = run([*arguments, "--format", "text"])
        assert (code, err) == (0, ""), name
        assert text.startswith(b"pietto.sql-emission.v1 VERIFIED\n")
    # A plan-stage refusal is at its key, not the whole declaration.
    assert _reasons(tmp_path, "renamed", contract) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1003 UNSUPPORTED_RULE: order_by_evidence_missing"
        " (main.pietto:32:20)\n"
        "  hint: without GROUP BY, a key must be an input field, an expression,"
        " a let name or a SELECT output, with every part of a known type that"
        " orders\n",
    )
    assert _reasons(tmp_path, "arithmetic", contract) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1002 REPRESENTATION: arithmetic_result_out_of_range"
        " (main.pietto:37:9)\n"
        "  hint: every value of this result lies outside a signed 64-bit"
        " integer, so PostgreSQL's checked bigint operation could only fail\n",
    )
    # Premise and target refusals name the reviewed value to write.
    assert _reasons(
        tmp_path,
        "plain",
        _reasons_contract(
            target={"family": "postgres", "release": "17.0"}, environment=[]
        ),
    ) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1003 UNSUPPORTED_RULE: target_release_mismatch\n"
        '  hint: the reviewed postgres release is "18.7"\n'
        "blocker PIE-B1004 MISSING_EVIDENCE: client_encoding_premise_missing\n"
        '  hint: add {"key":"client_encoding","scope":"statement","value":"UTF8"}'
        ' to "environment"\n',
    )
    # A source mapping that leaves a field out is at the source declaration,
    # related to the missing shape field.
    dropped = _reasons_contract()
    del dropped["sources"][0]["fields"][4]
    code, err = _reasons(tmp_path, "plain", dropped)
    assert (code, err) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1001 SOURCE_REALIZATION:"
        " contract_fields_mismatch (main.pietto:9:1)\n"
        "  related: main.pietto:6:5\n"
        '  hint: map every field of the source\'s shape once in "fields", in shape'
        " order; related lists each field that is not at its place there, beginning"
        " with the first one left out or out of order\n",
    )
    arguments = argv(tmp_path / "reasons", "postgres", kind="query")
    arguments[8] = "plain"
    blocker = failure(run(arguments)[1])["blockers"][0]
    assert (blocker["location"], blocker["related"]) == (
        {
            "path": "main.pietto",
            "line": 9,
            "column": 1,
            "end_line": 9,
            "end_column": 53,
        },
        [
            {
                "path": "main.pietto",
                "line": 6,
                "column": 5,
                "end_line": 6,
                "end_column": 27,
            }
        ],
    )
    # A JOIN that reads the left-out field is refused at the same source.
    (tmp_path / "reasons" / "main.pietto").write_text(
        REASONS_SOURCE + "\nquery joined:\n    from items\n    let other = items\n"
        "    inner join other on items.id == other.id\n    select:\n"
        "        a = items.id\n",
        encoding="utf-8",
    )
    arguments[8] = "joined"
    assert [
        (blocker["subject"]["detail"], blocker["location"]["line"])
        for blocker in failure(run(arguments)[1])["blockers"]
    ] == [
        ("contract_field_missing", 9),
        ("contract_fields_mismatch", 9),
    ]
    # The fields after a missing one are not at their place either. Where two
    # are exchanged, only these two are not.
    for kept, places in (((0, 2, 3, 4), (3, 4, 5, 6)), ((0, 2, 1, 3, 4), (3, 4))):
        moved = _reasons_contract()
        fields = moved["sources"][0]["fields"]
        moved["sources"][0]["fields"] = [fields[ordinal] for ordinal in kept]
        code, err = _reasons(tmp_path, "plain", moved)
        related = ", ".join(f"main.pietto:{line}:5" for line in places)
        assert (code, f"  related: {related}\n  hint: map every" in err) == (1, True)


def test_a_plain_decimal_field_names_the_decimal_type_to_declare(
    tmp_path: Path,
) -> None:
    """The contract's numeric column is matched against the field's own
    precision and scale, which a plain `Decimal` lacks."""

    root = _reasons_project(tmp_path, _reasons_contract())
    plain = REASONS_SOURCE.replace("amount: Decimal(10, 2)", "amount: Decimal")
    (root / "main.pietto").write_text(plain, encoding="utf-8")
    arguments = argv(root, "postgres", kind="query")
    arguments[8] = "plain"
    code, out, err = run([*arguments, "--format", "text"])
    assert (code, out) == (1, b"")
    assert err == (
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1004 MISSING_EVIDENCE: decimal_parameters_missing"
        " (main.pietto:6:5)\n"
        "  hint: Declare this field, or the type alias it uses, as Decimal(p, s)"
        " with the precision and scale of its column, such as Decimal(12, 2); a"
        " plain Decimal has none to match the contract.\n"
    )
    # What the hint says to write emits.
    (root / "main.pietto").write_text(REASONS_SOURCE, encoding="utf-8")
    assert run(arguments)[0] == 0


def test_selection_and_contract_errors_name_their_fault(tmp_path: Path) -> None:
    root = _reasons_project(tmp_path, _reasons_contract())

    def message(
        *replacements: tuple[int, str],
        contract: str = "contract.json",
        dialect: str = "postgres",
    ) -> str:
        arguments = argv(root, dialect, kind="query", emission_contract=contract)
        arguments[8] = "plain"
        for position, value in replacements:
            arguments[position] = value
        code, out, err = run(arguments)
        document = failure(out)
        assert (code, err, len(document["cli_errors"])) == (2, "", 1)
        error = document["cli_errors"][0]
        return f"{error['kind']} {error['path']}: {error['message']}"

    assert message((4, "models\\main.pietto")) == (
        "emission_selector None: No project module matches --module; project"
        " modules: main.pietto. --module uses / as the separator."
    )
    assert message((6, "table")) == (
        "emission_selector None: main.pietto declares no table named by --name;"
        " its tables: ranked."
    )
    assert message((8, "absent")) == (
        "emission_selector None: main.pietto declares no query named by --name;"
        " its queries: aggregates, arithmetic, plain, ratio_group, renamed."
    )

    def contract_message(data: bytes, dialect: str = "postgres") -> str:
        (root / "variant.json").write_bytes(data)
        return message(contract="variant.json", dialect=dialect)

    contract = _reasons_contract()
    assert contract_message(b"\xef\xbb\xbf" + json.dumps(contract).encode()) == (
        "emission_contract_schema None: Emission contract starts with a UTF-8"
        " byte-order mark; save it as UTF-8 without BOM."
    )
    # The reason is the json module's; this one reads the same on 3.12 and 3.13.
    assert contract_message(b'{"format": 1') == (
        "emission_contract_schema None: Invalid JSON emission input: Expecting"
        " ',' delimiter (line 1, column 13)."
    )
    # Each dialect's reader refuses bytes whose arrays or objects nest deeper
    # than 128 levels outside strings before json reads them, so json's own
    # limit, which differs between interpreters, no longer picks the reason.
    for dialect in ("postgres", "duckdb", "sqlite"):
        assert contract_message(b"[" * 128 + b"x", dialect) == (
            "emission_contract_schema None: Invalid JSON emission input: Expecting"
            " value (line 1, column 129)."
        )
        assert contract_message(b"[" * 127 + b'"\\"[{"x', dialect) == (
            "emission_contract_schema None: Invalid JSON emission input: Expecting"
            " ',' delimiter (line 1, column 134)."
        )
        for deeper in (b"[" * 129 + b"x", b'{"a":' * 129 + b"x", b"[" * 100_000):
            assert contract_message(deeper, dialect) == (
                "emission_contract_schema None: Emission contract nests deeper"
                " than 128 levels."
            )
        # The UTF-8 checks come first: deep bytes that start with a byte-order
        # mark or are not UTF-8 keep those reasons.
        assert contract_message(b"\xef\xbb\xbf" + b"[" * 129, dialect) == (
            "emission_contract_schema None: Emission contract starts with a UTF-8"
            " byte-order mark; save it as UTF-8 without BOM."
        )
        assert contract_message(b"\xff" + b"[" * 129, dialect) == (
            "emission_contract_schema None: Emission contract must be valid UTF-8."
        )
    # Valid UTF-8 JSON whose number overflows, or whose integer is longer
    # than Python reads, names that fault.
    assert contract_message(b'{"format": 1e400}') == (
        "emission_contract_schema None: Emission contract numbers must be finite."
    )
    assert contract_message(b'{"format": ' + b"1" * 5000 + b"}") == (
        "emission_contract_schema None: Invalid JSON emission input: Exceeds the"
        " limit (4300 digits) for integer string conversion: value has 5000"
        " digits."
    )
    # Valid UTF-8 whose escape stands for an unpaired surrogate.
    assert contract_message(b'{"format": "\\ud800"}') == (
        "emission_contract_schema None: Emission contract strings must not hold"
        " a lone surrogate escape (\\uD800-\\uDFFF)."
    )
    assert contract_message(b'{"format": "\xff"}') == (
        "emission_contract_schema None: Emission contract must be valid UTF-8."
    )
    assert contract_message(json.dumps({**contract, "note": 1}).encode()) == (
        "emission_contract_schema None: Invalid emission contract object: 1"
        " unexpected key; expected exactly the keys: format, target, sources,"
        " environment."
    )
    source = contract["sources"][0]
    missing = {
        **contract,
        "sources": [{k: v for k, v in source.items() if k != "scan"}],
    }
    assert contract_message(json.dumps(missing).encode()) == (
        "emission_contract_schema sources/0/scan: Invalid emission contract"
        " object: missing key scan; expected exactly the keys: selector, relation,"
        " scan, fields, premises."
    )
    renamed = json.loads(json.dumps(contract))
    renamed["sources"][0]["fields"][0]["name"] = "ident"
    assert contract_message(json.dumps(renamed).encode()) == (
        "emission_selector sources/0/fields/0/name: Field ordinal 0 must be named id."
    )
    elsewhere = json.loads(json.dumps(contract))
    elsewhere["sources"][0]["selector"]["name"] = "ghost"
    assert contract_message(json.dumps(elsewhere).encode()) == (
        "emission_selector sources/0/selector: main.pietto declares no source of"
        " the selector's name; its sources: items."
    )
    # An empty selector key or another kind names that key and what it takes.
    for key, value, expected in (
        (
            "module",
            "",
            "Source selector module must be a non-empty string; modules with"
            " sources: main.pietto.",
        ),
        ("name", "", "Source selector name must be a non-empty string."),
        ("kind", "table", 'Source selector kind must be "source".'),
    ):
        broken = json.loads(json.dumps(contract))
        broken["sources"][0]["selector"][key] = value
        assert contract_message(json.dumps(broken).encode()) == (
            f"emission_selector sources/0/selector/{key}: {expected}"
        )


def test_wrong_schema_and_empty_root_name_the_next_step(tmp_path: Path) -> None:
    root = _reasons_project(tmp_path, _reasons_contract())
    (root / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    code, out, err = run(argv(root, "postgres", kind="query"))
    assert (code, err) == (2, "") and failure(out)["cli_errors"] == [
        {
            "kind": "config_schema",
            "message": "emit-sql --project needs schema_version = 2 (explicit"
            " modules); this project uses schema_version 1. Set schema_version = 2"
            " and declare the names a file uses from another file with import and"
            " export.",
            "path": "pietto.toml",
        }
    ]
    # An integer too long for tomllib is a configuration error, not a root
    # that could not be pinned.
    (root / "pietto.toml").write_text(f"schema_version = 2\nx = {'9' * 5000}\n")
    code, out, err = run(argv(root, "postgres", kind="query"))
    assert (code, err) == (2, "") and failure(out)["cli_errors"] == [
        {
            "kind": "config_parse",
            "message": "Project configuration TOML is invalid: Exceeds the limit"
            " (4300 digits) for integer string conversion: value has 5000 digits.",
            "path": "pietto.toml",
        }
    ]
    for project_argument in ("--project=", "--project"):
        arguments = argv("", "postgres", kind="query")
        if project_argument == "--project=":
            arguments[1:3] = ["--project="]
        code, out, err = run(arguments)
        assert (code, err) == (2, "") and failure(out)["cli_errors"] == [
            {
                "kind": "usage",
                "message": "argument --project: Project root must be a non-empty path.",
                "path": None,
            }
        ]


def test_a_package_root_emits_only_its_root_package_tables_and_queries(
    tmp_path: Path,
) -> None:
    """PC6: a schema-4 root compiles its whole package tree. The root package
    (mount ``.``) keeps each module's path, so each root owner emits the
    document of the schema-2 project with the same modules, the dependency's
    at its K, and ``--all`` is that project's batch without the dependency's
    same-named table, which is no owner; every manifest is protected from
    ``--output``."""
    root, _ = project(tmp_path, "postgres", "N_imported_chain", "bag")
    single, batch = argv(root, "postgres", kind="query"), batch_argv(root, "postgres")
    model = (
        'shape Row:\n    id: Int\nsource rows: Row = postgres.table("model.rows")\n'
        "table result:\n    from rows\n    select:\n        id\n"
    ).encode()
    assets = tuple(
        (path.name, path.read_bytes()) for path in sorted(root.glob("*.pietto"))
    )
    (root / "deps" / "model").mkdir(parents=True)
    (root / "deps" / "model" / "model.pietto").write_bytes(model)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto", "deps/model/*.pietto"]\n'
    )
    expected = run(single)
    twin = batch_document(run(batch)[1])
    # The twin batch is BLOCKED: its contract has no source of the dependency.
    assert expected[0] == 0 and twin["status"] == "BLOCKED"
    owners = [
        i for i in twin["items"] if i["owner"]["module"] != "deps/model/model.pietto"
    ]
    assert len(owners) == len(twin["items"]) - 1
    package_tree._write_package_tree(
        root,
        package_tree._TreePackage(
            "deps/model", "model", assets=(("model.pietto", model),)
        ),
        package_tree._TreePackage(
            ".", "shop", assets=assets, dependencies=("deps/model",)
        ),
    )
    assert run(single) == expected
    code, out, err = run(batch)
    assert (code, err) == (0, "") and batch_document(out) == {
        **twin,
        "status": "VERIFIED",
        "items": [
            {**item, "path": f"artifacts/{index:06d}.json"}
            for index, item in enumerate(owners)
        ],
    }
    selector = argv(root, "postgres")
    selector[selector.index("main.pietto")] = "deps/model/model.pietto"
    code, out, err = run(selector)
    dependency = {
        "kind": "emission_selector",
        "message": "deps/model/model.pietto is a module of dependency package"
        " example/model@1.0.0; emit-sql --project emits only the root"
        " package's tables and queries.",
        "path": None,
    }
    assert (code, err) == (2, "") and failure(out)["cli_errors"] == [dependency]
    # `--all` says the same of a dependency's module, and of a selection that
    # matches nothing that no owner matches, exported or not.
    for module, error in (
        ("deps/model/model.pietto", dependency),
        (
            "nosuch.pietto",
            {
                "kind": "emission_selector",
                "message": "No project owner matches the supplied selectors.",
                "path": None,
            },
        ),
    ):
        code, out, err = run(batch_argv(root, "postgres", module=module))
        document = batch_document(out)
        assert (code, err, document["status"], document["items"]) == (
            2,
            "",
            "INPUT_REJECTED",
            [],
        )
        assert document["failure"]["cli_errors"] == [error]
    # An absent module's listing names only the root package's modules.
    selector[selector.index("deps/model/model.pietto")] = "nosuch.pietto"
    code, out, err = run(selector)
    assert (code, err) == (2, "") and failure(out)["cli_errors"] == [
        {
            "kind": "emission_selector",
            "message": "No project module matches --module; project modules: "
            + ", ".join(sorted(name for name, _ in assets))
            + ".",
            "path": None,
        }
    ]
    for destination in (
        root / "pietto-package.toml",
        root / "deps" / "model" / "pietto-package.toml",
        root / "deps" / "model" / "model.pietto",
    ):
        before = destination.read_bytes()
        code, out, err = run(
            argv(root, "postgres", kind="query", output=str(destination))
        )
        assert (code, err, kinds(out)) == (2, "", [("output_path", None)]), destination
        assert destination.read_bytes() == before


@pytest.mark.parametrize(
    ("storage", "limits", "carrier"),
    [
        ({"kind": "pg_varchar", "length": 8}, (0, 10485761), {"kind": "pg_text"}),
        ({"kind": "pg_varchar", "length": None}, (), {"kind": "pg_text"}),
        ({"kind": "pg_char", "length": 8}, (0, None, 10485761), {"kind": "pg_text"}),
        (
            {"kind": "my_char", "length": 8},
            (0, None, 256),
            {"kind": "my_varchar", "length": 8},
        ),
        *(
            (
                {"kind": "my_text", "length": size},
                (0, None, size + 1),
                {"kind": "my_utf8mb4_text"},
            )
            for size in (255, 65535, 16777215, 4294967295)
        ),
    ],
)
def test_a_text_field_names_the_type_and_length_of_its_column(
    tmp_path, storage, limits, carrier
):
    target = "postgres" if storage["kind"].startswith("pg_") else "mysql"
    fields = (("id", "Int", False), ("code", "Text", False))

    def compiled(name, body="    select code\n", most=8, **changed):
        column = probe.text_column(**{**storage, **changed}, most=most)
        _, data = probe.temporal_case(
            tmp_path / name,
            target,
            "    from rows\n" + body,
            fields=fields,
            representations={"code": column},
        )
        return json.loads(data)

    # Each shape gives the storage of the value, not of the column that it reads.
    for name, body in (
        ("read", "    select code\n"),
        ("grouped", "    group by code\n    select code, n = count()\n"),
    ):
        document = compiled(name, body)
        assert document["status"] == "VERIFIED", document
        representation = document["columns"][0]["representation"]
        assert representation == {
            **probe.text_column(**storage),
            "storage": carrier,
        }
    for length in limits:
        document = compiled(f"length-{length}", length=length)
        problems = [
            *(error["kind"] for error in document["cli_errors"]),
            *(blocker["subject"]["detail"] for blocker in document["blockers"]),
        ]
        assert problems == [
            "contract_storage_mismatch" if length else "emission_contract_schema"
        ]
    if storage["length"]:
        document = compiled("domain", most=storage["length"] + 1)
        assert [b["code"] for b in document["blockers"]] == ["PIE-B1002"]
        # Only the contract repairs it, so the hint names the lengths of the target's storages.
        limit = "10485760" if target == "postgres" else "16777215 or 4294967295"
        assert limit in document["blockers"][0]["suggestion"]


@pytest.mark.parametrize("target", TARGETS)
def test_each_public_blocker_suggestion_is_the_text_hint(tmp_path, target):
    root, _ = project(tmp_path, target)
    contract_path = root / "contract.json"
    contract = json.loads(contract_path.read_text())
    contract["environment"] = []
    contract_path.write_text(json.dumps(contract))
    code, data, error = run(argv(root, target))
    assert (code, error) == (1, "")
    blockers = emission_public.decode_public(data)["blockers"]
    assert blockers and all(blocker["suggestion"] for blocker in blockers)
    code, stdout, text = run(argv(root, target, format="text"))
    assert (code, stdout) == (1, b"")
    assert [
        line.removeprefix("  hint: ")
        for line in text.splitlines()
        if line.startswith("  hint: ")
    ] == [blocker["suggestion"] for blocker in blockers]
    _, batch, _ = run([*argv(root, target), "--all"])
    assert probe.encoded(batch_document(batch)["items"][0]["document"]) == data


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize(
    "target,value,detail",
    [
        ("mysql", "ratio / None", "float_division_not_admitted"),
        ("mysql", "ratio % 0.1", "float_remainder_not_admitted"),
        # S15 opens a MySQL `%` over fields only as a whole SELECT item.
        (
            "mysql",
            "ratio % ratio * ratio",
            "float_remainder_not_admitted",
        ),
        ("postgres", "ratio / None", "float_division_not_admitted"),
        (
            "postgres",
            "None % ratio",
            "float_remainder_not_admitted",
        ),
    ],
)
def test_project_float_division_and_remainder_are_deterministic_refusals(
    tmp_path: Path, target: str, value: str, detail: str, policy: str
) -> None:
    """A Float `/` or `%` the target cannot realize, one with a `None` operand
    or a MySQL `%` over a literal, is refused at its select item with the
    suggestion of `binary_operator_not_admitted`, alike in JSON and text and for
    both literal policies."""
    item = "g = " + value
    body = f"query result:\n    from rows\n    select:\n        id\n        {item}\n"
    case = probe.parameterized_fixture(target, body)
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(case["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(case["contract"], encoding="utf-8")
    line = case["source"].splitlines().index(" " * 8 + item) + 1
    place = {
        "column": 9,
        "end_column": 9 + len(item),
        "end_line": line,
        "line": line,
        "path": "main.pietto",
    }
    hint = (
        "Use an already supported scalar form with its reviewed operand carriers,"
        " or keep this expression in check/plan. Do not use a cast or a different"
        " contract to force emission."
    )
    query = {"kind": "query", "literal_policy": policy}
    code, out, err = run(argv(root, target, format="json", **query))
    assert code == 1 and err == ""
    assert [
        (b["code"], b["subject"]["detail"], b["location"], b["suggestion"])
        for b in json.loads(out)["blockers"]
    ] == [("PIE-B1003", detail, place, hint)]
    code, out, err = run(argv(root, target, format="text", **query))
    assert code == 1 and out == b""
    blocker = f"blocker PIE-B1003 UNSUPPORTED_RULE: {detail} (main.pietto:{line}:9)"
    assert f"{blocker}\n  hint: {hint}\n" in err
