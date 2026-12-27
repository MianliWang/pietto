"""The replay's entry: `decode_public`, `decode_batch_public`, the validation memo and the decoder each document takes."""

from __future__ import annotations

from collections import Counter
from collections.abc import Iterator
from contextlib import contextmanager
import json
import re
from typing import Any

from _pietto_sql_emission import _need, CLI_ERROR_KINDS, CODES, encoded
from _pietto_sql_emission_decoder import _decode_fixed_public
from _pietto_sql_emission_document import (
    _contract_shape,
    _field_compatibility,
    _field_premises,
    _identifier_token,
    _keys,
    _location,
    _measures,
    _ordinal,
    _pairs,
    _public_premises,
    _records,
    _reference,
    _selected_scan,
    _without_hint,
    _without_value_spaces,
)
from _pietto_sql_emission_parameters import (
    _decode_parameterized_public,
    PARAMETERIZED_FORMAT,
)
from _pietto_sql_emission_requirements import _requirement_premises
from _pietto_sql_emission_select import _decode_named_sql


def decode_batch_public(data: bytes) -> dict[str, Any]:
    """Strictly decode the additive batch envelope and every contained document."""
    _need(type(data) is bytes and 0 < len(data) <= 64 * 1024 * 1024)
    try:
        document: dict[str, Any] = json.loads(
            data.decode("utf-8"),
            object_pairs_hook=_pairs,
            parse_constant=lambda _: (_ for _ in ()).throw(ValueError("nonfinite")),
        )
        _keys(document, ("failure", "format", "items", "status"))
        _need(
            document["format"] == "pietto.sql-emission.batch.v1"
            and document["status"] in {"VERIFIED", "BLOCKED", "INPUT_REJECTED"}
            and type(document["items"]) is list
        )
        failure = document["failure"]
        _need(failure is None or type(failure) is dict)
        failure_status = None
        if failure is not None:
            failed = decode_public(encoded(failure))
            failure_status = failed["status"]
            _need(
                failure_status != "VERIFIED"
                and (
                    not document["items"]
                    and document["status"] == failure_status
                    or (
                        document["items"]
                        and document["status"] == failure_status == "INPUT_REJECTED"
                    )
                )
            )
        statuses: list[str] = []
        owners: set[tuple[str, str, str]] = set()
        for ordinal, item in enumerate(document["items"]):
            _keys(item, ("document", "owner", "path"))
            _keys(item["owner"], ("kind", "module", "name"))
            _need(
                item["owner"]["kind"] in {"table", "query"}
                and all(
                    type(item["owner"][key]) is str and item["owner"][key]
                    for key in ("module", "name")
                )
                and item["path"] == f"artifacts/{ordinal:06d}.json"
                and type(item["document"]) is dict
            )
            identity = (
                item["owner"]["module"],
                item["owner"]["kind"],
                item["owner"]["name"],
            )
            _need(identity not in owners)
            owners.add(identity)
            child = decode_public(encoded(item["document"]))
            statuses.append(child["status"])
            if child["status"] == "VERIFIED":
                _need(child["request"]["owner"] == item["owner"])
        _need(
            (failure_status is not None and not document["items"])
            or (
                failure_status == "INPUT_REJECTED"
                and bool(statuses)
                and set(statuses) == {"VERIFIED"}
            )
            or (
                document["status"] == "VERIFIED"
                and statuses
                and set(statuses) == {"VERIFIED"}
            )
            or (
                document["status"] == "BLOCKED"
                and "BLOCKED" in statuses
                and "INPUT_REJECTED" not in statuses
            )
            or (document["status"] == "INPUT_REJECTED" and "INPUT_REJECTED" in statuses)
        )
        return document
    except (KeyError, TypeError, UnicodeDecodeError, ValueError):
        raise ValueError("invalid batch public emission document") from None


_VALIDATED_PUBLIC: set[bytes] | None = None


@contextmanager
def public_validation_memo() -> Iterator[None]:
    """Validate each distinct public artifact once inside the block.

    Validation is a pure function of the bytes, so a repeated artifact is
    decoded afresh without validating it again; no two callers share a
    document."""
    global _VALIDATED_PUBLIC
    outer = _VALIDATED_PUBLIC
    if outer is None:
        _VALIDATED_PUBLIC = set()
    try:
        yield
    finally:
        _VALIDATED_PUBLIC = outer


