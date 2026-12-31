"""The conformance comparator: part-by-part differences, the identity mask, the register and the counts.

Parity is bytes: two records of a cell are equal when the exit code, stdout,
stderr, every file the cell created, changed or deleted, the ``HOME`` entries
and the time-out flag are equal. A JSON part is also compared canonically,
only to classify a difference as ``value-equal`` or ``differ``; both are
differences. A difference passes only under a valid row of
``tests/conformance/register.toml`` for the same comparison (``between``):
``anchor~current`` is the reference release's stored outcome against the
running install, the comparison since the Python implementation left (R-L5-6),
on the anchor's interpreter and platform; ``linux~platform`` is the same run's
install there against another platform's (lead 2026-12-07T06:13Z). The register's format and rules are the
conformance-register-1 rules: format, stage, the pinned match set, non-empty
or a reproducer, coverage, used, and each cell of a row shows what the row's
entry in ``_pietto_harness_conformance_shows.py`` names; R-LAG rows and
families over 0.5% registered are reported.
"""

from __future__ import annotations

import json
import re
import tomllib
from bisect import bisect_left
from collections.abc import Iterator
from datetime import date
from functools import cache, lru_cache
from pathlib import Path

from _pietto_harness_conformance_corpus import (
    CONFORMANCE,
    family,
    fsname,
    ids_digest,
    selector_matches,
    sha,
    split_cell,
    split_selector,
    utf8,
)
from _pietto_harness_conformance_shows import EVERY, SHOWS

IDENTITY_FRAMES = ("bundle.compatibility", "bundle.producer", "bundle.pin")
BUNDLE_FRAMES = (*IDENTITY_FRAMES, "bundle.payload")
VERSION = (
    "producer.version"  # R-L5-7: the version the build prints, masked like an identity
)
CAPABILITIES = "initialize.capabilities"  # what `pietto lsp` advertises since the reference release
CONTENT_DOMAIN = b"pietto.compiled-execution.content.v1\0"  # the content pin's domain
BUILD_DOMAIN = b"pietto.compiled-build.v2\0"  # the producer's domain
BUNDLE_FORMAT = b'"format":"pietto.compiled-execution.v3"'
API_FRAME = re.compile(rb"([a-z.]+) (0|[1-9][0-9]*)\n")
LSP_HEADER = re.compile(rb"Content-Length: ([0-9]+)\r\n\r\n")
CLI_VERSION = re.compile(rb"pietto ([0-9][0-9A-Za-z.+!-]*)\n")
SERVER_INFO = re.compile(
    rb'"serverInfo":\{"name":"pietto","version":"[0-9][0-9A-Za-z.+!-]*"\}'
)
ADDED_CAPABILITIES = (
    b',"referencesProvider":true',
    b',"codeActionProvider":true',
    b'"triggerCharacters":["."]',
)
HEX64 = re.compile(rb"[0-9a-f]{64}")
# The accepted releases that replaced 0.2.3's, both ways and of one length each, so that no frame
# or Content-Length changes. No input of the pack names a new one.
_MOVED = ((b"18.6", b"18.7"), (b"8.4.12", b"8.4.13"), (b"3.53.1", b"3.53.2"))
RELEASES = {a: b for pair in _MOVED for a, b in (pair, pair[::-1])}
_RELEASE = b"|".join(re.escape(text) for text in RELEASES)
CONTRACT_RELEASE = re.compile(rb'("release"\s*:\s*"\s*)(%b)(?=")' % _RELEASE)
# Where Pietto prints a release: a contract's member, a hint, a repr and a text header, each
# perhaps inside a JSON string, an engine's name, and the frame of a query's ``release`` alone.
PRINTED_RELEASE = re.compile(
    rb'(\brelease\\*"\s*:\s*\\*"\s*|\brelease is \\*"|\brelease=\'|\btarget: [a-z]+ '
    rb"|\.repr [0-9]+\n'|\b(?:PostgreSQL|MySQL|SQLite) )(%b)(?![0-9.])" % _RELEASE
)
GLOB = re.compile(r"[*?\[]")
BETWEEN = (
    "anchor~current",
    "pure-3.12.13~current",
    "pure-3.14.5~current",
    "linux~platform",
)
STAGES = ("port", "parity", "switched")
# category: (allowed between, allowed stages, extra required fields)
CATEGORIES = {
    "R-REPAIR": ({"anchor~current"}, set(STAGES), {"release"}),
    "R-ADD": ({"anchor~current"}, set(STAGES), {"switch"}),
    "R-OPEN": ({"anchor~current"}, set(STAGES), {"authority"}),
    "R-CPY": ({"pure-3.12.13~current", "pure-3.14.5~current"}, set(STAGES), set()),
    "R-PKG": (set(BETWEEN), {"switched"}, {"authority"}),
    "R-BRK": ({"anchor~current"}, {"parity", "switched"}, {"switch", "authority"}),
    "R-LAG": ({"anchor~current"}, set(STAGES), {"lags", "opened"}),
    "MASKED": ({"anchor~current"}, set(STAGES), {"masked", "ruling"}),
    "KNOWN_DIFFERENCE": (
        {"anchor~current", "linux~platform"},
        set(STAGES),
        {"reproducer"},
    ),
}
OPTIONAL = {"release", "reproducer"}
ROW_KEYS = {"id", "category", "between", "cells", "match", "reason", "approved"}
QUARANTINE_KEYS = {"id", "cells", "match", "reason", "opened", "approved"}
SHARE = 0.005
ROOT = Path(__file__).resolve().parent.parent


