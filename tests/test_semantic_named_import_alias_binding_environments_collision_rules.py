"""Named imports, aliases and binding collisions through `check --project`.

The binding environments themselves have no public surface; the crate tests
`pietto-project-core/tests/module_facts.rs` and `tests/mgraph_diag.rs` compare
them with the oracle.
"""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path

import pytest

import pietto
import pietto.cli as cli
from dataclasses import FrozenInstanceError
from dataclasses import replace
from pietto._project.model import ProjectParseCheckResult
from pietto._project.model import ProjectSemanticResult
from pietto._project.model import ProjectSymbolKind
from pietto._project.model import ProjectSymbolNamespace
from pietto._project.model import build_empty_project_semantic_result
from types import MappingProxyType
import pietto._project.check as project_check
import pietto._project.module_bindings as module_bindings


SIX_KIND_SOURCE = (
    "type Email = Text\n"
    "enum Status:\n"
    "    active\n"
    "    inactive\n"
    "shape Customer:\n"
    "    id: UUID\n"
    'source customers: Customer = postgres.table("public.customers")\n'
    "table CustomerTable:\n"
    "    from customers\n"
    "    select:\n"
    "        id\n"
    "query CustomerQuery:\n"
    "    from CustomerTable\n"
    "    select:\n"
    "        id\n"
)
SIX_KIND_EXPORTS = (
    "export (\n"
    "    type Email,\n"
    "    enum Status,\n"
    "    shape Customer,\n"
    "    source customers,\n"
    "    table CustomerTable,\n"
    "    query CustomerQuery)\n"
)
SIX_KIND_IMPORTS = (
    'from "library.pietto" import (\n'
    "    type Email,\n"
    "    enum Status,\n"
    "    shape Customer,\n"
    "    source customers,\n"
    "    table CustomerTable,\n"
    "    query CustomerQuery)\n"
)


def _configured_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> Path:
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in sources.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
    return root


def _checked(root: Path) -> tuple[bool, list[tuple[str, str, int, int, str]]]:
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        cli.main(["check", "--project", str(root), "--format", "json"])
    document = json.loads(stdout.getvalue())
    return document["ok"], [
        (
            item["code"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
            item["message"],
        )
        for item in document["diagnostics"]
    ]


def test_modules_without_imports(tmp_path: Path) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "a.pietto": "shape A:\n    id: Int\n",
            "b.pietto": "shape B:\n    id: Int\n",
        },
    )

    assert _checked(root) == (True, [])


def test_exact_six_named_import_kinds_resolve_from_direct_facade(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": SIX_KIND_IMPORTS,
        },
    )

    assert _checked(root) == (True, [])


def test_unaliased_import_uses_exported_name(tmp_path: Path) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    shape Customer)\n',
        },
    )

    assert _checked(root) == (True, [])


def test_alias_changes_only_local_binding_name(tmp_path: Path) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    shape Customer as Buyer)\nsource buyers: Buyer = postgres.table("buyers")\n',
        },
    )

    assert _checked(root) == (True, [])


def test_target_resolution_preserves_exact_path_case_and_unicode(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "Mód.pietto": "shape Row:\n    id: Int\nexport (\n    shape Row)\n",
            "main.pietto": 'from "Mód.pietto" import (\n    shape Row as Exact)\nfrom "mód.pietto" import (\n    shape Row as Folded)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2701",
                "main.pietto",
                3,
                6,
                'Unresolved module import target: "mód.pietto"; did you mean "Mód.pietto"? An import path is the project-root-relative path of a selected source, with / separators',
            )
        ],
    )


def test_unknown_exported_name_retains_issue_without_winner(tmp_path: Path) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    shape Missing)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2705",
                "main.pietto",
                2,
                11,
                'Unknown imported declaration: shape Missing from "library.pietto"',
            )
        ],
    )


def test_private_or_unexported_declaration_is_not_importable(tmp_path: Path) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE,
            "main.pietto": 'from "library.pietto" import (\n    shape Customer)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2705",
                "main.pietto",
                2,
                11,
                'Imported declaration is private or not exported: shape Customer from "library.pietto"',
            )
        ],
    )


def test_namespace_or_kind_disagreement_retains_inconsistent_facade_issue(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": 'shape Shared:\n    id: Int\nshape Row:\n    id: Int\nsource rows: Row = postgres.table("public.rows")\nquery Shared:\n    from rows\n    select:\n        id\nexport (\n    query Shared)\n',
            "main.pietto": 'from "library.pietto" import (\n    shape Shared)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2705",
                "main.pietto",
                2,
                11,
                'Imported declaration is private or not exported: shape Shared from "library.pietto"',
            )
        ],
    )


