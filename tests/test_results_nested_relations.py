"""Phase71 S07: one-level nested result contracts, their closed v2 document and
explicit refusal by every reader that is still flat.

The closed-schema tests write v2 documents by hand from real flat v1
documents; the build, verify, writer and correspondence tests use real nested
programs built through the IR and plan builders.
"""

import pytest

pytest.importorskip("fcntl", reason="job delivery needs POSIX fcntl")

import _pietto_results_product as probe
from pietto._project import project_result_contract as c
import _pietto_results_correspondence as runtime
from pietto._project import project_result_contract_portable as writer

pytestmark = pytest.mark.ci_workload("general-runtime")


# A captured Top-K let with a hidden order key and every child kind the
# contract carries, and a closed let collected twice.
NESTED = """type Code = Text
shape Row:
    id: Int
    created: Int
    note: Text | None
    amount: Decimal(18, 4)
    stamp: Timestamp
    code: Code
source rows: Row = postgres.table("rows")
source others: Row = postgres.table("others")
query result:
    let recent:
        capture rows
        from others
        where others.id == rows.id
        select:
            note
            amount
            stamp
            code
        order by created desc, id
        limit 3
    let ids:
        from others
        select id
        order by id
    from rows
    select:
        id
        recent_rows = collect recent
        all_ids = collect ids
        again = collect ids
"""


def _producer(checked, name):
    (definition,) = (
        d
        for d in checked.plan.bindings.definitions
        if d.entry.owner.let_position is not None
        and d.entry.owner.identity.declared_name == name
    )
    return definition


def _graft(checked, other):
    """Write `recent`'s element order from another, JOIN-read let; the schema
    alone cannot tell, as that relation order is claimed by no other relation."""
    ordering = _producer(checked, other).entry.active_properties.ordering
    original = writer._Projection.ordering

    def grafted(self, value, owner_record=None):
        if owner_record is None:
            return original(self, value)
        let = value.evidence.owner
        if let.identity.declared_name != "recent":
            return original(self, value, owner_record)
        return original(self, ordering, lambda _owner: owner_record(let))

    return grafted


WRITER_DAMAGE = ("children_swapped", "let_position", "ordering_graft")


@pytest.mark.parametrize("name", WRITER_DAMAGE)
def test_independent_checker_finds_each_writer_damage(tmp_path, monkeypatch, name):
    text = NESTED.replace(
        "    from rows\n    select:\n        id\n",
        "    let peer:\n        from others\n        select id\n        order by id desc\n"
        "    from rows\n    inner join peer on rows.id == peer.id\n"
        "    select:\n        id = rows.id\n",
    )
    checked = probe.build_neutral(tmp_path / name, {"main.pietto": text})
    contract = c.build_result_contract(checked)
    runtime.verify_bound_export(
        writer.export_result_contract(contract, checked), checked
    )
    if name == "children_swapped":
        original = writer._Projection.collection

        def swapped(self, leaf):
            described = original(self, leaf)
            children = described["element"]["fields"]
            if len(children) > 1:
                children[0], children[1] = children[1], children[0]
                for position, child in enumerate(children):
                    child.update(ordinal=position, position=position)
                    child["identity"]["position"] = position
            return described

        monkeypatch.setattr(writer._Projection, "collection", swapped)
    elif name == "let_position":
        original = writer._Projection.let_owner

        def shifted(self, value):
            described = original(self, value)
            described["let_position"] += 7
            return described

        monkeypatch.setattr(writer._Projection, "let_owner", shifted)
    else:
        monkeypatch.setattr(writer._Projection, "ordering", _graft(checked, "peer"))
    export = writer.export_result_contract(contract, checked)
    with pytest.raises(c.ResultError, match="CORRESPONDENCE"):
        runtime.verify_bound_export(export, checked)