class RegisterError(Exception):
    """A malformed register: the comparison stops (fail closed)."""


# Records ---------------------------------------------------------------------------


def frame(name: str, data: bytes) -> bytes:
    return fsname(name) + b" " + str(len(data)).encode() + b"\n" + data + b"\n"


def outcome(
    exit_code: int, stdout: bytes, stderr: bytes, files: dict[str, tuple[str, bytes]]
) -> str:
    """The ``pietto-conformance-outcome-1`` digest of a cell's process bytes."""

    parts = [
        b"pietto-conformance-outcome-1\n",
        f"exit {exit_code}\n".encode(),
        frame("stdout", stdout),
        frame("stderr", stderr),
    ]
    for rel in sorted(files, key=fsname):
        op, data = files[rel]
        parts.append(
            frame("deleted " + rel, b"")
            if op == "deleted"
            else frame("file " + rel, data)
        )
    return sha(b"".join(parts))


# The bundle masks: a bundle's identity values (R-W9-26), and the bundle whole (Q17) ----


def api_frames(
    data: bytes, names: re.Pattern[bytes] = API_FRAME
) -> list[tuple[bytes, bytes]] | None:
    """The api-render-1 frames ``NAME LEN\\nBYTES\\n`` of ``data`` (another renderer's with
    its ``names``), or None unless it is exactly such frames."""

    found, at = [], 0
    while at < len(data):
        head = names.match(data, at)
        if head is None:
            return None
        end = head.end() + int(head.group(2))
        if data[end : end + 1] != b"\n":
            return None
        found.append((head.group(1), data[head.end() : end]))
        at = end + 1
    return found


def identity_mask(data: bytes) -> tuple[bytes, dict[str, str]] | None:
    """``data`` with its producer-identity values masked, and those values; None unless it holds one
    v3 bundle: each frame once, and the identities the ones that the printed payload gives. A mask
    keeps its value's length, so frame lengths still compare."""

    frames = api_frames(data)
    if frames is None:
        return None
    named = dict(frames)
    values = {name: named.get(name.encode(), b"") for name in IDENTITY_FRAMES}
    payload = named.get(b"bundle.payload")
    if (
        len(named) != len(frames)
        or payload is None
        or BUNDLE_FORMAT not in payload
        or not all(HEX64.fullmatch(v) for v in values.values())
        or b'"compatibility":"%b"' % values["bundle.compatibility"] not in payload
    ):
        return None
    pin = sha(CONTENT_DOMAIN + len(payload).to_bytes(8, "big") + payload)
    if (values["bundle.pin"].decode(), values["bundle.producer"].decode()) != (
        pin,
        sha(BUILD_DOMAIN + payload),
    ):
        return None
    for name, value in values.items():
        data = data.replace(value, f"<{name}>".ljust(64, "#").encode())
    return data, {name: value.decode() for name, value in values.items()}


