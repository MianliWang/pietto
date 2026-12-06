"""Renderer ``api-render-1``: one public Python API call as process bytes (conformance cells).

    python -I tests/_pietto_harness_conformance_launch.py MODE TRACE api CALL PROJECT MODULE KIND NAME DIALECT CONTRACT POLICY

CALL is one of:

- ``compile-sql``: ``pietto.compiler.compile_sql``; stdout is ``document``
  byte for byte, the exit code 0/1/2 for VERIFIED/BLOCKED/INPUT_REJECTED
  (the equality law of docs/spec/python-compile-api-v1.md), stderr empty.
- ``compile-all-sql``: ``compile_all_sql`` with only ``dialect``,
  ``emission_contract`` and ``literal_policy``; same rendering.
- ``compile-query-export``: ``pietto.execution.compile_query``, then
  ``export_bundle`` and ``load_bundle`` of the exported records; stdout is a
  sequence of frames ``NAME LEN\\nBYTES\\n`` (see below), exit 0.

Any exception a call raises is rendered as frames ``error.type`` and
``error.text`` (plus ``error.status`` and ``error.emission`` for
CompileRejected) and exit 3, so a documented refusal is still bytes. The
identity records (pin, producer, compatibility) are identity-bearing and are
expected to differ for a different build (r19 3.3 family 6).
"""

from __future__ import annotations

import json
import sys

STATUS_EXIT = {"VERIFIED": 0, "BLOCKED": 1, "INPUT_REJECTED": 2}


def frame(out, name: str, data: bytes | str) -> None:
    if isinstance(data, str):
        data = data.encode("utf-8")
    out.write(name.encode("utf-8") + b" " + str(len(data)).encode() + b"\n")
    out.write(data + b"\n")


def properties(query) -> bytes:
    value = {
        "dialect": query.dialect,
        "kind": query.kind,
        "literal_policy": query.literal_policy,
        "module": query.module,
        "name": query.name,
        "origin": query.origin,
        "parameters": [list(item) for item in query.parameters],
        "release": query.release,
        "slots": list(query.slots),
    }
    return json.dumps(value, ensure_ascii=False, sort_keys=True).encode("utf-8")


def error(out, caught: BaseException) -> int:
    frame(out, "error.type", type(caught).__name__)
    frame(out, "error.text", str(caught))
    status = getattr(caught, "status", None)
    if isinstance(status, str):
        frame(out, "error.status", status)
    emission = getattr(caught, "emission", None)
    if isinstance(emission, bytes):
        frame(out, "error.emission", emission)
    return 3


def main(argv: list[str]) -> int:
    call, project, module, kind, name, dialect, contract, policy = argv
    out = sys.stdout.buffer
    if call in {"compile-sql", "compile-all-sql"}:
        from pietto.compiler import compile_all_sql, compile_sql

        try:
            if call == "compile-sql":
                result = compile_sql(
                    project,
                    module=module,
                    kind=kind,
                    name=name,
                    dialect=dialect,
                    emission_contract=contract,
                    literal_policy=policy,
                )
            else:
                result = compile_all_sql(
                    project,
                    dialect=dialect,
                    emission_contract=contract,
                    literal_policy=policy,
                )
        except Exception as caught:  # rendered, never swallowed silently
            return error(out, caught)
        out.write(result.document)
        return STATUS_EXIT[result.status]
    if call != "compile-query-export":
        raise SystemExit(f"unknown call: {call}")
    from pietto.execution import compile_query, export_bundle, load_bundle

    try:
        query = compile_query(
            project,
            module=module,
            kind=kind,
            name=name,
            dialect=dialect,
            emission_contract=contract,
            literal_policy=policy,
        )
    except Exception as caught:
        return error(out, caught)
    frame(out, "compiled.properties", properties(query))
    frame(out, "compiled.emission", query.emission or b"")
    try:
        bundle = export_bundle(query)
    except Exception as caught:
        frame(out, "export", "refused")
        return error(out, caught)
    frame(out, "bundle.payload", bundle.payload)
    frame(out, "bundle.pin", bundle.pin)
    frame(out, "bundle.producer", bundle.producer)
    frame(out, "bundle.compatibility", bundle.compatibility)
    try:
        loaded = load_bundle(
            bundle.payload,
            expected_pin=bundle.pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
        )
    except Exception as caught:
        frame(out, "load", "refused")
        return error(out, caught)
    frame(out, "loaded.properties", properties(loaded))
    frame(out, "loaded.emission", "None" if loaded.emission is None else "bytes")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