def test_ambiguous_target_facade_retains_all_entries_without_winner(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": "shape Shared:\n    id: Int\nexport (\n    shape Shared,\n    shape Shared)\n",
            "main.pietto": 'from "library.pietto" import (\n    shape Shared)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2704",
                "library.pietto",
                5,
                11,
                "Duplicate export request: shape Shared",
            )
        ],
    )


def test_local_declaration_and_import_collision_has_no_winner(tmp_path: Path) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'shape Local:\n    id: Int\nfrom "library.pietto" import (\n    shape Customer as Local)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2706",
                "main.pietto",
                4,
                23,
                "Import binding collides with a local declaration: Local",
            )
        ],
    )


def test_repeated_local_binding_name_has_no_first_or_last_winner(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    shape Customer as Shared,\n    type Email as Shared)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2706",
                "main.pietto",
                2,
                23,
                "Import binding name is ambiguous: Shared",
            )
        ],
    )


def test_distinct_exported_names_aliased_to_same_local_name_collide(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    shape Customer as Shared,\n    enum Status as Shared)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2706",
                "main.pietto",
                2,
                23,
                "Import binding name is ambiguous: Shared",
            )
        ],
    )


def test_import_order_changes_evidence_order_not_collision_meaning(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    enum Status as Shared,\n    shape Customer as Shared)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2706",
                "main.pietto",
                2,
                20,
                "Import binding name is ambiguous: Shared",
            )
        ],
    )


def test_exact_duplicate_requests_remain_distinct_with_prior_evidence(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    shape Customer as Shared,\n    shape Customer as Shared)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2706",
                "main.pietto",
                2,
                23,
                "Import binding name is ambiguous: Shared",
            )
        ],
    )


def test_environment_set_preserves_selected_input_and_source_order(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "a-library.pietto": "shape A:\n    id: Int\nexport (\n    shape A)\n",
            "b-library.pietto": "shape B:\n    id: Int\nexport (\n    shape B)\n",
            "z-main.pietto": 'from "b-library.pietto" import (\n    shape B)\nfrom "a-library.pietto" import (\n    shape A)\nfrom "a-library.pietto" import (\n    shape Missing)\nfrom "b-library.pietto" import (\n    shape Missing)\n',
        },
    )

    assert _checked(root) == (
        False,
        [
            (
                "PIE-S2706",
                "z-main.pietto",
                6,
                11,
                "Import binding name is ambiguous: Missing",
            )
        ],
    )


def test_direct_explicit_reexport_entry_is_importable(tmp_path: Path) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "a-origin.pietto": "shape Original:\n    id: Int\nexport (\n    shape Original)\n",
            "b-middle.pietto": 'from "a-origin.pietto" import (\n    shape Original as Shared)\nexport (\n    shape Shared)\n',
            "c-consumer.pietto": 'from "b-middle.pietto" import (\n    shape Shared as Local)\nsource locals: Local = postgres.table("locals")\n',
        },
    )

    assert _checked(root) == (True, [])


def test_backfill_resolves_reexport_chains_to_a_fixpoint(tmp_path: Path) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "a-origin.pietto": "shape Original:\n    id: Int\nexport (\n    shape Original)\n",
            "b-one.pietto": 'from "a-origin.pietto" import (\n    shape Original as One)\nexport (\n    shape One)\n',
            "c-two.pietto": 'from "b-one.pietto" import (\n    shape One as Two)\nexport (\n    shape Two)\n',
            "d-consumer.pietto": 'from "c-two.pietto" import (\n    shape Two as Final)\nsource finals: Final = postgres.table("finals")\n',
        },
    )

    assert _checked(root) == (True, [])


def test_matching_export_request_consumes_real_candidate_for_reexport(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    shape Customer as Buyer)\nexport (\n    shape Buyer)\n',
            "user.pietto": 'from "main.pietto" import (\n    shape Buyer)\nsource buyers: Buyer = postgres.table("buyers")\n',
        },
    )

    assert _checked(root) == (True, [])


