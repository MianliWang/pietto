"""Real aggregate boundaries and exact determinant/output evidence."""

from pathlib import Path


from _pietto_plan_selected import _roots
from pietto._project.project_sql_plan import build_project_sql_plan, ProjectSQLPlan
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from pietto._project import project_sql_plan_aggregation as aggregation
from _pietto_plan_aggregate import _group_source


def _plan_product(path: Path, source: str):
    roots = _roots(path, source)
    assert roots[0].ok, roots[0].diagnostics
    plan = build_project_sql_plan(*roots)
    assert isinstance(plan, ProjectSQLPlan), tuple(b.kind for b in plan.blockers)
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified, checked.issues
    return roots, plan, inspect_project_sql_plan(checked)


def test_unknown_aggregate_group_key_fails_closed(tmp_path: Path, monkeypatch):
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownExpression(ast.Expression):
        pass

    _, plan, _ = _plan_product(tmp_path, _group_source())
    original = next(
        value
        for definition in plan.bindings.definitions
        if (value := aggregation.authority(plan.scope.completed, definition.entry))
        is not None
        and value.keys
    )
    key = original.keys[0].item
    with monkeypatch.context() as patch:
        patch.setattr(type(key), "__setattr__", object.__setattr__)
        patch.setattr(key, "key", UnknownExpression(span=key.key.span))
        assert not verification._aggregate_structure(plan)