def decode_public(data: bytes) -> dict[str, Any]:
    """Validate data only. A decoded document grants no compiler authority."""
    validated = _VALIDATED_PUBLIC
    if validated is not None and type(data) is bytes and data in validated:
        return json.loads(data.decode("utf-8"))
    document = _validated_public(data)
    if validated is not None:
        validated.add(data)
    return document


def _validated_public(data: bytes) -> dict[str, Any]:
    _need(type(data) is bytes and len(data) <= 16 * 1024 * 1024)
    try:
        document: dict[str, Any] = json.loads(
            data.decode("utf-8"),
            object_pairs_hook=_pairs,
            parse_constant=lambda _: (_ for _ in ()).throw(ValueError("nonfinite")),
        )
        _need(
            type(document) is dict
            and document.get("format")
            in {"pietto.sql-emission.v1", PARAMETERIZED_FORMAT}
        )
        status = document.get("status")
        _need(status in {"VERIFIED", "INPUT_REJECTED", "BLOCKED"})
        # Only a VERIFIED query with a parameter header is v2 (D70.02).
        parameterized = document["format"] == PARAMETERIZED_FORMAT
        _need(not parameterized or status == "VERIFIED")
        _need(type(document.get("diagnostics")) is list)
        for diagnostic in document["diagnostics"]:
            _keys(diagnostic, ("code", "severity", "message", "location", "suggestion"))
            _need(
                type(diagnostic["code"]) is str
                and re.fullmatch(r"PIE-[PSIBR][0-9]{4}", diagnostic["code"]) is not None
            )
            _need(
                diagnostic["severity"] in {"error", "warning", "info"}
                and type(diagnostic["message"]) is str
            )
            _need(
                diagnostic["suggestion"] is None
                or type(diagnostic["suggestion"]) is str
            )
            _location(diagnostic["location"])
        if status != "VERIFIED":
            _keys(
                document,
                (
                    "format",
                    "status",
                    "artifact",
                    "blockers",
                    "diagnostics",
                    "cli_errors",
                ),
            )
            _need(
                document["artifact"] is None
                and type(document["blockers"]) is list
                and type(document["cli_errors"]) is list
            )
            for blocker in _records(document["blockers"]):
                _keys(
                    blocker,
                    ("code", "reason", "subject", "location", "related", "suggestion"),
                )
                _need(
                    type(blocker["suggestion"]) is str
                    and bool(blocker["suggestion"].strip())
                )
                blocker["suggestion"].encode("utf-8")
                _need(
                    type(blocker["code"]) is str
                    and CODES.get(blocker["code"]) == blocker["reason"]
                )
                _keys(blocker["subject"], ("reference", "detail"))
                _reference(blocker["subject"]["reference"])
                _need(type(blocker["subject"]["detail"]) is str)
                _location(blocker["location"])
                _need(type(blocker["related"]) is list)
                for location in blocker["related"]:
                    _location(location)
            for error in _records(document["cli_errors"]):
                _keys(error, ("kind", "message", "path"))
                _need(
                    error["kind"] in CLI_ERROR_KINDS and type(error["message"]) is str
                )
                _need(error["path"] is None or type(error["path"]) is str)
            _need(bool(document["cli_errors"]) == (status == "INPUT_REJECTED"))
            _need(
                status == "INPUT_REJECTED"
                or document["blockers"]
                or any(d["severity"] == "error" for d in document["diagnostics"])
            )
            return document
        _keys(
            document,
            (
                "format",
                "status",
                "target",
                "request",
                "sql",
                "fixed_values",
                "parameter_uses",
                "columns",
                "ranges",
                "requirements",
                "diagnostics",
                *(("parameters", "binding_obligations") if parameterized else ()),
                *(key for key in ("measures", "grouping_sets") if key in document),
            ),
        )
        if "measures" in document:
            _measures(document["measures"])
        _need(
            type(document["fixed_values"]) is list
            and type(document["parameter_uses"]) is list
        )
        _need(not any(d["severity"] == "error" for d in document["diagnostics"]))
        target, request = document["target"], document["request"]
        _keys(target, ("family", "release", "environment"))
        _need(
            (target["family"], target["release"])
            in {("postgres", "18.7"), ("mysql", "8.4.13")}
        )
        _keys(request, ("owner", "sources", "contract", "literal_policy"))
        _keys(request["owner"], ("module", "kind", "name"))
        _need(request["owner"]["kind"] in {"table", "query"})
        _need(
            all(
                type(request["owner"][k]) is str and request["owner"][k]
                for k in ("module", "name")
            )
        )
        _need(request["literal_policy"] in {"preserve_literals", "bind_safe_literals"})
        _need(type(request["sources"]) is list and bool(request["sources"]))
        modules = set()
        for source in request["sources"]:
            _keys(source, ("module", "sha256", "byte_count"))
            _need(
                type(source["module"]) is str
                and bool(source["module"])
                and source["module"] not in modules
                and type(source["sha256"]) is str
                and re.fullmatch(r"[0-9a-f]{64}", source["sha256"]) is not None
                and _ordinal(source["byte_count"])
            )
            modules.add(source["module"])
        _need(request["owner"]["module"] in [s["module"] for s in request["sources"]])
        contract = request["contract"]
        _contract_shape(contract)
        _keys(contract, ("format", "target", "sources", "environment"))
        _need(
            contract["format"] == "pietto.emission-contract.v1"
            and contract["target"]
            == {"family": target["family"], "release": target["release"]}
            and contract["environment"] == target["environment"]
        )
        _need(
            type(document["sql"]) is str
            and type(document["columns"]) is list
            and bool(document["columns"])
        )
        sql = document["sql"].encode("utf-8")
        named = sql.startswith(b"WITH ")
        all_premises = _public_premises(contract)
        limits = {
            "sql_bytes": 8 * 1024 * 1024,
            "artifact_bytes": 16 * 1024 * 1024,
            "nodes": 32768,
            "parameters": 65535,
            "columns": 1664 if target["family"] == "postgres" else 4096,
        }
        for premise in all_premises:
            if premise["key"] == "resource_limits" and premise["scope"] == "statement":
                for key, value in premise["value"].items():
                    limits[key] = min(limits[key], value)
        _need(len(sql) <= limits["sql_bytes"] and len(data) <= limits["artifact_bytes"])
        _need(len(document["columns"]) <= limits["columns"])
        _need(
            type(document["ranges"]) is list and type(document["requirements"]) is list
        )
        sources = _records(contract["sources"])
        # Only a statement that reads a physical relation needs a contract
        # source; a VALUES-only statement compiles with none.
        _need(
            bool(sources)
            or not any(
                type(interval.get("subject")) is dict
                and interval["subject"].get("kind") == "source_port"
                for interval in _records(document["ranges"])
            )
        )
        plain = (
            _without_hint(_without_value_spaces(document))
            if target["family"] == "mysql"
            else document
        )
        if parameterized:
            _decode_parameterized_public(plain, limits)
            return document
        if any(
            interval.get("kind") in {"literal", "parameter", "expression_range"}
            for interval in _records(document["ranges"])
        ):
            _decode_fixed_public(plain, limits)
            return document
        _need(document["fixed_values"] == [] and document["parameter_uses"] == [])
        whole, document, sql = document, plain, plain["sql"].encode("utf-8")
        fields = []
        for ordinal, column in enumerate(document["columns"]):
            _keys(
                column,
                (
                    "ordinal",
                    "label",
                    "logical_type",
                    "nullable",
                    "representation",
                    "correspondence",
                ),
            )
            _need(
                type(column["ordinal"]) is int
                and column["ordinal"] == ordinal
                and type(column["label"]) is str
                and bool(column["label"])
            )
            _keys(column["logical_type"], ("kind", "name", "parameters"))
            _need(
                column["logical_type"]["kind"] == "builtin"
                and column["logical_type"]["name"]
                in {
                    "Int",
                    "Bool",
                    "Text",
                    "Decimal",
                    "Float",
                    "Timestamp",
                    "Date",
                    "UUID",
                }
            )
            correspondence = column["correspondence"]
            _keys(
                correspondence,
                (
                    "source",
                    "field",
                    "source_port",
                    "input_port",
                    "export",
                    "projection",
                    "sql_symbol",
                ),
            )
            _need(
                _ordinal(correspondence["field"])
                and type(correspondence["sql_symbol"]) is int
                and correspondence["sql_symbol"] == ordinal + 1
            )
            for key in ("source_port", "input_port", "export", "projection"):
                _reference(correspondence[key])
                _need(correspondence[key]["kind"] == key)
                if not named or key == "source_port":
                    _need(
                        correspondence[key]["position"]
                        == (
                            correspondence["field"]
                            if key in {"source_port", "input_port"}
                            else ordinal
                        )
                    )
            matches = [s for s in sources if s["selector"] == correspondence["source"]]
            _need(len(matches) == 1)
            description = matches[0]
            _keys(description, ("selector", "relation", "scan", "fields", "premises"))
            _need(
                description["scan"] == "relation_rows"
                and type(description["fields"]) is list
            )
            _need(correspondence["field"] < len(description["fields"]))
            field = description["fields"][correspondence["field"]]
            _keys(field, ("ordinal", "name", "column", "representation"))
            # JSON type equality matters: a copied dictionary is not a check.
            _need(
                field["ordinal"] == correspondence["field"]
                and encoded(column["representation"])
                == encoded(field["representation"])
            )
            _keys(column["representation"], ("storage", "nullable", "domain"))
            _need(
                encoded(column["logical_type"])
                == encoded(
                    _field_compatibility(field["representation"], target["family"])
                ),
                "declared output type is not the physical source type",
            )
            _need(
                column["nullable"] == column["representation"]["nullable"]
                and (
                    type(column["nullable"]) is bool or column["nullable"] == "unknown"
                )
            )
            fields.append((column, description, field))
        _need(all(item[1] is fields[0][1] for item in fields))
        # The same selected scan, field law and premise obligations as the
        # literal-containing grammar; a grammar never owns a weaker contract.
        description, source_positions, statements = _selected_scan(
            document, contract, all_premises, target["family"]
        )
        _need(description is fields[0][1], "selected scan is not the projected source")
        scan_premises = sorted([*statements, *source_positions])
        for field in fields[0][1]["fields"]:
            _field_compatibility(field["representation"], target["family"])
        ranges = iter(document["ranges"])
        offset = 0

        def token(kind, role, expected, subject):
            nonlocal offset
            interval = next(ranges)
            _keys(interval, ("start", "end", "kind", "role", "subject", "origins"))
            _need(
                type(interval["start"]) is int
                and type(interval["end"]) is int
                and interval["start"] == offset
                and offset < interval["end"] <= len(sql)
            )
            _need((interval["kind"], interval["role"]) == (kind, role))
            _reference(interval["subject"])
            _need(interval["subject"] == subject)
            _need(type(interval["origins"]) is list)
            for origin in interval["origins"]:
                _keys(origin, ("position", "role", "sources"))
                _need(
                    _ordinal(origin["position"])
                    and type(origin["role"]) is str
                    and type(origin["sources"]) is list
                )
                for source in origin["sources"]:
                    _keys(source, ("path", "kind", "location"))
                    _need(type(source["path"]) is str and type(source["kind"]) is str)
                    _location(source["location"])
            text = sql[offset : interval["end"]].decode("utf-8")
            if kind == "identifier":
                _need(_identifier_token(text, target["family"], role) == expected)
            else:
                _need(text == expected)
            offset = interval["end"]

        if not named:
            token(
                "syntax", "select", "SELECT ", {"kind": "selected_plan", "position": 0}
            )
            for i, (column, description, field) in enumerate(fields):
                if i:
                    token(
                        "syntax",
                        "separator",
                        ", ",
                        column["correspondence"]["projection"],
                    )
                token(
                    "identifier",
                    "column_scope",
                    "s0",
                    column["correspondence"]["input_port"],
                )
                token(
                    "syntax", "qualifier", ".", column["correspondence"]["projection"]
                )
                token(
                    "identifier",
                    "column",
                    field["column"],
                    column["correspondence"]["source_port"],
                )
                token("syntax", "alias", " AS ", column["correspondence"]["projection"])
                token(
                    "identifier",
                    "label",
                    column["label"],
                    column["correspondence"]["export"],
                )
            definition = {"kind": "definition", "position": 0}
            use = {"kind": "input_use", "position": 0}
            token("syntax", "from", " FROM ", definition)
            token(
                "identifier",
                "namespace",
                fields[0][1]["relation"]["namespace"],
                definition,
            )
            token("syntax", "qualifier", ".", definition)
            token(
                "identifier", "relation", fields[0][1]["relation"]["name"], definition
            )
            token("syntax", "alias", " AS ", use)
            token("identifier", "relation_scope", "s0", use)
            _need(next(ranges, None) is None and offset == len(sql))
        original, generated = [], []
        for requirement in _records(document["requirements"]):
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
                and requirement["rule"]
                in ({"R01", "R02", "R03", "R23"} if named else {"R01", "R02", "R23"})
                and requirement["disposition"] == "checked_rule"
            )
            _reference(requirement["subject"])
            _need(
                type(requirement["premises"]) is list
                and all(_ordinal(v) for v in requirement["premises"])
                and type(requirement["evidence"]) is list
            )
            bucket = original if requirement["denominator"] == "original" else generated
            _need(
                type(requirement["ordinal"]) is int
                and requirement["ordinal"] == len(bucket)
            )
            bucket.append(requirement)
        if not named:
            n = len(fields)
            _need(3 + 2 * n <= limits["nodes"])
            expected_original = Counter(
                {
                    "source_realization": 1,
                    "export_representation": n,
                    "expression": n,
                    "stage_value": len(fields[0][1]["fields"]),
                    "scope": 1,
                    "result": 2 * n,
                }
            )
            expected_generated = [
                ("qualified_scan", "R01", None, "scan"),
                *[
                    ("source_representation", "R02", None, ("field", f["ordinal"]))
                    for f in fields[0][1]["fields"]
                ],
                *[
                    (
                        "field_projection",
                        "R02",
                        None,
                        ("field", c["correspondence"]["field"]),
                    )
                    for c, _, _ in fields
                ],
                ("read_only_select_bytes", "R23", None, "none"),
            ]
            field_uses = [
                (
                    c["correspondence"]["field"],
                    c["correspondence"]["projection"]["position"],
                    0,
                )
                for c, _, _ in fields
            ]
        else:
            expected_original, expected_generated, field_uses = _decode_named_sql(
                document, fields, limits
            )
        _need(
            Counter(r["kind"] for r in original) == expected_original,
            "original requirement denominator",
        )
        for requirement in original:
            expected_rule = (
                "R03"
                if named and requirement["kind"] == "scope"
                else "R01"
                if requirement["kind"] in {"source_realization", "expression", "scope"}
                else "R02"
            )
            _need(requirement["rule"] == expected_rule)
        _need(
            len(generated) == len(expected_generated),
            "generated requirement denominator",
        )
        naming = [
            i
            for i, premise in enumerate(all_premises)
            if premise["key"] == "identifier_case" and premise["scope"] == "statement"
        ]
        # This grammar has exactly one physical scan occurrence, so it resolves its
        # premise sentinels through the same occurrence-indexed shape the staged
        # grammar uses rather than a second, flat convention.
        occurrence_premises = [scan_premises]
        physical = [
            _field_premises(all_premises, description, scan_premises, field_uses)
        ]
        for i, (actual, (kind, rule, subject, key)) in enumerate(
            zip(generated, expected_generated, strict=True)
        ):
            _need(actual["kind"] == kind and actual["rule"] == rule)
            _need(
                actual["premises"]
                == _requirement_premises(key, naming, occurrence_premises, physical),
                "requirement premise domain",
            )
            _need(
                actual["subject"]
                == (subject if subject is not None else {"kind": kind, "position": i})
            )
        return whole
    except (
        KeyError,
        IndexError,
        TypeError,
        StopIteration,
        UnicodeError,
        RecursionError,
    ) as error:
        raise ValueError("malformed public emission artifact") from error