@pytest.mark.parametrize(
    ("raw_target", "expected"),
    [
        (
            "missing.pietto",
            (
                False,
                [
                    (
                        "PIE-S2701",
                        "main.pietto",
                        1,
                        6,
                        'Unresolved module import target: "missing.pietto"',
                    )
                ],
            ),
        ),
        (
            "../outside/../shared.pietto",
            (
                False,
                [
                    (
                        "PIE-S2701",
                        "main.pietto",
                        1,
                        6,
                        'Unresolved module import target: "../outside/../shared.pietto"',
                    )
                ],
            ),
        ),
        (
            "https://example.invalid/module.pietto",
            (
                False,
                [
                    (
                        "PIE-S2701",
                        "main.pietto",
                        1,
                        6,
                        'Unresolved module import target: "https://example.invalid/module.pietto"',
                    )
                ],
            ),
        ),
        (
            "missing/./module.pietto",
            (
                False,
                [
                    (
                        "PIE-S2701",
                        "main.pietto",
                        1,
                        6,
                        'Unresolved module import target: "missing/./module.pietto"',
                    )
                ],
            ),
        ),
        (
            "",
            (
                False,
                [
                    (
                        "PIE-S2701",
                        "main.pietto",
                        1,
                        6,
                        'Unresolved module import target: ""',
                    )
                ],
            ),
        ),
    ],
)
def test_unselected_target_fails_closed_without_filesystem_discovery(
    tmp_path: Path, raw_target: str, expected: tuple[bool, list[tuple]]
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": f'from "{raw_target}" import (\n    shape Customer)\n',
        },
    )

    assert _checked(root) == expected


def test_schema_v2_text_and_json_remain_exact_and_private(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "library.pietto": SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
            "main.pietto": 'from "library.pietto" import (\n    shape Customer)\n',
        },
    )
    assert cli.main(["check", "--project", str(root)]) == 0
    text_capture = capsys.readouterr()
    assert text_capture.out == "Project check OK: .\nFiles checked: 2\n"
    assert text_capture.err == ""
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 0
    capture = capsys.readouterr()
    document = json.loads(capture.out)
    assert tuple(document) == (
        "schema_version",
        "command",
        "mode",
        "ok",
        "project",
        "inputs",
        "diagnostics",
        "cli_errors",
        "result",
    )
    assert document["ok"] is True
    assert capture.err == ""
    for forbidden in (
        "module_bindings",
        "module_graph",
        "ProjectModuleBinding",
        "local_binding_name",
        "unresolved_target_module",
        "import_binding_collision",
    ):
        assert forbidden not in capture.out


