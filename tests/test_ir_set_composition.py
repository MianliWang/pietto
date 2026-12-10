"""Set output composition and exact-root adversaries using real authored inputs."""

from pathlib import Path
from dataclasses import replace

import pytest

from pietto._project.project_final_outputs import (
    ProjectCompletedSetOutput,
)
from pietto.ast_nodes import SetRelationDef

from _pietto_ir_sources import set_entry as _entry
from _pietto_ir_sources import set_source as _source
from _pietto_project_join import _completed


def test_foreign_operand_and_field_authority_cannot_graft(tmp_path: Path) -> None:
    local = _completed(tmp_path / "local", _source(replay=False))
    foreign = _completed(tmp_path / "foreign", _source(replay=False))
    entry, other = _entry(local), _entry(foreign)
    assert isinstance(entry, ProjectCompletedSetOutput) and isinstance(
        other, ProjectCompletedSetOutput
    )
    first, second = entry.root.uses
    for changes in (
        {"resolution": second.resolution},
        {"dependency": second.dependency},
        {"authority": other.root.uses[0].authority},
    ):
        with pytest.raises(ValueError):
            replace(first, **changes)
    with pytest.raises(ValueError):
        replace(entry.root, uses=(first, first))
    with pytest.raises(ValueError):
        replace(entry.fields[0], source=other.root.columns[0])
    with pytest.raises((TypeError, ValueError), match="init=False"):
        replace(entry, fields=other.fields)
    with pytest.raises(ValueError):
        replace(
            local.effective_outputs,
            entries=tuple(
                other if e is entry else e for e in local.effective_outputs.entries
            ),
        )
    assert isinstance(entry.owner.definition, SetRelationDef)


def test_scope_cannot_claim_current_owner_is_already_available(tmp_path: Path) -> None:
    completed = _completed(tmp_path, _source(replay=False))
    entry = _entry(completed)
    assert isinstance(entry, ProjectCompletedSetOutput)
    with pytest.raises(ValueError):
        scope = replace(
            entry.root.scope, available=(*entry.root.scope.available, entry)
        )
        uses = tuple(replace(use, scope=scope) for use in entry.root.uses)
        forged = ProjectCompletedSetOutput(
            root=replace(entry.root, scope=scope, uses=uses)
        )
        replace(
            completed.effective_outputs,
            entries=tuple(
                forged if e is entry else e for e in completed.effective_outputs.entries
            ),
        )


def test_foreign_unused_scope_entry_is_still_a_graft(tmp_path: Path) -> None:
    local = _completed(tmp_path / "local", _source(replay=False))
    foreign = _completed(tmp_path / "foreign", _source(replay=False))
    entry = _entry(local)
    assert isinstance(entry, ProjectCompletedSetOutput)
    with pytest.raises(ValueError):
        replace(
            entry.root.scope,
            available=(
                *entry.root.scope.available,
                foreign.effective_outputs.entries[0],
            ),
        )
