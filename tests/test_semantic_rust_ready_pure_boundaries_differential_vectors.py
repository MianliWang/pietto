"""Phase 54 Slice 15 Rust-ready pure boundaries and differential vectors."""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path

import pietto.cli as cli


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