def masked_digest(data: bytes | None) -> str | None:
    mask = identity_mask(data) if data is not None else None
    return None if mask is None else sha(mask[0])


def bundle_digest(data: bytes | None) -> str | None:
    """The digest of ``data`` with its bundle frames empty, or None when it prints no bundle: what a
    bundle of another format leaves to compare, the live and the loaded query's frames."""

    frames = api_frames(data) if data is not None else None
    if not frames or b"bundle.payload" not in dict(frames):
        return None
    return sha(
        b"".join(
            frame(name.decode(), b"" if name.decode() in BUNDLE_FRAMES else body)
            for name, body in frames
        )
    )


def _move(places: re.Pattern[bytes], data: bytes) -> bytes:
    return places.sub(lambda m: m[1] + RELEASES[m[2]], data)


def read_release(data: bytes) -> bytes:
    """An input file whose contract names this tree's release where 0.2.3 read its own, and the
    other way round: the two change places, so no two inputs become one."""

    return _move(CONTRACT_RELEASE, data)


def printed_release(data: bytes) -> bytes:
    """What a cell printed or wrote, with ``read_release``'s change taken back wherever a release
    is named. A bundle's own frames keep theirs: they are held to digests over their own bytes."""

    frames = api_frames(data)
    if frames is None or b"bundle.payload" not in dict(frames):
        return _move(PRINTED_RELEASE, data)
    return b"".join(
        frame(
            name.decode(),
            body if name.decode() in BUNDLE_FRAMES else _move(PRINTED_RELEASE, body),
        )
        for name, body in frames
    )


def version_mask(data: bytes, version: str) -> bytes | None:
    """``data`` with the producer version it prints written as ``version``, or None when it prints
    none: a ``pietto --version`` stdout, or the ``serverInfo`` of each frame of an LSP stdout, whose
    Content-Length then follows its body (R-L5-7). The capabilities that the same
    ``initialize`` answer adds are taken out."""

    if CLI_VERSION.fullmatch(data):
        return b"pietto %b\n" % version.encode()
    info = b'"serverInfo":{"name":"pietto","version":"%b"}' % version.encode()
    parts, at, hits = [], 0, 0
    while (head := LSP_HEADER.match(data, at)) and head.end() + int(
        head.group(1)
    ) <= len(data):
        body, n = SERVER_INFO.subn(
            info, data[head.end() : head.end() + int(head.group(1))]
        )
        hits += n
        for member in ADDED_CAPABILITIES if n else ():
            body = body.replace(member, b"", 1)
        parts.append(b"Content-Length: %d\r\n\r\n%b" % (len(body), body))
        at = head.end() + int(head.group(1))
    return b"".join([*parts, data[at:]]) if hits else None


# What a cell shows -----------------------------------------------------------------

# A crash, whatever the cell printed before it: an exit that no command has (an abort or a
# signal), a traceback (the extension silences the panic hook, so a panic is a PanicException in
# one) or the line with which ``pietto lsp`` reports an internal fault and goes on. A KeyError is
# the harness's own where an earlier step of the cell gave no value.
CRASH = re.compile(
    r"\Aexit (?![0-3]\n)\S+|Traceback \(most recent call last\)|pietto lsp: internal error"
    r"|error\.type \d+\n(?:Assertion|Attribute|Index|Name|NotImplemented|Recursion|Runtime|System"
    r"|UnboundLocal|ZeroDivision)Error\b"
)


def shown(record: dict, blobs: dict[str, bytes]) -> str:
    """What a cell shows, the text that a row's pattern reads: its exit code and all that it
    printed and wrote, a quote and a line end inside a JSON text or a repr as outside one."""

    digests = [record[part]["sha256"] for part in ("stdout", "stderr")]
    digests += [part["sha256"] for part in record["files"].values()]
    text = b"\n".join(blobs[digest] for digest in digests).decode("utf-8", "replace")
    text = re.sub(r"""\\+(["'n])""", lambda m: "\n" if m[1] == "n" else m[1], text)
    return f"exit {record['exit']}\n{text}"


def holders(rows: list[dict], ids: list[str]) -> dict[str, list[str]]:
    """Each cell of ``ids`` that one of ``rows`` matches, with those rows' ids."""

    found: dict[str, list[str]] = {}
    for row, hits in _row_matches(rows, ids):
        for ident in hits:
            found.setdefault(ident, []).append(row["id"])
    return found


