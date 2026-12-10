"""Actual source meaning acquisition precedes private physical result adaptation."""

import json

import pytest

import _pietto_results_product as probe
from pietto._project import project_scalar_meaning as meaning
from pietto._project import project_result_contract as contract


@pytest.fixture(scope="module")
def roots(tmp_path_factory):
    root = tmp_path_factory.mktemp("scalar-meaning-roots")
    return {
        target: probe.temporal_premise(root / target, target)
        for target in ("postgres", "mysql")
    }


TIMESTAMP_LAW = {
    "kind": "timestamp",
    "calendar": "proleptic_gregorian",
    "resolution": "microsecond",
    "timezone": "absent",
    "lower": [1000, 1, 1, 0, 0, 0, 0],
    "upper": [9999, 12, 31, 23, 59, 59, 499999],
}


@pytest.fixture(scope="module")
def clocked(tmp_path_factory):
    """The temporal premise's four source outputs, then `seen` and `again`."""
    source = probe.temporal_source("postgres") + (
        "        seen = now()\n        again = now()\n"
    )
    checked = probe.build_neutral(
        tmp_path_factory.mktemp("clocked") / "project", {"main.pietto": source}
    )
    bundle = meaning.acquire_scalar_meaning(checked)
    return (
        checked,
        bundle,
        contract.build_result_contract(checked, scalar_meaning=bundle),
    )


def _view(document):
    from pietto._project import project_result_contract_pure_boundary as pure

    return pure.decode_contract(pure.encode_document(document))


@pytest.mark.parametrize(
    "damage", ("clock-to-source", "source-to-clock", "dangling-clock", "clock-law")
)
def test_clock_correspondence_reads_the_verified_leaves(
    roots, clocked, monkeypatch, damage
):
    """A well-formed document that names the other meaning of a leaf does not
    correspond; neither does a clock description that the wire check missed,
    which the verified leaves do not read or whose law differs."""
    from pietto._project import project_result_contract_portable as writer
    from pietto._project import project_result_contract_pure_boundary as pure
    import _pietto_results_correspondence as runtime

    checked, _, built = clocked
    if damage == "dangling-clock":
        checked, _, _, built = roots["postgres"]
    bad = json.loads(writer.export_result_contract(built, checked).canonical_bytes)
    if damage == "clock-to-source":
        bad["fields"][4]["meaning"] = 0
    elif damage == "source-to-clock":
        bad["fields"][0]["meaning"] = "statement_clock"
    else:
        monkeypatch.setattr(pure, "validate_document", lambda doc, **_: doc)
        bad["statement_clock"] = json.loads(json.dumps(TIMESTAMP_LAW))
        if damage == "clock-law":
            bad["statement_clock"]["upper"][-1] = 999999
    with pytest.raises(contract.ResultError, match="CORRESPONDENCE"):
        runtime.verify_contract_correspondence(_view(bad), built, checked)
