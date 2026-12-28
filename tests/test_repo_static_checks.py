from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

import pietto.cli as cli
from scripts import check_alignment

REPO_ROOT = Path(__file__).resolve().parents[1]
OFFICIAL_SOURCE_SUFFIX = ".pietto"
FORMER_SOURCE_SUFFIX = "." + "p" + "i" + "e"
TEXT_SUFFIXES = {
    ".g4",
    ".json",
    ".md",
    ".pietto",
    ".py",
    ".toml",
    ".txt",
}
CODE_SUFFIXES = {".g4", ".md", ".pietto", ".py", ".txt"}


def test_alignment_requires_a_real_pass_in_each_family() -> None:
    passing = [
        f"test {name}case ... ok" if name.endswith("::") else f"test {name} ... ok"
        for name in check_alignment.FAMILIES
    ]
    check_alignment.check_coverage("\n".join(passing))
    for index in range(len(passing)):
        rest = passing[:index] + passing[index + 1 :]
        for skipped in (
            "",
            passing[index].removesuffix("ok") + "ignored",
            passing[index].replace(
                check_alignment.FAMILIES[index].rstrip(":"), "renamed"
            ),
        ):
            with pytest.raises(ValueError, match="no passing Rust test"):
                check_alignment.check_coverage("\n".join([*rest, skipped]))


def test_pyright_gate_targets_handwritten_production_source() -> None:
    config_text = _read("pyrightconfig.json")
    config = json.loads(re.sub(r",(\s*[}\]])", r"\1", config_text))

    assert config == {
        "include": ["src/pietto"],
        "extraPaths": ["src"],
        "venvPath": ".",
        "venv": ".venv",
        "pythonVersion": "3.13",
        "typeCheckingMode": "standard",
    }
    assert "tests" not in config["include"]


def test_pylance_ignores_only_generated_antlr_diagnostics() -> None:
    settings = json.loads(_read(".vscode/settings.json"))

    assert settings == {
        "python.analysis.exclude": ["tools/parser_oracle/**"],
        "python.analysis.ignore": ["tools/parser_oracle/**"],
    }
    assert "python.analysis.typeCheckingMode" not in settings
    assert "python.analysis.diagnosticSeverityOverrides" not in settings


def test_the_extension_catalog_stays_metadata_in_what_ships() -> None:
    """The catalog names no database client and cannot reach one: the shipped
    Python names no extension or client, the package exports no catalog type,
    and no crate the catalog's owners build on links a database client."""
    import tomllib

    import pietto

    for path in sorted((REPO_ROOT / "src/pietto").rglob("*.py")):
        text = path.read_text(encoding="utf-8").lower()
        for forbidden in (
            "create extension",
            "pg_extension",
            "server_version",
            "psycopg",
            "asyncpg",
            "extension_catalog",
            "pgvector",
            "pg_trgm",
            "postgis",
            "timescaledb",
        ):
            assert forbidden not in text, (forbidden, path)
    for name in (
        "ExtensionCatalog",
        "PostgreSQLExtensionCatalog",
        "ExtensionCatalogMetadata",
        "ExtensionCatalogTarget",
        "ExtensionCatalogTypeReference",
        "PostgreSQLCallableIdentity",
        "ExtensionCatalogEntryEvidence",
        "ExtensionScalarFunctionCatalogEntry",
    ):
        assert not hasattr(pietto, name)
    crates = REPO_ROOT / "rust/crates"
    clients = {
        "pietto-drivers",
        "pietto-adbc",
        "pietto-exec",
        "pietto-execution",
        "pietto-jobs",
        "postgres-protocol",
        "rusqlite",
        "duckdb",
        "adbc_core",
        "adbc_ffi",
    }
    pending = ["pietto-semantic", "pietto-observe", "pietto-capability", "pietto-plan"]
    reached: set[str] = set()
    while pending:
        crate = pending.pop()
        if crate in reached:
            continue
        reached.add(crate)
        manifest = tomllib.loads((crates / crate / "Cargo.toml").read_text("utf-8"))
        tables = [manifest.get("dependencies", {})] + [
            target.get("dependencies", {})
            for target in manifest.get("target", {}).values()
        ]
        dependencies = {name for table in tables for name in table}
        assert not dependencies & clients, (crate, dependencies & clients)
        pending.extend(
            name for name in dependencies if (crates / name / "Cargo.toml").is_file()
        )
    assert "pietto-semantic" in reached and len(reached) > 4


def test_official_examples_and_source_fixtures_use_pietto_suffix() -> None:
    examples = tuple(
        path
        for path in (REPO_ROOT / "examples").rglob("*")
        if path.is_file() and path.suffix not in {".md", ".json", ".toml"}
    )
    postgres_fixtures = tuple(
        path
        for path in (REPO_ROOT / "tests" / "fixtures" / "postgres").rglob("*")
        if path.is_file()
    )

    assert examples
    assert len(postgres_fixtures) == 4
    assert all(path.suffix == OFFICIAL_SOURCE_SUFFIX for path in examples)
    assert all(path.suffix == OFFICIAL_SOURCE_SUFFIX for path in postgres_fixtures)


