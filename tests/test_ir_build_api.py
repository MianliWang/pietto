from __future__ import annotations

import json
from pathlib import Path
import re
import subprocess
import sys


def test_implemented_ir_diagnostics_match_documented_codes() -> None:
    implemented: set[str] = set()
    for path in Path("rust/crates/pietto-ir/src").rglob("*.rs"):
        implemented.update(
            re.findall(
                r'"(PIE-I[0-9]{4})"',
                path.read_text(encoding="utf-8"),
            )
        )
    documented = set(
        re.findall(
            r"`(PIE-I[0-9]{4})`",
            Path("docs/spec/diagnostics.md").read_text(encoding="utf-8"),
        )
    )

    assert implemented == documented == {"PIE-I1000"}


def test_project_ir_carriers_are_not_public_names() -> None:
    import pietto

    public = set(dir(pietto)) | set(getattr(pietto, "__all__", ()))
    assert not {
        name for name in public if name.startswith(("ProjectIR", "ProjectModule"))
    }


MODELS = """shape Row:
    id: Int
    key: Int | None
source lhs: Row = postgres.table("lhs")
source rhs: Row = postgres.table("rhs")
table upstream:
    from lhs
    let r = rhs
    inner join r on lhs.id == r.id
    group by:
        lhs.id
    select:
        id = lhs.id
        total = count()
    having:
        total > 0
export (
    shape Row,
    source lhs,
    table upstream,
)
"""

MAIN = """from "models.pietto" import (
    source lhs,
    table upstream,
)
query result:
    from lhs
    let u = upstream
    left join u on u.total > 0
    select:
        id = lhs.id
        value = u.total
query keyed:
    from lhs
    where lhs.key is not None
    select:
        id = lhs.id
"""

CHILD = "import sys; from pietto.cli import main; raise SystemExit(main(sys.argv[1:]))"


def test_project_analysis_bytes_do_not_depend_on_the_process_or_cwd(
    tmp_path: Path,
) -> None:
    """Each ``-I`` child draws its own hash seed; the bytes stay the same."""
    project = tmp_path / "project"
    project.mkdir()
    (project / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (project / "models.pietto").write_text(MODELS, encoding="utf-8")
    (project / "main.pietto").write_text(MAIN, encoding="utf-8")
    outputs = []
    for name in ("first", "second"):
        cwd = tmp_path / name
        cwd.mkdir()
        outputs.append(
            [
                subprocess.run(
                    [sys.executable, "-I", "-c", CHILD, command]
                    + ["--project", str(project), "--format", "json"],
                    cwd=cwd,
                    capture_output=True,
                    check=True,
                ).stdout
                for command in ("check", "explain")
            ]
        )

    assert outputs[0] == outputs[1]
    assert all(json.loads(output)["ok"] for output in outputs[0])
    assert len(json.loads(outputs[0][1])["relations"]) == 3
    assert str(tmp_path).encode() not in b"".join(outputs[0])