def test_schema_v1_semantics_json_and_binding_absence_remain_exact(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _configured_project(
        tmp_path / "project",
        {
            "a.pietto": "type Shared = Int\n",
            "b.pietto": "type Shared = Text\n",
        },
        schema_version=1,
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    capture = capsys.readouterr()
    document = json.loads(capture.out)
    assert [item["code"] for item in document["diagnostics"]] == ["PIE-S2001"]
    assert capture.err == ""
    assert "module_bindings" not in capture.out


def test_no_public_binding_surface() -> None:
    for name in (
        "ProjectImportedBindingIdentity",
        "ProjectModuleImportRequest",
        "ProjectResolvedImportedBinding",
        "ProjectModuleBindingIssue",
        "ProjectModuleBindingEnvironment",
        "ProjectModuleBindingEnvironmentSet",
    ):
        assert not hasattr(pietto, name)


def _semantic_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> tuple[ProjectParseCheckResult, ProjectSemanticResult]:
    project_root = _configured_project(
        root,
        sources,
        schema_version=schema_version,
    )
    parse_result = project_check.check_project_parse_only(project_root)
    assert parse_result.ok
    semantic = build_empty_project_semantic_result(parse_result)
    return parse_result, semantic


def _required_bindings(
    semantic: ProjectSemanticResult,
) -> module_bindings.ProjectModuleBindingEnvironmentSet:
    assert semantic.module_bindings is not None
    return semantic.module_bindings


def _environment(
    semantic: ProjectSemanticResult,
    path: str,
) -> module_bindings.ProjectModuleBindingEnvironment:
    matches = _required_bindings(semantic).find_module_path(path)
    assert len(matches) == 1
    return matches[0]


def _simple_semantic(
    tmp_path: Path,
    main_source: str,
    *,
    library_source: str = SIX_KIND_SOURCE + SIX_KIND_EXPORTS,
) -> ProjectSemanticResult:
    _, semantic = _semantic_project(
        tmp_path / "project",
        {
            "library.pietto": library_source,
            "main.pietto": main_source,
        },
    )
    return semantic


def test_binding_carrier_constructors_reject_wrong_types_and_identity_rewrites(
    tmp_path: Path,
) -> None:
    semantic = _simple_semantic(tmp_path, SIX_KIND_IMPORTS)
    environment = _environment(semantic, "main.pietto")
    binding = environment.bindings[0]
    with pytest.raises(ValueError):
        module_bindings.ProjectImportedBindingIdentity(
            owning_module_path="main.pietto",
            namespace=ProjectSymbolNamespace.CALLABLE,
            declaration_kind=ProjectSymbolKind.CONSTRAINT,
            local_binding_name="bad",
        )
    with pytest.raises(ValueError, match="exact identities"):
        replace(binding, target_module_path="main.pietto")
    with pytest.raises(ValueError, match="resolution outcome"):
        replace(environment, bindings=(), issues=())
    with pytest.raises(ValueError, match="exact Slice 6 candidates"):
        replace(_required_bindings(semantic), imported_export_candidates=())

    def resolved_binding(
        semantic_result: ProjectSemanticResult,
        request: module_bindings.ProjectModuleImportRequest,
    ) -> module_bindings.ProjectResolvedImportedBinding:
        assert semantic_result.module_exports is not None
        target_surface = semantic_result.module_exports.find_module_path(
            request.target_module_path
        )[0]
        target_entry = next(
            entry
            for entry in target_surface.entries
            if entry.exposed_name == request.exported_name
            and entry.namespace is request.identity.namespace
            and entry.declaration_kind is request.identity.declaration_kind
        )
        return module_bindings.ProjectResolvedImportedBinding(
            identity=request.identity,
            target_module_path=request.target_module_path,
            target_identity=target_entry.target_identity,
            request=request,
            resolved_entry=target_entry,
        )

    local_collision_semantic = _simple_semantic(
        tmp_path / "local-collision",
        (
            "shape Local:\n"
            "    id: Int\n"
            "shape Other:\n"
            "    id: Int\n"
            'from "library.pietto" import (\n'
            "    shape Customer as Local)\n"
        ),
    )
    local_collision = _environment(local_collision_semantic, "main.pietto")
    forged_local_winner = resolved_binding(
        local_collision_semantic,
        local_collision.requests[0],
    )
    with pytest.raises(ValueError, match="collision"):
        replace(local_collision, bindings=(forged_local_winner,), issues=())

    assert local_collision_semantic.module_catalogs is not None
    owner_catalog = local_collision_semantic.module_catalogs.find_module_path(
        "main.pietto"
    )[0]
    other_occurrence = next(
        occurrence
        for occurrence in owner_catalog.occurrences
        if occurrence.identity.declared_name == "Other"
    )
    local_issue = local_collision.issues[0]
    with pytest.raises(ValueError, match="importing binding"):
        replace(local_issue, local_occurrences=(other_occurrence,))
    assert local_collision_semantic.module_exports is not None
    library_surface = local_collision_semantic.module_exports.find_module_path(
        "library.pietto"
    )[0]
    with pytest.raises(ValueError, match="prove its status"):
        replace(local_issue, target_surfaces=(library_surface,))

    import_collision_semantic = _simple_semantic(
        tmp_path / "import-collision",
        (
            'from "library.pietto" import (\n'
            "    shape Customer as Shared,\n"
            "    type Email as Shared)\n"
        ),
    )
    import_collision = _environment(import_collision_semantic, "main.pietto")
    forged_import_winner = resolved_binding(
        import_collision_semantic,
        import_collision.requests[0],
    )
    second_request_issues = tuple(
        issue
        for issue in import_collision.issues
        if issue.request == import_collision.requests[1]
    )
    with pytest.raises(ValueError, match="collisions require exact evidence"):
        replace(
            import_collision,
            bindings=(forged_import_winner,),
            issues=second_request_issues,
        )


def test_environment_values_lookups_and_collections_are_immutable(
    tmp_path: Path,
) -> None:
    semantic = _simple_semantic(
        tmp_path,
        'from "library.pietto" import (\n    shape Customer)\n',
    )
    environment_set = _required_bindings(semantic)
    environment = _environment(semantic, "main.pietto")
    binding = environment.bindings[0]
    assert type(environment_set.environments) is tuple
    assert type(environment.requests) is tuple
    assert type(environment.bindings) is tuple
    assert isinstance(environment._bindings_by_identity, MappingProxyType)
    assert isinstance(environment_set._environments_by_path, MappingProxyType)
    assert environment.find_identity(binding.identity) == (binding,)
    with pytest.raises(FrozenInstanceError):
        setattr(binding, "target_module_path", "other.pietto")
    with pytest.raises(TypeError):
        environment._bindings_by_identity[binding.identity] = ()  # type: ignore[index]