SUM_ROWS = {"RG-F14-1", "RG-F14-2", "RG-F14-3"}


@cache
def sum_outcomes() -> dict[str, dict[str, str]]:
    """Independent process outcomes for the change from a nullable sum to zero."""
    return json.loads((CONFORMANCE / "sum-outcomes.json").read_bytes())


def evidence(held: list[str], record: dict, blobs: dict[str, bytes]) -> dict:
    """For the record of a cell that the rows ``held`` hold: these rows; its ``misfits``, those
    of them for which the output pattern or the independent outcome fails to match, and
    those of ``EVERY`` that find it and do not hold the cell; the ``crash`` it ends in, or None;
    and what it shows, in a line."""

    text = shown(record, blobs)
    misfits = [
        row
        for row in dict.fromkeys((*held, *EVERY))
        if row in SHOWS
        and (row in held) == (re.search(SHOWS[row], text, re.DOTALL) is None)
    ]
    # A non-null neighbour, a different fallback, or a schema followed by a
    # read failure can all match SHOWS. Bind the whole result to this input.
    for row in held:
        if (
            row in SUM_ROWS
            and row not in misfits
            and sum_outcomes()[row].get(record["id"]) != record["outcome"]
        ):
            misfits.append(row)
    code, *lines = filter(None, text.splitlines())
    codes = dict.fromkeys(re.findall(r"PIE-[A-Z][0-9]{4}", text))
    shows = " ".join(codes) or (lines or ["no output"])[0][:100]
    crash = CRASH.search(text)
    return {
        "rows": held,
        "misfits": misfits,
        "crash": crash and crash[0].splitlines()[-1],
        "shows": f"{code}, {shows}",
    }


def changed(before: dict, after: dict) -> dict[str, str]:
    """For the ``outcomes`` of two runs, each cell that a row held in the first and whose outcome
    is another in the second, with a line that gives its rows, what it showed and shows and, where
    that is the same, the parts that changed. A bundle in which only the build's identity is
    another counts as unchanged."""

    def parts(record: dict) -> dict[str, dict]:
        files = {f"file {rel}": part for rel, part in record["files"].items()}
        return {"stdout": record["stdout"], "stderr": record["stderr"], **files}

    lines = {}
    for ident, old in sorted(before["cells"].items(), key=lambda item: utf8(item[0])):
        new = after["cells"].get(ident)
        if new is None or "rows" not in old or old["outcome"] == new["outcome"]:
            continue
        was, are = parts(old), parts(new)
        other = [name for name in {**was, **are} if was.get(name) != are.get(name)]
        mask = before["masks"].get(ident)
        if (
            (old["exit"], other) == (new["exit"], ["stdout"])
            and mask is not None
            and mask == after["masks"].get(ident)
        ):
            continue
        rows, now = " ".join(old["rows"]), " ".join(new.get("rows", ())) or "no row"
        shows = new.get("shows", f"exit {new['exit']}")
        size = lambda part: f"{part['bytes']} bytes" if part else "none"  # noqa: E731
        lines[ident] = (
            f"{rows}{'' if rows == now else f' -> {now}'}: {ident}: {old['shows']}"
            + (
                f" -> {shows}"
                if old["shows"] != shows
                else "".join(
                    f"; {name} {size(was.get(name))} -> {size(are.get(name))}"
                    for name in other
                )
            )
        )
    return lines


# Differences -----------------------------------------------------------------------