def test_repository_contains_no_former_source_suffix_or_bare_diagnostic_codes() -> None:
    # The checkout's ignored cache can contain earlier compiler inputs.
    for directory, children, files in REPO_ROOT.walk():
        children[:] = [
            child
            for child in children
            if child not in {".git", "__pycache__"}
            and directory / child != REPO_ROOT / ".cache"
        ]
        assert not [
            directory / name for name in files if name.endswith(FORMER_SOURCE_SUFFIX)
        ]

    legacy_reference = re.compile(re.escape(FORMER_SOURCE_SUFFIX) + r"(?=\b|\")")
    # Every diagnostic code is written with its PIE- prefix.
    bare_code = re.compile(r"(?<!PIE-)\b[PSIB][0-9]{4}\b")
    matches: list[Path] = []
    bare_codes: list[tuple[Path, str]] = []
    roots = (
        REPO_ROOT / "README.md",
        REPO_ROOT / "AGENTS.md",
        REPO_ROOT / ".vscode",
        REPO_ROOT / "pyproject.toml",
        REPO_ROOT / "pyrightconfig.json",
        REPO_ROOT / "docs",
        REPO_ROOT / "examples",
        REPO_ROOT / "grammar",
        REPO_ROOT / "src",
        REPO_ROOT / "tests",
    )
    for root in roots:
        paths = root.rglob("*") if root.is_dir() else (root,)
        for path in paths:
            if (
                not path.is_file()
                or "__pycache__" in path.parts
                or path.suffix not in TEXT_SUFFIXES
            ):
                continue
            text = path.read_text(encoding="utf-8")
            if legacy_reference.search(text):
                matches.append(path.relative_to(REPO_ROOT))
            if path.suffix in CODE_SUFFIXES:
                bare_codes.extend(
                    (path.relative_to(REPO_ROOT), match.group())
                    for match in bare_code.finditer(text)
                )
    assert matches == []
    assert bare_codes == []


def test_cli_remains_path_based_for_nonstandard_suffix(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "source.txt"
    path.write_text(
        """
shape User:
    id: Int

source users: User = postgres.table("users")

table all_users:
    from users
    select:
        id
""".lstrip(),
        encoding="utf-8",
    )

    assert cli.main(["check", str(path)]) == 0
    checked = capsys.readouterr()
    assert checked.out == f"OK: {path}\n"
    assert checked.err == ""

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0
    emitted = capsys.readouterr()
    assert emitted.err == ""
    assert emitted.out == '-- all_users\nSELECT\n    "id" AS "id"\nFROM "users";\n'


# PL.61, PL.62: the DuckDB and SQLite adapters and execution routes read JOIN
# key, grain, fan-out and single-match facts only from the verified plan,
# never from the compiled replay's derivations of them.
_COMPILED_JOIN_DERIVATIONS = {
    "project_current_joins": {
        "compiled_join_properties",
        "compiled_forward_at_most_one",
        "compiled_grouped_key_match",
        "compiled_local_reverse_sources",
        "compiled_grouped_input",
        "compiled_join_input_properties",
        "_compiled_matched_classes",
        "_compiled_predicate_matched_classes",
    },
    "project_query_block_ir_verification": {
        "_compiled_join_inputs",
        "compiled_join_property_signatures",
        "verify_compiled_join_grain",
    },
    "project_joined_aggregation": {
        "compiled_orphan_free_dependencies",
        "compiled_field_dependencies",
        "_compiled_predicate_source_match",
        "_compiled_non_null_classes",
        "_compiled_protection_inputs",
        "_compiled_pair_values",
        "build_compiled_aggregate_evidence",
        "verify_compiled_aggregate_evidence",
    },
    "project_multifact": {
        "compiled_region_inputs",
        "build_compiled_region",
        "verify_compiled_region",
        "verify_compiled_grain_comparison",
    },
    "project_sql_plan_verification": {"_verify_compiled_match_inventory"},
    "project_compiled_schema": {
        "compiled_group_key_links",
        "compiled_where_fixed_ports",
    },
    "project_single_match": {
        "compiled_boundary_proofs",
        "assess_compiled_requests",
        "_compiled_right_bounds",
    },
}


_RUST = REPO_ROOT / "rust/crates"


def _rust_adapters(*families: str) -> list[Path]:
    """The DuckDB and SQLite emission, result and execution sources."""
    paths = sorted(
        {
            *(
                path
                for family in families
                for path in _RUST.glob(f"*/src/_project/project_{family}_*.rs")
            ),
            *(
                _RUST / f"pietto-execution/src/execution/_{family}.rs"
                for family in families
            ),
        }
    )
    for family in families:
        assert _RUST / f"pietto-emit/src/_project/project_{family}_emission.rs" in paths
    return paths


def _rust_code(path: Path) -> str:
    """Read an owner and its submodules on both sides of the adapter boundary."""
    files = (path, *sorted(path.with_suffix("").rglob("*.rs")))
    # Comments may name what the code must not use.
    return "\n".join(
        re.sub(r"//[^\n]*", "", file.read_text(encoding="utf-8")) for file in files
    )


def test_the_adapters_name_no_compiled_join_derivation() -> None:
    for module, names in _COMPILED_JOIN_DERIVATIONS.items():
        (owner,) = _RUST.glob(f"*/src/_project/{module}.rs")
        code = _rust_code(owner)
        assert all(re.search(rf"\bfn {name}\b", code) for name in names), module
    forbidden = set().union(*_COMPILED_JOIN_DERIVATIONS.values())
    for path in _rust_adapters("duckdb", "sqlite"):
        assert not set(re.findall(r"\w+", _rust_code(path))) & forbidden, path


def test_the_sqlite_adapter_reads_no_join_properties() -> None:
    """SQLite B2's L9 beside the fence above: the SQLite adapter and route
    read a JOIN's kind, inputs and `on` from the verified plan, never the
    key and grain facts that a plan JOIN's `properties` project; `check`
    has refused an aggregate over unproved fan-out (PIE-S2333) before a
    plan exists, so the adapter needs none of them."""
    for path in _rust_adapters("sqlite"):
        assert not re.search(r"\.properties\b|\"properties\"", _rust_code(path)), path


def _read(path: str) -> str:
    return (REPO_ROOT / path).read_text(encoding="utf-8")
