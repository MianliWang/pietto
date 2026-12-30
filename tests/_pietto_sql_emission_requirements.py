"""The row path's denominators: generated requirements and their premises."""

from __future__ import annotations

import json
from typing import Any, cast

from _pietto_sql_emission import (
    _need,
    AGGREGATE_DEMAND_RULES,
    encoded,
    RESULT_DEMAND_RULES,
    SET_DEMAND_RULE,
    WINDOW_DEMAND_RULES,
)
from _pietto_sql_emission_document import _field_premises, _keys, _ordinal, _reference


def _requirement_premises(key, naming, scan_premises, physical):
    """Resolve one premise sentinel; a JOIN names its own scan occurrence."""
    if key == "naming":
        return naming
    if key == "scan":
        return scan_premises[0]
    if type(key) is not tuple:
        return []
    if key[0] == "scan":
        return scan_premises[key[1]]
    if key[0] == "field" and len(key) == 3:
        return physical[key[1]][key[2]]
    return physical[0][key[1]]


def _decode_row_denominators(
    document, limits, premises, statements, occurrences, naming, walk
):
    """Both requirement denominators for one decoded stage pipeline."""
    bodies = walk["bodies"]
    field_uses = []
    for column in document["columns"]:
        origin = column["correspondence"].get("computed_origin")
        if origin is None or origin.get("field") is None:
            continue
        _reference(origin["site"])
        _reference(origin["stage"])
        _need(
            origin["site"]["kind"] == "expression_site"
            and origin["stage"]["kind"] == "select_block",
            "computed origin context kinds",
        )
        field_uses.append(
            (origin["field"], origin["site"]["position"], origin["stage"]["position"])
        )
    scan_premises = [sorted([*statements, *positions]) for _, positions in occurrences]
    physical = [
        _field_premises(premises, item, scan_premises[i], field_uses)
        for i, (item, _) in enumerate(occurrences)
    ]
    expected = [*walk["scopes"], *walk["generated"]]
    # A statement with a WITH clause names its generated scopes. An inline let
    # (a captured let a Collect read collects) is a body without one.
    generated_scopes = bool(walk["ctes"])
    if generated_scopes:
        expected.append(("nonrecursive_with_bytes", None, "R23", [], None))
    originals, actual = [], []
    for requirement in document["requirements"]:
        _keys(
            requirement,
            (
                "denominator",
                "ordinal",
                "kind",
                "subject",
                "rule",
                "disposition",
                "premises",
                "evidence",
            ),
        )
        _need(
            requirement["denominator"] in {"original", "generated"}
            and requirement["disposition"] == "checked_rule"
        )
        _reference(requirement["subject"])
        _need(
            type(requirement["premises"]) is list
            and all(_ordinal(i) and i < len(premises) for i in requirement["premises"])
        )
        _need(type(requirement["evidence"]) is list)
        bucket = originals if requirement["denominator"] == "original" else actual
        _need(
            type(requirement["ordinal"]) is int
            and requirement["ordinal"] == len(bucket)
        )
        bucket.append(requirement)
    _need(len(expected) == len(actual), "generated requirement denominator")
    opaque_subjects = set()
    for i, (item, (kind, subject, rule, key, evidence)) in enumerate(
        zip(actual, expected, strict=True)
    ):
        _need((item["kind"], item["rule"]) == (kind, rule), "generated requirement")
        if type(subject) is tuple and subject[0] == "opaque":
            _need(
                item["subject"]["kind"] == subject[1]
                and encoded(item["subject"]) not in opaque_subjects,
                "generated opaque requirement subject",
            )
            opaque_subjects.add(encoded(item["subject"]))
        else:
            _need(
                item["subject"]
                == (subject if subject is not None else {"kind": kind, "position": i}),
                "generated requirement subject",
            )
        positions = (
            _requirement_premises(key, naming, scan_premises, physical)
            if type(key) in {str, tuple}
            else key
        )
        _need(item["premises"] == positions, "generated requirement premises")
        if evidence is None:
            _need(item["evidence"] == [], "generated requirement evidence")
        elif evidence == "checked":
            continue
        elif type(evidence) is dict:
            _need(item["evidence"] == [evidence], "generated operator evidence")
        elif type(evidence) is list:
            _need(item["evidence"] == evidence, "generated checked evidence")
        elif type(evidence) is tuple and evidence[0] == "either":
            _need(item["evidence"] in evidence[1], "generated operator evidence")
        elif type(evidence) is tuple and evidence[0] == "result":
            _need(len(item["evidence"]) == 1, "result requirement evidence")
            entry = cast(dict[str, Any], item["evidence"][0])
            _need(
                entry.get("carrier") in {"ordinary", "rebound", "completed"}
                and all(
                    entry.get(k) in v if k == "nulls" else entry.get(k) == v
                    for k, v in evidence[1].items()
                ),
                "result requirement evidence",
            )
        else:
            _, block, expression = evidence
            _need(len(item["evidence"]) == 1, "reference evidence")
            entry = cast(dict[str, Any], item["evidence"][0])
            _keys(entry, ("site", "context"))
            _reference(entry["site"])
            _need(
                entry["site"]["kind"] == "expression_site"
                and entry["context"] == block,
                "a reference declares the stage it was read in",
            )
    # Original demands: every family keeps its own re-derived rule and no premise.
    # A JOIN unit is its own generated scope, not an authored stage block, so the
    # retained scope demands cover exactly the emitted stage bodies.
    blocks = sorted(
        (
            body["block"]
            for body in bodies
            if not body.get("join")
            and not body.get("result")
            and not body.get("set")
            and not body.get("values")
        ),
        key=lambda block: block["position"],
    )

    def demanded(subjects, emitted):
        """The demands name what the statement holds, and what it leaves out."""
        if not walk["left_out"]:
            return subjects == emitted
        rest = iter(subjects)
        return all(any(item == subject for subject in rest) for item in emitted)

    families: dict[str, list[dict[str, Any]]] = {}
    for item in originals:
        families.setdefault(item["kind"], []).append(item)
        _need(item["premises"] == [], "original requirement premises")
    _need(
        demanded([item["subject"] for item in families.get("scope", ())], blocks),
        "scope demands do not match the emitted stage bodies",
    )
    _need(
        demanded(
            [item["subject"] for item in families.get("filter", ())],
            sorted(walk["filters"], key=lambda filter_ref: filter_ref["position"]),
        ),
        "filter demands do not match the emitted predicate roots",
    )
    _need(
        demanded(
            [item["subject"] for item in families.get("source_realization", ())],
            walk["source_definitions"],
        ),
        "source realization demand",
    )
    positions = sorted(
        item["subject"]["position"] for item in families.get("expression", ())
    )
    _need(
        all(
            item["subject"]["kind"] == "expression"
            for item in families.get("expression", ())
        )
        and positions == list(range(len(positions)))
        and (
            positions == sorted(walk["expressions"])
            or walk["left_out"]
            and set(walk["expressions"]) < set(positions)
        ),
        "expression demands do not match the decoded expressions",
    )
    stage_positions = sorted(
        item["subject"]["position"] for item in families.get("stage_value", ())
    )
    _need(
        all(
            item["subject"]["kind"] == "stage_port"
            for item in families.get("stage_value", ())
        )
        and stage_positions == list(range(len(stage_positions))),
        "stage value demands",
    )
    for key in walk["ports"]:
        port = json.loads(key)
        _need(port["position"] in stage_positions, "a read port has no stage demand")
    for item in originals:
        kind, subject = item["kind"], item["subject"]
        if kind == "filter":
            rule = "R06"
        elif kind == "expression":
            if walk["left_out"] and subject["position"] not in walk["expressions"]:
                # The statement has no text of it to decode its rule from.
                continue
            rule = walk["rules"].get(subject["position"], "R01")
        elif kind == "fixed_literal_transport":
            rule = "R04"
        elif kind == "scope":
            rule = "R03" if generated_scopes else "R01"
        elif kind == "source_realization":
            rule = "R01"
        elif kind == "aggregation":
            rule = AGGREGATE_DEMAND_RULES.get(subject["kind"], "R12")
        elif kind == "window":
            rule = WINDOW_DEMAND_RULES.get(subject["kind"], "R14")
        elif kind == "result":
            rule = RESULT_DEMAND_RULES.get(subject["kind"], "R02")
        elif kind == "set":
            rule = SET_DEMAND_RULE
        elif kind == "collection":
            rule = "R27"
        else:
            rule = "R02"
        _need(item["rule"] == rule, "original requirement rule")
    actual_result_ports = [
        item["subject"]["position"]
        for item in families.get("result", ())
        if item["subject"]["kind"] == "result_port"
    ]
    allocated_result_ports = walk["result_ports"]
    _need(
        demanded(sorted(actual_result_ports), allocated_result_ports)
        and sorted(actual_result_ports) == list(range(len(actual_result_ports))),
        "complete result port allocation inventory",
    )
    # Phase71 S08: each Collect read keeps S06's three COLLECTION demands (its
    # read twice, then its nested export), in read order, and only those.
    collects = walk.get("collects", [])
    positions = [lateral["collect"]["position"] for lateral in collects]
    _need(
        all(lateral["collect"]["kind"] == "collect" for lateral in collects)
        and (
            positions == sorted(set(positions))
            if walk["left_out"]
            else positions == list(range(len(collects)))
        ),
        "Collect reads are emitted in read order",
    )
    emitted = (
        [
            subject
            for lateral in collects
            for subject in (
                lateral["collect"],
                lateral["collect"],
                lateral["export"],
            )
        ]
        + [export for _collect, export in walk.get("carried_collections", ())]
        + [entry["ref"] for entry in walk.get("unnests", ()) for _ in range(2)]
    )
    _need(
        [
            item["subject"]
            for item in families.get("collection", ())
            # A read whose column nothing reads is left out, and keeps its demands.
            if not walk["left_out"] or item["subject"] in emitted
        ]
        == emitted,
        "COLLECTION demands do not match the emitted Collect reads",
    )
    _need(
        3 * len(bodies)
        + 2 * sum(len(body["columns"]) for body in bodies)
        + sum(2 + len(body["columns"]) for body in bodies[:-1])
        + walk["scalar_nodes"]
        <= limits["nodes"]
    )