def canonical_json(data: bytes) -> str | None:
    def pairs(items):
        if len({key for key, _ in items}) != len(items):
            raise ValueError("duplicate key")
        return dict(items)

    def constant(name):
        raise ValueError(name)

    try:
        value = json.loads(
            data.decode("utf-8"), object_pairs_hook=pairs, parse_constant=constant
        )
    except (UnicodeDecodeError, ValueError, RecursionError):
        return None
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def describe(
    part: str,
    left_meta: dict,
    right_meta: dict,
    left: bytes | None,
    right: bytes | None,
) -> dict:
    finding = {"part": part, "reference": left_meta, "current": right_meta}
    if left is None or right is None:
        finding.update(
            {
                "class": "differ",
                "summary": f"{part}: digests differ ({left_meta.get('bytes')} vs {right_meta.get('bytes')} bytes)",
            }
        )
        return finding
    offset = next(
        (i for i, (x, y) in enumerate(zip(left, right)) if x != y),
        min(len(left), len(right)),
    )
    finding["offset"] = offset
    hint = ""
    if left.endswith(b"\n") and left[:-1] == right:
        hint = ", trailing newline dropped"
    elif right.endswith(b"\n") and right[:-1] == left:
        hint = ", trailing newline added"
    reference = canonical_json(left)
    finding["class"] = (
        "value-equal"
        if reference is not None and reference == canonical_json(right)
        else "differ"
    )
    at = lambda data: f"0x{data[offset]:02x}" if offset < len(data) else "EOF"  # noqa: E731
    finding["summary"] = (
        f"{part} offset {offset}: {at(left)} vs {at(right)} ({len(left)} vs {len(right)} bytes{hint}; {finding['class']})"
    )
    return finding


def diff(
    reference: dict,
    current: dict,
    fetch_reference,
    fetch_current,
    stored_masks: dict | None = None,
    version: str | None = None,
) -> list[dict]:
    """Every part in which two records of a cell differ, the reference side first. A stdout is a
    ``masked`` finding when it is equal under the identity mask, when it holds a well-formed bundle
    and is equal with its bundle frames empty (for both, the reference side's digest comes from
    ``stored_masks`` when its bytes are not at hand), or when it is equal once the current side's
    producer version is written as ``version`` (the reference release's) and the capabilities it
    added are taken out. Only a MASKED row naming the finding's fields can cover it."""

    found = []
    if reference["exit"] != current["exit"]:
        found.append(
            {
                "part": "exit",
                "class": "differ",
                "summary": f"exit {reference['exit']} vs {current['exit']}",
            }
        )
    for name in ("stdout", "stderr"):
        if reference[name] == current[name]:
            continue
        left, right = (
            fetch_reference(reference[name]["sha256"]),
            fetch_current(current[name]["sha256"]),
        )
        if name == "stdout":
            stored = (stored_masks or {}).get(reference["id"])
            masks = (
                (IDENTITY_FRAMES, masked_digest, "identity"),
                (BUNDLE_FRAMES, bundle_digest, "bundle"),
            )
            equal = next(
                (
                    {
                        "part": "stdout",
                        "class": "masked",
                        "fields": list(fields),
                        "summary": f"stdout equal with the {what} masked",
                    }
                    for fields, digest, what in masks
                    if masked_digest(right) is not None
                    and (stored if left is None else digest(left)) == digest(right)
                ),
                None,
            )
            if equal is not None:
                found.append(equal)
                continue
            normal = version_mask(right, version) if version and right else None
            if normal not in (None, right) and sha(normal) == reference[name]["sha256"]:
                found.append(
                    {
                        "part": "stdout",
                        "class": "masked",
                        "fields": [VERSION, CAPABILITIES]
                        if any(member in right for member in ADDED_CAPABILITIES)
                        else [VERSION],
                        "summary": "stdout equal with the producer version masked",
                    }
                )
                continue
        found.append(describe(name, reference[name], current[name], left, right))
    for rel in sorted(set(reference["files"]) | set(current["files"]), key=fsname):
        left, right = reference["files"].get(rel), current["files"].get(rel)
        part = f"file {rel}"
        if left == right:
            continue
        if left is None or right is None or left["op"] != right["op"]:
            found.append(
                {
                    "part": part,
                    "class": "differ",
                    "summary": f"{part}: {left and left['op']} vs {right and right['op']}",
                }
            )
        else:
            found.append(
                describe(
                    part,
                    left,
                    right,
                    fetch_reference(left["sha256"]),
                    fetch_current(right["sha256"]),
                )
            )
    if reference["home"] != current["home"]:
        found.append(
            {
                "part": "home",
                "class": "differ",
                "summary": f"HOME entries {reference['home']} vs {current['home']}",
            }
        )
    if reference.get("timed_out") or current.get("timed_out"):
        found.append(
            {
                "part": "timeout",
                "class": "differ",
                "summary": f"timed out {reference.get('timed_out')} vs {current.get('timed_out')}",
            }
        )
    if not found and reference["outcome"] != current["outcome"]:
        found.append(
            {
                "part": "outcome",
                "class": "differ",
                "summary": "every part equal but the outcome digests differ",
            }
        )
    return found


