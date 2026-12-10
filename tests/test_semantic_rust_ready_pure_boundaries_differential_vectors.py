"""Phase 54 Slice 15 Rust-ready pure boundaries and differential vectors."""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path

import pytest

import pietto.cli as cli
import pietto._project.check as project_check
import pietto._project.module_inspection as inspection_module
from pietto._project.model import (
    ProjectSemanticResult,
    build_empty_project_semantic_result,
)


_SHAPE_PREFIX = (
    "shape Row:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    category: Text | None\n"
    'source rows: Row = postgres.table("rows")\n'
)


def _configured_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["**/*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in sources.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
    return root


def _semantic_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> ProjectSemanticResult:
    parse_result = project_check.check_project_parse_only(
        _configured_project(root, sources, schema_version=schema_version)
    )
    assert parse_result.ok
    return build_empty_project_semantic_result(parse_result)


def _inspection(
    semantic: ProjectSemanticResult,
) -> inspection_module.ProjectModuleInspectionFactSet:
    facts = semantic.module_inspection_facts
    assert facts is not None
    return facts


def _facade_sources() -> dict[str, str]:
    return {
        "base.pietto": (_SHAPE_PREFIX + "export shape Row, source rows\n"),
        "main.pietto": (
            'from "base.pietto" import (\n'
            "    shape Row,\n"
            "    source rows as r,\n"
            ")\n"
            "query result:\n    from r\n    select:\n        id\n        amount\n"
        ),
    }


def test_end_to_end_root_integrity_fails_closed_before_the_portable_boundary(
    tmp_path: Path,
) -> None:
    """Foreign, value-equal, and mixed roots fail before any portable step."""

    semantic = _semantic_project(tmp_path / "one", _facade_sources())
    foreign = _semantic_project(tmp_path / "two", _facade_sources())
    facts = _inspection(semantic)
    authority = facts.authority
    for field_name in (
        "modules",
        "catalogs",
        "exports",
        "bindings",
        "graph",
        "type_source_resolutions",
        "relation_resolutions",
        "attribution",
        "semantic",
        "package_identity",
    ):
        foreign_root = getattr(_inspection(foreign).authority, field_name)
        with pytest.raises((TypeError, ValueError)):
            inspection_module._build_project_module_inspection_fact_set(
                **{
                    **{
                        name: getattr(authority, name)
                        for name in (
                            "modules",
                            "catalogs",
                            "exports",
                            "bindings",
                            "graph",
                            "type_source_resolutions",
                            "relation_resolutions",
                            "attribution",
                            "semantic",
                            "package_identity",
                        )
                    },
                    field_name: foreign_root,
                }
            )
    with pytest.raises((TypeError, ValueError)):
        inspection_module._build_project_module_inspection_fact_set(
            modules=tuple(reversed(authority.modules)),
            catalogs=authority.catalogs,
            exports=authority.exports,
            bindings=authority.bindings,
            graph=authority.graph,
            type_source_resolutions=authority.type_source_resolutions,
            relation_resolutions=authority.relation_resolutions,
            attribution=authority.attribution,
            semantic=authority.semantic,
            package_identity=authority.package_identity,
        )


def test_no_public_api_cli_json_package_ir_sql_rust_or_build_expansion_occurs(
    tmp_path: Path,
) -> None:
    """No public surface carries the private pure boundary or its vectors."""

    root = _configured_project(tmp_path, _facade_sources())
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        assert cli.main(["check", "--project", str(root), "--format", "json"]) == 0
    encoded = stdout.getvalue()
    assert json.loads(encoded)["ok"] is True
    for forbidden in (
        "pure_boundary",
        "canonical_bytes",
        "differential",
        "vector",
        "module-inspection",
    ):
        assert forbidden not in encoded