def selftest(record: dict) -> dict[str, bool]:
    """The comparator on six damage kinds injected into a copy of ``record``: each must be seen."""

    nothing = lambda digest: None  # noqa: E731
    damaged = {
        "exit": {**record, "exit": record["exit"] + 1},
        "stdout digest": {**record, "stdout": {**record["stdout"], "sha256": "0" * 64}},
        "stderr bytes": {
            **record,
            "stderr": {**record["stderr"], "bytes": record["stderr"]["bytes"] + 1},
        },
        "extra file": {
            **record,
            "files": {
                **record["files"],
                "x": {"bytes": 0, "op": "new", "sha256": sha(b"")},
            },
        },
        "home entry": {**record, "home": [*record["home"], "x"]},
        "outcome": {**record, "outcome": "0" * 64},
    }
    seen = {
        kind: bool(diff(record, copy, nothing, nothing))
        for kind, copy in damaged.items()
    }
    seen["undamaged equal"] = not diff(record, dict(record), nothing, nothing)
    return seen


# The register ----------------------------------------------------------------------


def _require(condition: bool, row: str, message: str) -> None:
    if not condition:
        raise RegisterError(f"{row}: {message}")


def _match(row: dict, name: str) -> None:
    match = row.get("match")
    if not (
        isinstance(match, dict)
        and set(match) <= {"count", "ids_sha256"}
        and type(match.get("count")) is int
    ):
        raise RegisterError(f"{name}: match is {{count, ids_sha256}}")
    _require(
        match["count"] == 0
        or bool(HEX64.fullmatch(utf8(str(match.get("ids_sha256", ""))))),
        name,
        "match pins ids_sha256",
    )


def _in_tree(reproducer: object) -> bool:
    """A test node ``tests/<file>.py::<name>`` or ``rust/crates/<crate>/{src,tests}/<file>.rs::<name>``
    whose file defines the test, or a file under ``scripts/``: a reproducer on ``main`` is never a
    path outside the tree."""

    if not isinstance(reproducer, str):
        return False
    path, _, node = reproducer.partition("::")
    file = ROOT / path
    if not node:
        return (
            re.fullmatch(r"scripts/[\w.-]+(?:/[\w.-]+)*", path) is not None
            and ".." not in path.split("/")
            and file.is_file()
            and file.resolve().is_relative_to(ROOT)
        )
    name = node.split("[", 1)[0]
    python = re.fullmatch(r"tests/test_\w+\.py", path) is not None
    rust = (
        re.fullmatch(r"rust/crates/[\w-]+/(?:src|tests)/[\w/-]+\.rs", path) is not None
    )
    return (
        (python or (rust and name == node))
        and name.isidentifier()
        and file.is_file()
        and file.resolve().is_relative_to(ROOT)
        and f"{'def' if python else 'fn'} {name}(" in file.read_text(encoding="utf-8")
    )


def load_register(path: Path) -> dict:
    """The register file, every row checked for format and stage (rules 1 and 2); malformed rows raise."""

    data = tomllib.loads(path.read_text(encoding="utf-8"))
    _require(
        set(data) <= {"schema", "stage", "row", "quarantine"},
        str(path),
        "unknown top-level key",
    )
    _require(
        data.get("schema") == "conformance-register-1" and data.get("stage") in STAGES,
        str(path),
        "schema or stage",
    )
    rows, quarantine, seen = data.get("row", []), data.get("quarantine", []), set()
    for row in rows:
        name = str(row.get("id"))
        category = CATEGORIES.get(row.get("category"))
        if category is None:
            raise RegisterError(f"{name}: unknown category {row.get('category')!r}")
        allowed, stages, extra = category
        known = row["category"] == "KNOWN_DIFFERENCE"
        _require(
            bool(
                re.fullmatch(
                    r"RG-[0-9A-Z]+(?:-[0-9A-Z]+)*"
                    + (r"|RD-(?:R-W9|PL[0-9]+)-[0-9]+" if known else ""),
                    name,
                )
            ),
            name,
            "id",
        )
        _require(
            ROW_KEYS | extra <= set(row) <= ROW_KEYS | extra | OPTIONAL, name, "fields"
        )
        _require(
            row["between"] in allowed,
            name,
            f"between {row['between']!r} for {row['category']}",
        )
        _require(
            data["stage"] in stages,
            name,
            f"{row['category']} is not allowed at stage {data['stage']}",
        )
        _require(
            isinstance(row["cells"], list)
            and all(isinstance(s, str) for s in row["cells"]),
            name,
            "cells",
        )
        # A row with no cells names the reproducer that shows its difference instead.
        _require(bool(row["cells"]) or "reproducer" in row, name, "cells is empty")
        if "reproducer" in row:
            _require(_in_tree(row["reproducer"]), name, "reproducer is not in the tree")
        _match(row, name)
        _require(
            isinstance(row["approved"], dict)
            and set(row["approved"]) == {"by", "record"}
            and row["approved"]["by"] in ("lead", "owner"),
            name,
            "approved",
        )
        if row["category"] == "MASKED":
            _require(
                isinstance(row["masked"], list)
                and row["masked"]
                and set(row["masked"]) <= {*BUNDLE_FRAMES, VERSION, CAPABILITIES},
                name,
                "masked names bundle frames",
            )
        if "opened" in extra:
            _require(isinstance(row["opened"], date), name, "opened is a date")
        _require(name not in seen, name, "duplicate id")
        seen.add(name)
    for row in quarantine:
        name = str(row.get("id"))
        _require(
            bool(re.fullmatch(r"QT-[0-9]{4}", name))
            and set(row) == QUARANTINE_KEYS
            and name not in seen,
            name,
            "quarantine row",
        )
        _require(
            bool(row["cells"])
            and all(isinstance(s, str) for s in row["cells"])
            and isinstance(row["opened"], date),
            name,
            "quarantine cells or opened",
        )
        _match(row, name)
        seen.add(name)
    _require(
        [r["id"] for r in rows] == sorted(r["id"] for r in rows),
        str(path),
        "rows sorted by id",
    )
    return data


@lru_cache(maxsize=4)
def _matches(
    ids: tuple[str, ...], rows: tuple[tuple[str, ...], ...]
) -> tuple[tuple[str, ...], ...]:
    """Reuse only the selector hits for these ordered cells and selectors.

    Keep the index local to a miss. Even a glob over every route and variant
    often has a long literal prefix in its input segment.
    """
    if not any(rows):
        return ((),) * len(rows)
    exact: dict[str, list[int]] = {}
    prefixes = {}
    for row in rows:
        for selector in row:
            if GLOB.search(selector):
                pattern = split_selector(selector)[2]
                prefixes[selector] = GLOB.split(pattern, maxsplit=1)[0]
            else:
                exact[selector] = []
    inputs: list[tuple[str, int]] = []
    for pos, ident in enumerate(ids):
        if ident in exact:
            exact[ident].append(pos)
        if prefixes:
            inputs.append((split_cell(ident)[2], pos))
    inputs.sort()

    def hits(row: tuple[str, ...]) -> tuple[str, ...]:
        # A selector union retains the order and multiplicity of the input list.
        positions: set[int] = set()
        for selector in row:
            if selector in exact:
                positions.update(exact[selector])
                continue
            prefix = prefixes[selector]
            for index in range(bisect_left(inputs, (prefix, -1)), len(inputs)):
                value, pos = inputs[index]
                if not value.startswith(prefix):
                    break
                if pos not in positions and selector_matches(selector, ids[pos]):
                    positions.add(pos)
        return tuple(ids[pos] for pos in sorted(positions))

    return tuple(hits(row) for row in rows)


def matched(row: dict, ids: list[str]) -> list[str]:
    """The cells a single row holds, in input order."""
    return list(_matches(tuple(ids), (tuple(row["cells"]),))[0])


def _row_matches(
    rows: list[dict], ids: list[str]
) -> Iterator[tuple[dict, tuple[str, ...]]]:
    selectors = tuple(tuple(row["cells"]) for row in rows)
    return zip(rows, _matches(tuple(ids), selectors), strict=True)


def stale(register: dict, ids: list[str]) -> list[str]:
    """Rule 3: each row whose match set on the whole pack is not the pinned one."""

    found = []
    rows = [*register.get("row", []), *register.get("quarantine", [])]
    for row, hits in _row_matches(rows, ids):
        if len(hits) != row["match"]["count"] or (
            hits and ids_digest(hits) != row["match"]["ids_sha256"]
        ):
            found.append(
                f"{row['id']}: stale, matches {len(hits)} cells {ids_digest(hits)[:12]}, pinned {row['match']['count']}"
            )
    return found


def judge(
    register: dict,
    between: str,
    all_ids: list[str],
    findings: dict[str, list[dict]],
    records: dict[str, dict] | None = None,
) -> dict:
    """The verdict of one comparison over the cells that ran (``findings[ident]``, empty when equal).

    Failures: stale rows (on ``all_ids``), unregistered differences, unused rows, rows without an
    entry in ``SHOWS`` and, by the cells' ``records``, each cell that ends in a ``crash`` and each
    cell of a row's ``misfits`` outside quarantine. A masked difference
    passes only under a MASKED row that names each masked field.
    """

    failures = stale(register, all_ids)
    ran = sorted(findings, key=utf8)
    rows = [
        r
        for r in register.get("row", [])
        if r["between"] == between
        and not any(f.startswith(r["id"] + ":") for f in failures)
    ]
    quarantined = set(holders(register.get("quarantine", []), ran))
    covers = {row["id"]: set(hits) for row, hits in _row_matches(rows, ran)}
    counts = {
        "cells": len(ran),
        "equal": 0,
        "registered": 0,
        "unregistered": 0,
        "masked": 0,
        "quarantined": len(quarantined),
    }
    records = records or {}
    odd: dict[str, list[str]] = {}
    for ident in ran:
        for name in records.get(ident, {}).get("misfits", ()):
            if ident not in quarantined:
                odd.setdefault(name, []).append(ident)
    by_family: dict[str, dict[str, int]] = {}
    unregistered = []
    for ident in ran:
        found = findings[ident]
        fam = by_family.setdefault(
            family(ident), {"cells": 0, "equal": 0, "registered": 0, "unregistered": 0}
        )
        fam["cells"] += 1
        if ident in quarantined:
            continue
        if not found:
            counts["equal"] += 1
            fam["equal"] += 1
            continue
        only_masked = all(f["class"] == "masked" for f in found)
        fields = {name for f in found for name in f.get("fields", ())}
        covering = [
            r
            for r in rows
            if ident in covers[r["id"]]
            and (r["category"] == "MASKED") == only_masked
            and (not only_masked or fields <= set(r["masked"]))
        ]
        if covering:
            counts["registered"] += 1
            counts["masked"] += only_masked
            fam["registered"] += 1
        else:
            counts["unregistered"] += 1
            fam["unregistered"] += 1
            unregistered.append(f"{ident}: {'; '.join(f['summary'] for f in found)}")
    failures += [f"unregistered {line}" for line in unregistered]
    failures += [
        f"crash {ident}: {crash}"
        for ident in ran
        if ident not in quarantined and (crash := records.get(ident, {}).get("crash"))
    ]
    for row in rows:
        for ident in sorted(covers[row["id"]] - quarantined, key=utf8):
            found = findings[ident]
            if not found or (row["category"] == "MASKED") != all(
                f["class"] == "masked" for f in found
            ):
                failures.append(
                    f"{row['id']}: unused, {ident} does not differ as the row says"
                )
                break
        if row["cells"] and row["id"] not in SHOWS:
            failures.append(f"{row['id']}: no entry in SHOWS says what its cells show")
        failures += [
            f"{row['id']}: {ident} "
            + (
                "does not show what the row names"
                if ident in covers[row["id"]]
                else "shows what the row names, and the row does not hold it"
            )
            + f": {records[ident]['shows']}"
            for ident in odd.get(row["id"], ())
        ]
    return {
        "between": between,
        "counts": counts,
        "by_family": dict(sorted(by_family.items())),
        "lag_rows": sum(r["category"] == "R-LAG" for r in register.get("row", [])),
        "families_over_share": sorted(
            f for f, c in by_family.items() if c["registered"] > SHARE * c["cells"]
        ),
        "failures": failures,
    }
