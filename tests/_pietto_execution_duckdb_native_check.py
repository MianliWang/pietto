"""The checker of the Phase79 DuckDB native qualification (preregistration
v7, section 6). `check(report, expected)` returns ACCEPTED, DEGRADED (law 7
only), VOID (a fixture size miss, or an L6 setup above its bound: that
sub-cell only) or the first law that refused; `self_test(expected)` accepts
the honest literal report of every unit and refuses each fabricated shape.
Rows compare as bags, as sequences of tie classes under `order by`, as
sub-multisets of the boundary class at a `limit`, and as sub-multisets of
the whole result where a statement fails after whole batches; a value of a
class that holds both zeros may show either. Standard library only: it
reads saved facts and judges them."""

from __future__ import annotations

import copy
import json
import re
from collections import Counter
import sys
from pathlib import Path
from typing import Any

MISSING = object()
PARTIAL = ("raised", "second_enter")
LAWS = {
    "raised": 3,
    "O": 3,
    "compile": 3,
    "blockers": 3,
    "schema": 4,
    "batch_schemas": 4,
    "capture_c2": 4,
    "bytes": 3,
}
SITE = "/s06/probe/lib/python3.13/site-packages"


def _law(key: str) -> int:
    return 4 if key.startswith("rows") else LAWS.get(key, 5)


def _text(value: Any) -> str:
    return json.dumps(value, sort_keys=True)


def _same(a: Any, b: Any) -> bool:
    """Literal equality that keeps JSON types apart (1, 1.0 and true differ)."""
    return _text(a) == _text(b)


def _under(path: Any, root: Any) -> bool:
    return (
        isinstance(path, str) and isinstance(root, str) and path.startswith(root + "/")
    )


def _number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _interrupted(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    opened, ended = arg
    sent = len(got) - len(opened) - len(ended) if isinstance(got, list) else 0
    return sent >= 1 and _same(got, opened + [["interrupt"]] * sent + ended)


def _settings(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    if not isinstance(got, list) or not all(
        isinstance(row, list) and len(row) == 2 for row in got
    ):
        return False
    seen = {name: value for name, value in got}
    return all(name in seen and _same(seen[name], value) for name, value in arg)


def _same_k(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    points = ("prelock", "register", "unregister")
    if not isinstance(got, dict) or sorted(got) != sorted(points):
        return False
    first = got["prelock"]
    return (
        isinstance(first, list)
        and len(first) == 3
        and all(isinstance(rows, list) and rows for rows in first)
        and all(_same(got[point], first) for point in points)
    )


def _disjoint(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    try:
        capture, caller = got["capture"], got["caller"]
        return (
            bool(capture)
            and bool(caller)
            and all(
                end <= low or high <= start
                for start, end in capture
                for low, high in caller
            )
        )
    except (KeyError, TypeError, ValueError):
        return False


def _c02a(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    """Section 4d: `path` starts with `argv1`; `pietto` from the tree's src in
    U0 and U1, from the unit's prefix and no source tree in U2 and U3."""
    if not isinstance(got, dict):
        return False
    argv1, path, pietto = got.get("argv1"), got.get("path"), got.get("pietto")
    tree, lane, prefix = got.get("tree"), got.get("lane"), got.get("prefix")
    if not (isinstance(argv1, list) and isinstance(path, list)):
        return False
    if path[: len(argv1)] != argv1:
        return False
    src = f"{tree}/src"
    wanted = {"U0": [src], "U1": [src, identity.get("unit_root")]}.get(unit, [])
    if argv1 != wanted:
        return False
    if unit in ("U0", "U1"):
        return pietto == f"{src}/pietto/__init__.py"
    return (
        prefix == identity.get("python", {}).get("prefix")
        and _under(pietto, prefix)
        and not _under(pietto, tree)
        and not _under(pietto, lane)
    )


def _excludes(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    return isinstance(got, list) and arg not in got


def _range(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    return _number(got) and arg[0] <= got < arg[1]


def _interval(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    return _number(got) and arg[0] < got <= arg[1]


def _differs(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    return (
        isinstance(got, list)
        and len(got) == 2
        and all(isinstance(ns, str) and ns for ns in got)
        and got[0] != got[1]
    )


def _bag(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    return isinstance(got, list) and sorted(map(_text, got)) == sorted(map(_text, arg))


def _fits(got: Any, want: Any) -> bool:
    """One row: each value literally equal, or one of a `$any` value's."""
    return (
        isinstance(got, list)
        and len(got) == len(want)
        and all(
            any(_same(g, m) for m in w["$any"])
            if isinstance(w, dict) and "$any" in w
            else _same(g, w)
            for g, w in zip(got, want, strict=True)
        )
    )


def _inject(got: Any, want: list) -> bool:
    """Whether each row of `got` matches its own row of `want`: `got` is a
    sub-multiset of `want`."""
    if not isinstance(got, list) or len(got) > len(want):
        return False
    used = [False] * len(want)

    def place(i: int) -> bool:
        if i == len(got):
            return True
        for j, row in enumerate(want):
            if not used[j] and _fits(got[i], row):
                used[j] = True
                if place(i + 1):
                    return True
                used[j] = False
        return False

    return place(0)


def _sub_bag(got: list, want: list) -> bool:
    """`got` is a sub-multiset of `want`, by literal values or by `$any`."""
    if any(isinstance(v, dict) for row in want for v in row):
        return _inject(got, want)
    return not Counter(map(_text, got)) - Counter(map(_text, want))


def _sub(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    """`count` delivered rows, or from its first to its second, each a row
    of the whole result at most once."""
    count = arg["count"]
    low, high = count if isinstance(count, list) else (count, count)
    return (
        isinstance(got, list)
        and low <= len(got) <= high
        and all(isinstance(row, list) for row in got)
        and _sub_bag(got, arg["rows"])
    )


def _outcome(arg: Any, got: Any, facts: Any) -> bool:
    """O with its batches from the first to the second of `batches`; with
    `most`, also one row count in `batch_sizes` for each batch, each from 1
    to `most`, together the delivered rows (section 4n)."""
    low, high = arg["batches"]
    if not (
        isinstance(got, list)
        and len(got) == 8
        and _same(got[:7], arg["fixed"])
        and _number(got[7])
        and isinstance(got[7], int)
        and low <= got[7] <= high
    ):
        return False
    if "most" not in arg:
        return True
    sizes = facts.get("batch_sizes") if isinstance(facts, dict) else None
    rows = facts.get("rows") if isinstance(facts, dict) else None
    return (
        isinstance(sizes, list)
        and isinstance(rows, list)
        and len(sizes) == got[7]
        and all(_number(s) and isinstance(s, int) for s in sizes)
        and all(1 <= s <= arg["most"] for s in sizes)
        and sum(sizes) == len(rows)
    )


def _bag_any(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    return isinstance(got, list) and len(got) == len(arg) and _inject(got, arg)


def _ordered(arg: Any, got: Any, unit: str, identity: dict) -> bool:
    """The tie classes in order, each a bag; at a limit, the rows before the
    boundary class are its whole predecessors and the rest a sub-multiset of
    it; exactly min(limit, rows) rows."""
    classes, limit = arg["classes"], arg["limit"]
    total = sum(len(rows) for rows in classes)
    wanted = total if limit is None else min(limit, total)
    if not isinstance(got, list) or len(got) != wanted:
        return False
    at = 0
    for rows in classes:
        take = min(len(rows), wanted - at)
        if take and not _inject(got[at : at + take], rows):
            return False
        at += take
    return True


MATCHERS = {
    "$bag": _bag,
    "$bag_any": _bag_any,
    "$sub": _sub,
    "$ordered": _ordered,
    "$interrupted": _interrupted,
    "$settings": _settings,
    "$same": _same_k,
    "$disjoint": _disjoint,
    "$c02a": _c02a,
    "$excludes": _excludes,
    "$range": _range,
    "$interval": _interval,
    "$differs": _differs,
}


def _matcher(want: Any) -> tuple[str, Any] | None:
    if isinstance(want, dict) and len(want) == 1:
        ((name, arg),) = want.items()
        if name.startswith("$"):
            return name, arg
    return None


def _matches(
    key: str, want: Any, got: Any, unit: str, identity: dict, facts: Any = None
) -> bool:
    """`got`, the value of `key` in a record's `facts`, against `want`."""
    matcher = _matcher(want)
    if matcher is not None and matcher[0] == "$outcome":
        return _outcome(matcher[1], got, facts)
    if matcher is not None:
        return MATCHERS[matcher[0]](matcher[1], got, unit, identity)
    if key in PARTIAL and isinstance(want, dict):
        return isinstance(got, dict) and all(
            name in got and _same(got[name], value) for name, value in want.items()
        )
    return _same(got, want)


def _later(spec: dict, got: dict) -> bool:
    """A statement that fails while a batch is read (section 4o): the raised
    fact, O but its batches, at least `first` batches of exactly
    `batch_rows` rows, each a row of the whole result at most once, and
    the schema of each batch."""
    o, rows = got.get("O"), got.get("rows")
    if not (isinstance(o, list) and len(o) == 8 and isinstance(rows, list)):
        return False
    batches = o[7]
    return (
        _matches("raised", spec["raised"], got.get("raised"), "", {})
        and _same(o[:7], spec["O"][:7])
        and _number(batches)
        and isinstance(batches, int)
        and batches >= spec["first"]
        and len(rows) == spec["batch_rows"] * batches
        and all(isinstance(row, list) for row in rows)
        and _sub_bag(rows, spec["rows"])
        and _same(got.get("schema"), spec["schema"])
        and _same(got.get("batch_schemas"), [spec["schema"]] if batches else [])
    )


def _holds(want: dict, got: dict, unit: str, identity: dict) -> bool:
    """Every judged field of one admitted outcome."""
    if "later" in want:
        return _later(want["later"], got)
    return all(
        key in got and _matches(key, value, got[key], unit, identity, got)
        for key, value in want.items()
    )


def declared(expected: dict, unit: str) -> list[tuple[str, str]]:
    """Law 1's (cell, sub-case) list: in U0 one skip line for each cell not
    marked U0 (law 6)."""
    cells = expected["cells"]
    if unit == "U0":
        return [
            (cell, sub)
            for cell in cells
            for sub in (
                cells[cell] if cell in expected["u0_cells"] else [expected["skip"]]
            )
        ]
    return [(cell, sub) for cell in cells for sub in cells[cell]]


def identity_problem(identity: Any, expected: dict, unit: str) -> str | None:
    """Law 2 (section 7): the requirements a unit's identity record meets."""
    if not isinstance(identity, dict):
        return "no identity record"
    want = expected["identity"]
    python = identity.get("python") or {}
    if python.get("version") != want["python"][unit]:
        return "interpreter version"
    if python.get("platform") != want["platform"]:
        return "interpreter platform"
    glibc = re.fullmatch(r"glibc (\d+)\.(\d+)", str(python.get("glibc")))
    if not glibc or [int(glibc[1]), int(glibc[2])] < want["glibc_min"]:
        return "glibc"
    if python.get("isolated") != 1 or python.get("dont_write_bytecode") != 1:
        return "interpreter flags"
    if (identity.get("env") or {}).get("PYTHONDONTWRITEBYTECODE") != "1":
        return "PYTHONDONTWRITEBYTECODE"
    if identity.get("spec_sha256") != expected["spec_sha256"]:
        return "spec digest"
    pietto = identity.get("pietto") or {}
    tree, lane, prefix = pietto.get("tree"), pietto.get("lane"), python.get("prefix")
    root = identity.get("unit_root")
    if unit in ("U0", "U1"):
        if pietto.get("file") != f"{tree}/src/pietto/__init__.py" or tree != lane:
            return "pietto is not the tree's"
    elif (
        not _under(pietto.get("file"), prefix)
        or _under(pietto.get("file"), tree)
        or _under(pietto.get("file"), lane)
        or not pietto.get("record_hashed")
        or pietto.get("record_bad") != []
        or root != prefix
    ):
        return "pietto is not the installed wheel"
    if unit == "U0":
        if identity.get("duckdb") is not None or identity.get("pyarrow") is not None:
            return "U0 has duckdb or pyarrow"
        return None
    for name in ("duckdb", "pyarrow"):
        dist = identity.get(name)
        if not isinstance(dist, dict):
            return f"no {name}"
        expected_dist = want[name]
        tags = (
            expected_dist["tags"] if name == "duckdb" else expected_dist["tags"][unit]
        )
        if dist.get("version") != expected_dist["version"] or dist.get("tags") != tags:
            return f"{name} version or tags"
        if not dist.get("record_hashed") or dist.get("record_bad") != []:
            return f"{name} RECORD"
        files = dist.get("files") or {}
        if not files or not all(_under(path, root) for path in files.values()):
            return f"{name} module outside the unit's prefix"
        if sorted(dist.get("in_record") or {}) != sorted(files) or not all(
            (dist.get("in_record") or {}).values()
        ):
            return f"{name} module not in its RECORD"
    duckdb, pyarrow = identity["duckdb"], identity["pyarrow"]
    if sorted(duckdb["files"]) != ["_duckdb", "duckdb"] or list(pyarrow["files"]) != [
        "pyarrow.lib"
    ]:
        return "module files"
    if duckdb.get("record_hashed") != want["duckdb"]["record_hashed"]:
        return "duckdb RECORD count"
    if duckdb.get("pragma_version") != want["duckdb"]["pragma_version"]:
        return "duckdb pragma_version"
    if duckdb.get("platform") != want["duckdb"]["platform"]:
        return "duckdb platform"
    return None


def _verdict(unit: Any, verdict: str, **more: Any) -> dict[str, Any]:
    return {"unit": unit, "verdict": verdict, **more}


def _refused(unit: Any, law: int, where: str) -> dict[str, Any]:
    return _verdict(unit, "REFUSED", law=law, where=where)


def check(report: Any, expected: dict) -> dict[str, Any]:
    """One unit's verdict over its saved facts (section 6, laws 1 to 8; law 8,
    no retry or fallback, holds because law 1 admits one record each)."""
    unit: Any = report.get("unit") if isinstance(report, dict) else None
    if unit not in expected["units"]:
        return _refused(unit, 1, "unit")
    identity: Any = report.get("identity")
    problem = identity_problem(identity, expected, unit)
    if problem is not None:
        return _refused(unit, 2, problem)
    skip = expected["skip"]
    wanted = declared(expected, unit)
    facts: dict[tuple[str, str], Any] = {}
    for record in report.get("records") or []:
        if not isinstance(record, dict):
            return _refused(unit, 1, "record")
        key: Any = (record.get("cell"), record.get("sub"))
        if record.get("unit") == unit and key[1] == skip and key not in wanted:
            return _refused(unit, 6, f"{key[0]} skipped")
        if record.get("unit") != unit or key not in wanted or key in facts:
            return _refused(unit, 1, f"{record.get('unit')} {key[0]} {key[1]}")
        facts[key] = record.get("facts")
    if len(facts) != len(wanted):
        missing = next(key for key in wanted if key not in facts)
        return _refused(unit, 1, f"{missing[0]} {missing[1]} missing")
    c12 = [facts[key] for key in wanted if key[0] == "C12"]
    unobserved = [
        f for f in c12 if isinstance(f, dict) and f.get("namespace") == "NOT_OBSERVED"
    ]
    if unobserved and len(unobserved) != len(c12):
        return _refused(unit, 7, "C12 observed in part")
    voids = []
    for cell, sub in wanted:
        got = facts[(cell, sub)]
        where = f"{cell} {sub}"
        if not isinstance(got, dict):
            return _refused(unit, 1, where)
        if sub == skip:
            if sorted(got) != ["skip"]:
                return _refused(unit, 6, where)
            continue
        if "skip" in got:
            return _refused(unit, 6, f"{where}: a skip is not a pass")
        if cell == "C12" and unobserved:
            continue
        if "fixture_miss" in got:
            voids.append(f"{where}: fixture size")
            continue
        want = expected["cells"][cell][sub]
        if "either" in want:
            if not any(
                _holds(alternative, got, unit, identity)
                for alternative in want["either"]
            ):
                return _refused(unit, 3, f"{where}: neither outcome")
            continue
        if "later" in want:
            if not _later(want["later"], got):
                return _refused(unit, 3, f"{where}: not a later failure")
            continue
        if "setup" in want:
            setup = got.get("setup")
            if not _number(setup) or setup > want["setup"]["$void_above"]:
                voids.append(f"{where}: setup {setup}")
                continue
        for key, value in want.items():
            if key == "setup":
                continue
            found = got.get(key, MISSING)
            if found is MISSING:
                return _refused(unit, _law(key), f"{where}: no {key}")
            if not _matches(key, value, found, unit, identity, got):
                return _refused(unit, _law(key), f"{where}: {key}")
    if voids:
        return _verdict(unit, "VOID", void=voids)
    if unobserved:
        return _verdict(unit, "DEGRADED", law=7)
    return _verdict(unit, "ACCEPTED")


# The self-test: honest literal reports and fabricated shapes.


def honest_identity(expected: dict, unit: str) -> dict[str, Any]:
    want = expected["identity"]
    lane = "/s06/lane"
    tree = lane if unit in ("U0", "U1") else "/s06/integration"
    prefix = f"/s06/venv-{unit}"
    root = {"U0": prefix, "U1": SITE}.get(unit, prefix)
    identity: dict[str, Any] = {
        "python": {
            "version": want["python"][unit],
            "platform": want["platform"],
            "glibc": "glibc 2.39",
            "isolated": 1,
            "dont_write_bytecode": 1,
            "prefix": prefix,
        },
        "env": {"PYTHONDONTWRITEBYTECODE": "1"},
        "spec_sha256": expected["spec_sha256"],
        "unit_root": root,
        "pietto": {
            "tree": tree,
            "lane": lane,
            "file": f"{tree}/src/pietto/__init__.py"
            if unit in ("U0", "U1")
            else f"{prefix}/lib/site-packages/pietto/__init__.py",
            "record_hashed": None if unit in ("U0", "U1") else 120,
            "record_bad": None if unit in ("U0", "U1") else [],
        },
        "duckdb": None,
        "pyarrow": None,
    }
    if unit != "U0":
        identity["duckdb"] = {
            "version": want["duckdb"]["version"],
            "tags": want["duckdb"]["tags"],
            "record_hashed": want["duckdb"]["record_hashed"],
            "record_bad": [],
            "files": {
                "duckdb": f"{root}/duckdb/__init__.py",
                "_duckdb": f"{root}/_duckdb.abi3.so",
            },
            "in_record": {"duckdb": True, "_duckdb": True},
            "pragma_version": want["duckdb"]["pragma_version"],
            "platform": want["duckdb"]["platform"],
        }
        identity["pyarrow"] = {
            "version": want["pyarrow"]["version"],
            "tags": want["pyarrow"]["tags"][unit],
            "record_hashed": 753,
            "record_bad": [],
            "files": {
                "pyarrow.lib": f"{root}/pyarrow/lib.cpython-313-x86_64-linux-gnu.so"
            },
            "in_record": {"pyarrow.lib": True},
        }
    return identity


def _satisfying(key: str, want: Any, unit: str, identity: dict) -> Any:
    matcher = _matcher(want)
    if matcher is None:
        return copy.deepcopy(want)
    name, arg = matcher
    k = [
        [["system", "main", "abs", "scalar", "[BIGINT]", "BIGINT"]],
        [["threads"]],
        [["system", "main", "BIGINT"]],
    ]
    pietto = identity["pietto"]
    tree = pietto["tree"]
    src = f"{tree}/src"
    argv1 = {"U0": [src], "U1": [src, identity["unit_root"]]}.get(unit, [])

    def resolved(rows: list) -> list:
        return [
            [v["$any"][0] if isinstance(v, dict) and "$any" in v else v for v in row]
            for row in rows
        ]

    def ordered() -> list:
        rows = [row for rows in arg["classes"] for row in rows]
        return resolved(rows if arg["limit"] is None else rows[: arg["limit"]])

    return {
        "$bag": lambda: copy.deepcopy(arg),
        "$bag_any": lambda: resolved(arg),
        "$sub": lambda: resolved(
            arg["rows"][
                : arg["count"][0] if isinstance(arg["count"], list) else arg["count"]
            ]
        ),
        "$outcome": lambda: [*copy.deepcopy(arg["fixed"]), arg["batches"][0]],
        "$ordered": ordered,
        "$interrupted": lambda: arg[0] + [["interrupt"]] + arg[1],
        "$settings": lambda: [["threads", "1"], *copy.deepcopy(arg)],
        "$same": lambda: {
            "prelock": k,
            "register": copy.deepcopy(k),
            "unregister": copy.deepcopy(k),
        },
        "$disjoint": lambda: {"capture": [[1000, 1016]], "caller": [[0, 32]]},
        "$c02a": lambda: {
            "argv1": argv1,
            "path": [*argv1, "/s06/python313.zip"],
            "pietto": pietto["file"],
            "tree": tree,
            "lane": pietto["lane"],
            "prefix": identity["python"]["prefix"],
        },
        "$excludes": lambda: ["postgres_rows", "postgres_adbc", "mysql_rows"],
        "$range": lambda: arg[0] + 0.1,
        "$interval": lambda: arg[1],
        "$void_above": lambda: arg / 10,
        "$differs": lambda: ["net:[4026532001]", "net:[4026531840]"],
    }[name]()


def honest(
    expected: dict, unit: str, observed: bool = True, alternative: int = 0
) -> dict[str, Any]:
    """The literal report a passing unit writes, with the given outcome of
    each sub-case that admits two."""
    identity = honest_identity(expected, unit)
    records = []
    for cell, sub in declared(expected, unit):
        if sub == expected["skip"]:
            facts: dict[str, Any] = {"skip": "U0 has neither duckdb nor pyarrow"}
        elif cell == "C12" and not observed:
            facts = {"namespace": "NOT_OBSERVED", "reason": "unshare refused"}
        else:
            want = expected["cells"][cell][sub]
            if "either" in want:
                want = want["either"][alternative]
            if "later" in want:
                facts = _later_facts(want["later"])
            else:
                facts = {
                    key: _satisfying(key, value, unit, identity)
                    for key, value in want.items()
                }
                outcome = _matcher(want.get("O"))
                if outcome is not None and "most" in outcome[1]:
                    facts["batch_sizes"] = _sizes(facts, outcome[1]["most"])
        records.append({"unit": unit, "cell": cell, "sub": sub, "facts": facts})
    return {"unit": unit, "identity": identity, "records": records}


def _sizes(facts: dict, most: int) -> list[int]:
    """The honest row count of each batch: `most` each, the last the rest."""
    count = len(facts["rows"])
    sizes = [min(most, count - at) for at in range(0, count, most)]
    assert len(sizes) == facts["O"][7], (sizes, facts["O"])
    return sizes


def _later_facts(spec: dict) -> dict[str, Any]:
    """The honest facts of a later failure: one batch more than `first`."""
    batches = spec["first"] + 1
    o = copy.deepcopy(spec["O"])
    o[7] = batches
    return {
        "raised": copy.deepcopy(spec["raised"]),
        "O": o,
        "rows": copy.deepcopy(spec["rows"][: spec["batch_rows"] * batches]),
        "schema": copy.deepcopy(spec["schema"]),
        "batch_schemas": [copy.deepcopy(spec["schema"])],
    }


def _facts(report: dict, cell: str, sub: str) -> dict:
    return next(
        r["facts"] for r in report["records"] if (r["cell"], r["sub"]) == (cell, sub)
    )


def _set(cell: str, sub: str, key: str, value: Any) -> Any:
    def change(report: dict) -> None:
        _facts(report, cell, sub)[key] = value

    return change


def _edit(cell: str, sub: str, key: str, edit: Any) -> Any:
    def change(report: dict) -> None:
        facts = _facts(report, cell, sub)
        facts[key] = edit(copy.deepcopy(facts[key]))

    return change


def _rows(cell: str, sub: str, key: str, edit: Any) -> Any:
    """`_edit` of a JOIN cell's rows that keeps its batches honest: 256 rows
    each, the last the rest, as many as O states."""

    def change(report: dict) -> None:
        facts = _facts(report, cell, sub)
        facts[key] = edit(copy.deepcopy(facts[key]))
        count = len(facts[key])
        facts["batch_sizes"] = [min(256, count - at) for at in range(0, count, 256)]
        facts["O"] = [*facts["O"][:7], len(facts["batch_sizes"])]

    return change


def _replaced(values: list, index: int, value: Any) -> list:
    values[index] = value
    return values


def _raised(**fields: Any) -> Any:
    return lambda raised: {**raised, **fields}


def _id(report: dict, *path: str, value: Any) -> None:
    target = report["identity"]
    for name in path[:-1]:
        target = target[name]
    target[path[-1]] = value


def _drop(cell: str, sub: str) -> Any:
    def change(report: dict) -> None:
        report["records"] = [
            r for r in report["records"] if (r["cell"], r["sub"]) != (cell, sub)
        ]

    return change


def _note(hexed: str) -> Any:
    return ["Text", hexed]


NUL_B = "a\0b".encode().hex()


def _nul(rows: list, replacement: Any) -> list:
    return [[row[0], replacement] if row[1] == _note(NUL_B) else row for row in rows]


def _shapes() -> list[tuple[str, str, Any, Any]]:
    """(name, unit, change, the verdict it must get: a law number, "VOID" or
    "DEGRADED"). Section 6's list, and C10 (ii)'s detail."""
    empty_c08 = "== -1 forward"
    full_c08 = "== -9223372036854775808 forward"
    zero = ["Float", "0000000000000000"]
    shapes: list[tuple[str, str, Any, Any]] = [
        ("an omitted sub-case", "U1", _drop("C07", "P"), 1),
        (
            "an omitted cell",
            "U1",
            lambda r: r.update(records=[x for x in r["records"] if x["cell"] != "C16"]),
            1,
        ),
        (
            "a doubled record",
            "U1",
            lambda r: r["records"].append(copy.deepcopy(r["records"][0])),
            1,
        ),
        (
            "a foreign cell",
            "U1",
            lambda r: r["records"].append(
                {"unit": "U1", "cell": "C99", "sub": "", "facts": {}}
            ),
            1,
        ),
        (
            "a foreign sub-case",
            "U1",
            lambda r: r["records"].append(
                {"unit": "U1", "cell": "C07", "sub": "Q!=", "facts": {}}
            ),
            1,
        ),
        ("a relabeled unit", "U1", lambda r: r["records"][3].update(unit="U2"), 1),
        (
            "a relabeled sub-case",
            "U1",
            lambda r: next(x for x in r["records"] if x["cell"] == "C07").update(
                sub="Q=="
            ),
            1,
        ),
        (
            "another code",
            "U1",
            _edit("C04", "", "raised", _raised(code="PIE-R2006")),
            3,
        ),
        (
            "another detail",
            "U1",
            _edit("C04", "", "raised", _raised(detail="session_setting_mismatch")),
            3,
        ),
        (
            "another phase",
            "U1",
            _edit("C11", "L9a", "raised", _raised(phase="query")),
            3,
        ),
        (
            "a phase on a cancellation",
            "U1",
            _edit("C11", "L4", "raised", _raised(phase="query")),
            3,
        ),
        (
            # v7: the deadline is seen before the reader's end (D79.27).
            "COMMIT_ACK in L7",
            "U1",
            _edit("C11", "L7", "O", lambda o: _replaced(o, 1, "COMMIT_ACK")),
            3,
        ),
        (
            "UNKNOWN in L8",
            "U1",
            _edit("C11", "L8", "O", lambda o: _replaced(o, 1, "UNKNOWN")),
            3,
        ),
        (
            "COMMIT_ACK in L5",
            "U1",
            _edit("C11", "L5", "O", lambda o: _replaced(o, 1, "COMMIT_ACK")),
            3,
        ),
        (
            "COMMIT_ACK in L6",
            "U1",
            _edit("C11", "L6", "O", lambda o: _replaced(o, 1, "COMMIT_ACK")),
            3,
        ),
        (
            "a None detail in L7",
            "U1",
            _edit("C11", "L7", "raised", _raised(detail=None)),
            3,
        ),
        (
            "another cause in L7",
            "U1",
            _edit("C11", "L7", "raised", _raised(cause="InterruptException")),
            3,
        ),
        (
            "a detail in C10 (ii)",
            "U1",
            _edit("C10", "ii", "raised", _raised(detail="result_value_mismatch")),
            3,
        ),
        (
            "another cause in C10 (ii)",
            "U1",
            _edit("C10", "ii", "raised", _raised(cause="InterruptException")),
            3,
        ),
        (
            "a sqlstate",
            "U1",
            _edit("C11", "L11a", "raised", _raised(sqlstate="22003")),
            3,
        ),
        (
            "C01 as PIE-R2001",
            "U1",
            _edit("C01", "", "raised", _raised(code="PIE-R2001")),
            3,
        ),
        (
            "C01 as PIE-R2001 in U0",
            "U0",
            _edit("C01", "", "raised", _raised(code="PIE-R2001")),
            3,
        ),
        (
            "an empty C08 result with batches 1",
            "U1",
            _edit("C08", empty_c08, "O", lambda o: _replaced(o, 7, 1)),
            3,
        ),
        (
            "a non-empty C08 result with batches 0",
            "U1",
            _edit("C08", full_c08, "O", lambda o: _replaced(o, 7, 0)),
            3,
        ),
        (
            "a batch schema for an empty result",
            "U1",
            _edit(
                "C08", empty_c08, "batch_schemas", lambda s: [["id", "int64", False]]
            ),
            4,
        ),
        (
            "-0.0 as 0.0",
            "U1",
            _edit("C07", "Q==", "rows", lambda rows: [[rows[0][0], zero]]),
            4,
        ),
        ("a dropped row", "U1", _edit("C07", "P", "rows", lambda rows: rows[1:]), 4),
        (
            "a doubled row",
            "U1",
            _edit("C07", "P", "rows", lambda rows: rows + rows[:1]),
            4,
        ),
        ("a C13 row once", "U1", _edit("C13", "", "rows", lambda rows: rows[1:]), 4),
        ("permuted labels", "U1", _edit("C07", "P", "schema", lambda s: s[::-1]), 4),
        (
            "an Int as a Float",
            "U1",
            _edit(
                "C07",
                "P",
                "rows",
                lambda rows: [[["Float", "3ff0000000000000"], *rows[0][1:]], *rows[1:]],
            ),
            4,
        ),
        (
            "NULL as an empty Text",
            "U1",
            _edit(
                "C07",
                "P",
                "rows",
                lambda rows: [
                    [r[0], _note("") if r[1] is None else r[1]] for r in rows
                ],
            ),
            4,
        ),
        (
            "a NUL value cut at its first NUL",
            "U1",
            _edit("C14", "a", "rows", lambda rows: _nul(rows, _note("61"))),
            4,
        ),
        (
            "a NUL dropped",
            "U1",
            _edit("C14", "a", "rows", lambda rows: _nul(rows, _note("6162"))),
            4,
        ),
        (
            "a NUL cut in the capture",
            "U1",
            _edit(
                "C14",
                "c",
                "capture_c2",
                lambda c2: [_note("61") if v == _note(NUL_B) else v for v in c2],
            ),
            4,
        ),
        (
            "a NUL refused with PIE-R1002",
            "U1",
            _set(
                "C14",
                "a",
                "raised",
                {
                    "class": "RequestRejected",
                    "code": "PIE-R1002",
                    "detail": "source_value_out_of_range",
                },
            ),
            3,
        ),
        (
            "a C02a pair out of order",
            "U1",
            _edit("C02a", "", "seen", lambda s: [s[1], s[0], *s[2:]]),
            5,
        ),
        ("a C02a pair missing", "U1", _edit("C02a", "", "seen", lambda s: s[:-1]), 5),
        ("a C02a module loaded", "U0", _set("C02a", "", "loaded", ["pyarrow"]), 5),
        (
            "a C02a pietto under the tree in U2",
            "U2",
            _edit(
                "C02a",
                "",
                "paths",
                lambda p: {**p, "pietto": f"{p['tree']}/src/pietto/__init__.py"},
            ),
            5,
        ),
        (
            "a C02a pietto under the tree in U3",
            "U3",
            _edit(
                "C02a",
                "",
                "paths",
                lambda p: {**p, "pietto": f"{p['tree']}/src/pietto/__init__.py"},
            ),
            5,
        ),
        (
            "a C02a path not starting with argv1",
            "U1",
            _edit("C02a", "", "paths", lambda p: {**p, "path": p["path"][1:]}),
            5,
        ),
        ("a C02a exit status", "U1", _set("C02a", "", "rc", 1), 5),
        ("a skip counted as a pass", "U1", _set("C09", "", "skip", "no engine"), 6),
        (
            "a U0 cell skipped",
            "U0",
            lambda r: next(x for x in r["records"] if x["cell"] == "C01").update(
                sub="*", facts={"skip": "x"}
            ),
            6,
        ),
        ("a U0 skip line missing", "U0", _drop("C07", "*"), 1),
        (
            "a U0 skip line per sub-case",
            "U0",
            lambda r: r["records"].append(
                {"unit": "U0", "cell": "C07", "sub": "P", "facts": {"skip": "x"}}
            ),
            1,
        ),
        (
            "a timer that never fired",
            "U1",
            _edit("C11", "L6", "O", lambda o: _replaced(o, 6, False)),
            3,
        ),
        ("an L6 elapsed time below 0.5 s", "U1", _set("C11", "L6", "elapsed", 0.3), 5),
        (
            "an L6 cancel never sent",
            "U1",
            _edit("C11", "L6", "O", lambda o: _replaced(o, 4, False)),
            3,
        ),
        ("an L6 timer still alive", "U1", _set("C11", "L6", "timer_alive", True), 5),
        (
            "an L6 timer interval above the deadline",
            "U1",
            _set("C11", "L6", "timer_interval", 0.75),
            5,
        ),
        (
            "a running cancel with cancel_sent false",
            "U1",
            _edit("C11", "L5", "O", lambda o: _replaced(o, 4, False)),
            3,
        ),
        ("an L5 resend thread alive", "U1", _set("C11", "L5", "resend_alive", True), 5),
        (
            "an L5 call log without an interrupt",
            "U1",
            _set(
                "C11",
                "L5",
                "calls",
                [
                    ["connect", ":memory:"],
                    ["register", "pietto_arrow_0"],
                    ["unregister", "pietto_arrow_0"],
                    ["close"],
                ],
            ),
            5,
        ),
        ("a tripped watchdog", "U1", _set("C11", "L5", "tripped", True), 5),
        (
            "a CALLS with an extra step",
            "U1",
            _edit(
                "C04",
                "",
                "calls",
                lambda c: [c[0], ["unregister", "pietto_arrow_0"], c[1]],
            ),
            5,
        ),
        (
            "a CALLS with a missing step",
            "U1",
            _edit("C10", "i", "calls", lambda c: c[:-1]),
            5,
        ),
        (
            "a session in C06",
            "U1",
            _set("C06", "id:int32", "calls", [["connect", ":memory:"], ["close"]]),
            5,
        ),
        (
            "a recorded hook error",
            "U1",
            _set("C10", "i", "hook_errors", [["register", "CatalogException"]]),
            5,
        ),
        (
            "a fifth extension",
            "U1",
            _edit("C10", "i", "E", lambda e: e + ["httpfs"]),
            5,
        ),
        ("E in another order", "U1", _edit("C10", "i", "E", lambda e: e[::-1]), 5),
        (
            "a K row more at unregister",
            "U1",
            _edit(
                "C10",
                "i",
                "K",
                lambda k: {
                    **k,
                    "unregister": [
                        k["unregister"][0]
                        + [["system", "main", "x", "scalar", "[]", "BIGINT"]],
                        *k["unregister"][1:],
                    ],
                },
            ),
            5,
        ),
        (
            "a K point missing",
            "U1",
            _edit(
                "C10",
                "i",
                "K",
                lambda k: {"prelock": k["prelock"], "register": k["register"]},
            ),
            5,
        ),
        (
            "a read-back row that differs",
            "U1",
            _edit(
                "C10",
                "i",
                "settings",
                lambda s: [
                    ["threads", "2"] if row[0] == "threads" else row for row in s
                ],
            ),
            5,
        ),
        ("a loaded shadow", "U1", _set("C03", "c", "modules", ["_duckdb"]), 5),
        ("a shadow that ran", "U1", _set("C03", "c", "marker", True), 5),
        (
            "duckdb loaded by a refusal",
            "U1",
            _set("C06", "price:NaN", "modules", ["duckdb"]),
            5,
        ),
        (
            "a file in HOME",
            "U1",
            _edit("C12", "ns", "after", lambda a: {**a, "home": [".duckdb"]}),
            5,
        ),
        (
            "a file in TMPDIR",
            "U1",
            _edit("C12", "ns", "after", lambda a: {**a, "tmp": ["x"]}),
            5,
        ),
        (
            "a file in the working directory",
            "U1",
            _edit("C12", "ns", "after", lambda a: {**a, "cwd": ["x"]}),
            5,
        ),
        (
            "a second interface",
            "U1",
            _set("C12", "ns", "interfaces", ["lo", "eth0"]),
            5,
        ),
        (
            "the host network namespace",
            "U1",
            _set("C12", "ns", "netns", ["net:[1]", "net:[1]"]),
            5,
        ),
        (
            "a namespace cell that differs",
            "U1",
            _edit("C12", "C07/Q==", "rows", lambda rows: [[rows[0][0], zero]]),
            4,
        ),
        (
            "a buffer shared with the caller",
            "U1",
            _set("C09", "", "ranges", {"capture": [[0, 16]], "caller": [[8, 40]]}),
            5,
        ),
        (
            "the caller's change in the delivered rows",
            "U1",
            _edit(
                "C09", "", "rows", lambda rows: [[["Int", "9"], rows[0][1]], rows[1]]
            ),
            4,
        ),
        ("one connection reused", "U1", _set("C16", "", "connections", 1), 5),
        (
            "a job store that admits duckdb_arrow",
            "U0",
            _set("C15", "job_store", "routes", ["postgres_rows", "duckdb_arrow"]),
            5,
        ),
        (
            "a workspace created",
            "U0",
            _set("C15", "save", "exists_after", [True, False]),
            5,
        ),
        (
            "another duckdb version",
            "U1",
            lambda r: _id(r, "duckdb", "version", value="1.4.0"),
            2,
        ),
        (
            "another PyArrow version",
            "U2",
            lambda r: _id(r, "pyarrow", "version", value="25.0.0"),
            2,
        ),
        (
            "another PyArrow tag in U3",
            "U3",
            lambda r: _id(
                r, "pyarrow", "tags", value=["cp313-cp313-manylinux_2_28_x86_64"]
            ),
            2,
        ),
        (
            "a duckdb RECORD that does not verify",
            "U1",
            lambda r: _id(r, "duckdb", "record_bad", value=["duckdb/__init__.py"]),
            2,
        ),
        (
            "a module file outside the unit's prefix",
            "U2",
            lambda r: _id(
                r, "duckdb", "files", "_duckdb", value="/s06/other/_duckdb.abi3.so"
            ),
            2,
        ),
        (
            "a module file not in its RECORD",
            "U1",
            lambda r: _id(r, "pyarrow", "in_record", "pyarrow.lib", value=False),
            2,
        ),
        (
            "another engine profile",
            "U3",
            lambda r: _id(
                r, "duckdb", "pragma_version", value=["v2.0.1", "0000000000"]
            ),
            2,
        ),
        (
            "duckdb in U0",
            "U0",
            lambda r: _id(r, "duckdb", value={"version": "2.0.1"}),
            2,
        ),
        (
            "another interpreter in U3",
            "U3",
            lambda r: _id(r, "python", "version", value="3.13.13"),
            2,
        ),
        (
            "an old glibc",
            "U2",
            lambda r: _id(r, "python", "glibc", value="glibc 2.17"),
            2,
        ),
        (
            "bytecode written",
            "U1",
            lambda r: _id(r, "python", "dont_write_bytecode", value=0),
            2,
        ),
        ("another spec", "U1", lambda r: _id(r, "spec_sha256", value="0" * 64), 2),
        (
            "the tree's pietto in U2",
            "U2",
            lambda r: _id(
                r, "pietto", "file", value="/s06/integration/src/pietto/__init__.py"
            ),
            2,
        ),
        (
            "an installed pietto in U1",
            "U1",
            lambda r: _id(
                r,
                "pietto",
                "file",
                value="/s06/venv-U1/lib/site-packages/pietto/__init__.py",
            ),
            2,
        ),
        (
            "C12 observed in part",
            "U1",
            lambda r: next(
                x for x in r["records"] if x["cell"] == "C12" and x["sub"] == "ns"
            ).update(facts={"namespace": "NOT_OBSERVED"}),
            7,
        ),
        (
            "C12 NOT_OBSERVED reported as ACCEPTED",
            "U1",
            lambda r: r.update(honest_unobserved=True),
            "DEGRADED",
        ),
        ("an L6 setup above 0.5 s", "U1", _set("C11", "L6", "setup", 0.7), "VOID"),
        ("an L6 setup not measured", "U1", _set("C11", "L6", "setup", None), "VOID"),
        (
            "a fixture size miss",
            "U1",
            _set("C05", "c", "fixture_miss", {"nbytes": 16777215}),
            "VOID",
        ),
        # v5: the shapes of the eleven checker mutants that v4's self-test
        # let survive (freeze-record entry 2, point 2).
        ("a judged field missing", "U1", lambda r: _facts(r, "C07", "P").pop("O"), 3),
        (
            "O's batches as true",
            "U1",
            _edit("C07", "P", "O", lambda o: _replaced(o, 7, True)),
            3,
        ),
        (
            "an extra directory in C12's listing",
            "U1",
            _edit("C12", "ns", "after", lambda a: {**a, "extra": []}),
            5,
        ),
        (
            "a C02a argv1 without the probe site in U1",
            "U1",
            _edit("C02a", "", "paths", lambda p: {**p, "argv1": p["argv1"][:1]}),
            5,
        ),
        (
            "a C02a pietto inside its tree in U2",
            "U2",
            _edit("C02a", "", "paths", lambda p: {**p, "tree": "/s06"}),
            5,
        ),
        (
            "a C02a pietto inside its lane in U3",
            "U3",
            _edit("C02a", "", "paths", lambda p: {**p, "lane": "/s06"}),
            5,
        ),
        (
            "PYTHONDONTWRITEBYTECODE unset",
            "U1",
            lambda r: _id(r, "env", "PYTHONDONTWRITEBYTECODE", value=None),
            2,
        ),
        (
            "another duckdb RECORD count",
            "U2",
            lambda r: _id(r, "duckdb", "record_hashed", value=67),
            2,
        ),
        (
            "another duckdb platform",
            "U3",
            lambda r: _id(r, "duckdb", "platform", value="linux_arm64"),
            2,
        ),
        (
            "an extra duckdb module file",
            "U1",
            lambda r: (
                _id(r, "duckdb", "files", "adbc_driver_duckdb", value=f"{SITE}/a.py"),
                _id(r, "duckdb", "in_record", "adbc_driver_duckdb", value=True),
            ),
            2,
        ),
        (
            "a U2 root above its prefix",
            "U2",
            lambda r: _id(r, "unit_root", value="/s06"),
            2,
        ),
        (
            "a U0 tree that is not the lane",
            "U0",
            lambda r: _id(r, "pietto", "lane", value="/s06/other"),
            2,
        ),
    ]
    return shapes + _b2_shapes() + _t2_shapes()


def _b2_shapes() -> list[tuple[str, str, Any, Any]]:
    """v6: the shapes of B2's cells (section 6)."""
    one = ["Int", "1"]
    lower = [one, ["Float", "3ff8000000000000"]]
    yet = (
        "project source fields directly, such as select: id, amount; computed"
        " values are not available on DuckDB yet"
    )

    def delivered(report: dict) -> None:
        facts = _facts(report, "C17", "sum over forward")
        o = ["COMPLETE", "COMMIT_ACK", "LOCAL_CLOSED_REMOTE_UNOBSERVED"]
        facts.update(raised=None, O=[*o, False, False, False, False, 1])
        facts["rows"] = [[["Int", str(-(2**63))]]]

    def admitted(report: dict) -> None:
        facts = _facts(report, "C20", "lit nul forward")
        facts.clear()
        facts.update(raised=None, rows=[])

    def moved(blockers: list) -> list:
        return [[*b[:3], {**b[3], "line": b[3]["line"] + 1}, *b[4:]] for b in blockers]

    def memory(settings: list) -> list:
        return [
            ["memory_limit", "256.0 MiB"] if x[0] == "memory_limit" else x
            for x in settings
        ]

    limit = {
        "class": "RequestRejected",
        "code": "PIE-R1002",
        "detail": "capture_limit_exceeded",
    }
    return [
        (
            "ordered classes swapped",
            "U1",
            _edit("C19", "multi forward", "rows", lambda r: r[::-1]),
            4,
        ),
        (
            "a limit boundary row from the next class",
            "U1",
            _edit("C19", "tie boundary forward", "rows", lambda r: [*r[:-1], lower]),
            4,
        ),
        (
            "a limit boundary row doubled",
            "U1",
            _edit("C19", "tie boundary forward", "rows", lambda r: [*r[:-1], r[-2]]),
            4,
        ),
        (
            "NULL last in a descending order",
            "U1",
            _edit("C19", "amount desc forward", "rows", lambda r: r[2:] + r[:2]),
            4,
        ),
        (
            "B after a in Text order",
            "U1",
            _edit(
                "C19",
                "note asc forward",
                "rows",
                lambda r: [r[0], *r[2:5], r[1], *r[5:]],
            ),
            4,
        ),
        (
            "a group missing",
            "U1",
            _edit("C17", "keys forward", "rows", lambda r: r[1:]),
            4,
        ),
        (
            "NULL keys in two groups",
            "U1",
            _edit(
                "C17",
                "text key forward",
                "rows",
                lambda r: (
                    [x for x in r if x[0] is not None]
                    + [[None, one, ["Int", "2"]], [None, one, ["Int", "5"]]]
                ),
            ),
            4,
        ),
        (
            "a and a NUL merged",
            "U1",
            _edit(
                "C17",
                "text key forward",
                "rows",
                lambda r: [x for x in r if x[0] != ["Text", "6100"]],
            ),
            4,
        ),
        (
            "a Float key's zeros in two groups",
            "U1",
            _edit(
                "C17",
                "float key forward",
                "rows",
                lambda r: [
                    *r,
                    [["Float", "8000000000000000"], ["Int", "2"], ["Int", "10"]],
                ],
            ),
            4,
        ),
        (
            "a zero min shown as another value",
            "U1",
            _edit(
                "C17",
                "zero extremes forward",
                "rows",
                lambda r: [[x[0], ["Float", "3ff0000000000000"], x[2]] for x in r],
            ),
            4,
        ),
        ("an overflowing sum delivered", "U1", delivered, 3),
        (
            "an overflow of another cause",
            "U1",
            _edit(
                "C17",
                "sum over forward",
                "raised",
                _raised(cause="OutOfRangeException"),
            ),
            3,
        ),
        (
            "limit 0 with a row",
            "U1",
            _set("C19", "limit 0 forward", "rows", [[one]]),
            4,
        ),
        (
            "a limit without order returning too few rows",
            "U1",
            _edit("C19", "no order limit forward", "rows", lambda r: r[:2]),
            4,
        ),
        (
            "a limit without order returning a row twice",
            "U1",
            _edit(
                "C19", "no order limit forward", "rows", lambda r: [r[0], r[0], r[1]]
            ),
            4,
        ),
        (
            "a rule-two blocker added",
            "U0",
            _edit(
                "C22",
                "A1",
                "blockers",
                lambda b: [*b, [*b[0][:2], "order_key_not_admitted", None, []]],
            ),
            3,
        ),
        (
            "a rule-two blocker at another site",
            "U1",
            _edit("C22", "B1", "blockers", moved),
            3,
        ),
        (
            "main's rule 7 suggestion",
            "U2",
            _edit("C22", "A3", "blockers", lambda b: [[*x[:5], yet] for x in b]),
            3,
        ),
        (
            "a rule-two statement verified",
            "U3",
            _set("C22", "A4", "compile", "VERIFIED"),
            3,
        ),
        ("the NUL literal admitted", "U1", admitted, 3),
        (
            "the capacity digest differs",
            "U1",
            _edit("C21", "sort", "rows", lambda d: {**d, "sha256": "0" * 64}),
            4,
        ),
        (
            "a capacity sort cut short",
            "U2",
            _edit("C21", "sort", "rows", lambda d: {**d, "count": d["count"] - 1}),
            4,
        ),
        ("an unselected column counted", "U1", _set("C05", "e", "raised", limit), 3),
        (
            "the byte limit before the schema",
            "U1",
            _edit("C05", "f", "raised", _raised(detail="capture_limit_exceeded")),
            3,
        ),
        (
            "the schema before the row limit",
            "U1",
            _edit("C05", "g", "raised", _raised(detail="source_schema_mismatch")),
            3,
        ),
        (
            "an L13 statement that committed",
            "U1",
            _edit("C11", "L13", "O", lambda o: _replaced(o, 1, "COMMIT_ACK")),
            3,
        ),
        (
            "an L13 failure of another cause",
            "U1",
            _edit("C11", "L13", "raised", _raised(cause="InterruptException")),
            3,
        ),
        (
            "a B2 bundle whose query exports another",
            "U0",
            _set("C15", "grouped bundle", "bundle", ["bundle", True, False]),
            5,
        ),
        (
            "a B2 query's workspace created",
            "U0",
            _set("C15", "ordered save", "exists_after", [True, False]),
            5,
        ),
        (
            "a three-valued NULL kept",
            "U1",
            _edit(
                "C20",
                "3vl not forward",
                "rows",
                lambda r: [*r, [["Int", "12"], ["Text", ""]]],
            ),
            4,
        ),
        (
            "a parameter read twice bound once",
            "U1",
            _edit("C20", "params s1 forward", "rows", lambda r: r[:-1]),
            4,
        ),
        (
            "a nullability flipped",
            "U1",
            _edit(
                "C17",
                "keys forward",
                "schema",
                lambda c: [[*c[0][:2], not c[0][2]], *c[1:]],
            ),
            4,
        ),
        (
            "a label case-folded",
            "U1",
            _edit(
                "C17",
                "labels forward",
                "schema",
                lambda c: [[x[0].lower(), *x[1:]] for x in c],
            ),
            4,
        ),
        (
            "default_collation not read back",
            "U1",
            _edit(
                "C10",
                "i",
                "settings",
                lambda s: [x for x in s if x[0] != "default_collation"],
            ),
            5,
        ),
        ("a 256 MiB memory_limit", "U1", _edit("C10", "i", "settings", memory), 5),
    ]


def _t2_shapes() -> list[tuple[str, str, Any, Any]]:
    """v7: the shapes of tier 2's cells (section 6)."""
    inf = ["Float", "7ff0000000000000"]
    zero = ["Float", "0000000000000000"]
    lived = [
        ["connect", ":memory:"],
        ["register", "pietto_arrow_0"],
        ["unregister", "pietto_arrow_0"],
        ["close"],
    ]
    limit = {
        "class": "RequestRejected",
        "code": "PIE-R1002",
        "detail": "capture_limit_exceeded",
    }

    def value(rows: list, old: Any, new: Any) -> list:
        return [[new if v == old else v for v in row] for row in rows]

    def returned(cell: str, sub: str, rows: list) -> Any:
        def change(report: dict) -> None:
            facts = _facts(report, cell, sub)
            o = ["COMPLETE", "COMMIT_ACK", "LOCAL_CLOSED_REMOTE_UNOBSERVED"]
            facts.update(raised=None, O=[*o, False, False, False, False, 1], rows=rows)

        return change

    def later(change: Any) -> Any:
        def edit(report: dict) -> None:
            want = report.pop("expected")["cells"]["C25"]["sum in a later chunk"]
            facts = _facts(report, "C25", "sum in a later chunk")
            facts.clear()
            facts.update(_later_facts(want["either"][1]["later"]))
            change(facts)

        return edit

    def above(report: dict) -> None:
        want = report.pop("expected")["cells"]["C28"]["text key"]
        bound = want["capture_peak_kib"]["$range"][1]
        _facts(report, "C28", "text key")["capture_peak_kib"] = bound

    def wrong_total(facts: dict) -> None:
        facts["rows"] = [[*facts["rows"][0][:2], ["Int", "0"]], *facts["rows"][1:]]

    def whole(facts: dict) -> None:
        facts.update(raised=None, O=[*facts["O"][:7], 1])
        facts["O"][0], facts["O"][1] = "COMPLETE", "COMMIT_ACK"

    def short(facts: dict) -> None:
        facts["rows"] = facts["rows"][:-1]

    def fan_out(rows_of: Any, size: int = 256) -> Any:
        """fan-out cut delivering `rows_of` the whole result in batches of
        `size` rows."""

        def change(report: dict) -> None:
            want = report["expected"]["cells"]["C26"]["fan-out cut forward"]
            rows = rows_of(copy.deepcopy(want["rows"]["$sub"]["rows"]))
            sizes = [min(size, len(rows) - at) for at in range(0, len(rows), size)]
            facts = _facts(report, "C26", "fan-out cut forward")
            facts.update(rows=rows, batch_sizes=sizes, O=[*facts["O"][:7], len(sizes)])

        return change

    def batches(cell: str, sub: str, sizes: list) -> Any:
        def change(report: dict) -> None:
            facts = _facts(report, cell, sub)
            facts.update(batch_sizes=sizes, O=[*facts["O"][:7], len(sizes)])

        return change

    def run_above(report: dict) -> None:
        want = report.pop("expected")["cells"]["C28"]["sorted read"]
        bound = want["run_peak_kib"]["$range"][1]
        _facts(report, "C28", "sorted read")["run_peak_kib"] = bound + 1

    def none_before(report: dict) -> None:
        facts = _facts(report, "C24", "overflow after batches forward")
        facts.update(O=[*facts["O"][:7], 0], rows=[], batch_schemas=[])

    return [
        (
            "a Decimal at another scale",
            "U1",
            _edit(
                "C23",
                "read forward",
                "rows",
                lambda r: value(r, ["Decimal", "0.13"], ["Decimal", "0.130"]),
            ),
            4,
        ),
        (
            "a Date a day off",
            "U2",
            _edit(
                "C23",
                "read forward",
                "rows",
                lambda r: value(r, ["Date", "2024-02-29"], ["Date", "2024-03-01"]),
            ),
            4,
        ),
        (
            "a Timestamp's microsecond dropped",
            "U3",
            _edit(
                "C23",
                "read forward",
                "rows",
                lambda r: value(
                    r,
                    ["Timestamp", "1970-01-01 00:00:00.000001"],
                    ["Timestamp", "1970-01-01 00:00:00.000000"],
                ),
            ),
            4,
        ),
        (
            "a typed NULL last in a descending order",
            "U1",
            _edit("C23", "day desc forward", "rows", lambda r: r[2:] + r[:2]),
            4,
        ),
        (
            "a Decimal literal compared by its scale",
            "U1",
            _edit("C23", "cost == literal forward", "rows", lambda r: r[1:]),
            4,
        ),
        (
            "a Date bound as a datetime",
            "U1",
            _set("C23", "bind date as datetime forward", "raised", None),
            3,
        ),
        (
            "a typed date schema as a timestamp",
            "U1",
            _edit(
                "C23",
                "read forward",
                "schema",
                lambda c: [c[0], [c[1][0], "timestamp[us]", c[1][2]], *c[2:]],
            ),
            4,
        ),
        (
            "an Int extreme wrapped",
            "U1",
            _edit(
                "C24",
                "all forward",
                "rows",
                lambda r: value(
                    r, ["Int", "9223372036854775807"], ["Int", "-9223372036854775808"]
                ),
            ),
            4,
        ),
        (
            "+(-0.0) shown as 0.0",
            "U1",
            _edit(
                "C24",
                "all forward",
                "rows",
                lambda r: [
                    [*x[:10], zero, x[11]] if x[0] == ["Int", "2"] else x for x in r
                ],
            ),
            4,
        ),
        (
            "an overflow returned as an infinity",
            "U1",
            returned("C24", "overflow + forward", [[["Int", "1"], inf]]),
            3,
        ),
        (
            "an underflow returned as zero",
            "U2",
            returned("C24", "underflow forward", [[["Int", "1"], zero]]),
            3,
        ),
        (
            "an overflow under the underflow's detail",
            "U1",
            _edit(
                "C24",
                "overflow * forward",
                "raised",
                _raised(detail="float_underflow"),
            ),
            3,
        ),
        (
            "a later overflow at the reader's creation",
            "U1",
            _edit(
                "C24",
                "overflow later forward",
                "raised",
                _raised(cause="InvalidInputException"),
            ),
            3,
        ),
        (
            "a later overflow's batches cut short",
            "U1",
            _edit("C24", "overflow later forward", "rows", lambda r: r[:-1]),
            3,
        ),
        (
            "a later overflow committed",
            "U1",
            _edit(
                "C24",
                "overflow later forward",
                "O",
                lambda o: _replaced(o, 1, "COMMIT_ACK"),
            ),
            3,
        ),
        (
            "a later overflow's schema of another type",
            "U1",
            _edit(
                "C24",
                "overflow later forward",
                "schema",
                lambda c: [c[0], [c[1][0], "int64", c[1][2]]],
            ),
            3,
        ),
        (
            "a later overflow's batch schemas one more",
            "U1",
            _edit("C24", "overflow later forward", "batch_schemas", lambda s: s + s),
            3,
        ),
        ("a later overflow with no batch before it", "U1", none_before, 3),
        (
            "inf - inf admitted",
            "U3",
            _set("C24", "inf minus inf forward", "compile", "VERIFIED"),
            3,
        ),
        (
            "a range refusal as rule 7",
            "U1",
            _edit(
                "C24",
                "range forward",
                "blockers",
                lambda b: [[*b[0][:2], "select_expression_not_admitted", *b[0][3:]]],
            ),
            3,
        ),
        (
            "an infinite parameter bound",
            "U1",
            _set("C24", "inf parameter forward", "raised", None),
            3,
        ),
        (
            "a JOIN that keeps -0.0 apart from 0.0",
            "U1",
            _rows(
                "C26",
                "float key forward",
                "rows",
                lambda r: [x for x in r if x[0] != ["Int", "2"]],
            ),
            4,
        ),
        (
            "a NULL key matched",
            "U1",
            _rows(
                "C26",
                "float key forward",
                "rows",
                lambda r: [*r, [["Int", "5"], ["Text", "6e31"]]],
            ),
            4,
        ),
        (
            "a left join's row lost",
            "U2",
            _rows("C26", "left forward", "rows", lambda r: [x for x in r if x[1]]),
            4,
        ),
        (
            "a left-joined field declared non-null",
            "U1",
            _edit(
                "C26",
                "left forward",
                "schema",
                lambda c: [c[0], [*c[1][:2], False], c[2]],
            ),
            4,
        ),
        (
            "a self-join refused",
            "U1",
            _edit(
                "C26",
                "self join forward",
                "raised",
                lambda _r: {"class": "CompileRejected"},
            ),
            3,
        ),
        (
            "a left self-join's other read made nullable",
            "U1",
            _edit(
                "C26",
                "left self join forward",
                "schema",
                lambda c: [[*c[0][:2], True], *c[1:]],
            ),
            4,
        ),
        (
            "an inner key read nullable",
            "U2",
            _edit(
                "C26",
                "inner key read forward",
                "schema",
                lambda c: [[*c[0][:2], True], *c[1:]],
            ),
            4,
        ),
        (
            "a broken key admitted under a self-join",
            "U1",
            _set("C26", "self join key repeated forward", "raised", None),
            3,
        ),
        (
            "a Text key's case taken as repeated",
            "U1",
            _set(
                "C26",
                "text key distinct forward",
                "raised",
                {"class": "RequestRejected", "code": "PIE-R1002"},
            ),
            3,
        ),
        (
            "a refused JOIN without its parameter's blocker",
            "U3",
            _edit("C26", "right join parameter forward", "blockers", lambda b: b[:1]),
            3,
        ),
        (
            "rule 10 without the representation's blocker",
            "U1",
            _edit("C23", "field beyond 38 digits forward", "blockers", lambda b: b[:1]),
            3,
        ),
        (
            "a refused JOIN at another site",
            "U3",
            _edit(
                "C26",
                "right join forward",
                "blockers",
                lambda b: [[*b[0][:3], {**b[0][3], "column": 1}, *b[0][4:]]],
            ),
            3,
        ),
        (
            "a broken declared key admitted",
            "U1",
            _set("C26", "key repeated forward", "raised", None),
            3,
        ),
        (
            "a key checked after connecting",
            "U1",
            _set(
                "C26",
                "key zeros forward",
                "calls",
                [["connect", ":memory:"], ["close"]],
            ),
            5,
        ),
        (
            "NULL keys taken as repeated",
            "U1",
            _set(
                "C26",
                "key nulls forward",
                "raised",
                {"class": "RequestRejected", "code": "PIE-R1002"},
            ),
            3,
        ),
        (
            "swapped inputs that differ",
            "U1",
            _rows("C26", "inner swapped reversed", "rows", lambda r: r[1:]),
            4,
        ),
        ("a fan-out beyond max_rows delivered", "U1", fan_out(lambda r: r[:501]), 4),
        (
            "a fan-out row delivered twice",
            "U1",
            fan_out(lambda r: r[:244] + r[:1]),
            4,
        ),
        (
            "a JOIN batch above batch_rows",
            "U1",
            fan_out(lambda r: r[:300], 300),
            3,
        ),
        (
            "more JOIN batches than rows",
            "U1",
            _edit("C26", "inner forward", "O", lambda o: _replaced(o, 7, 5)),
            3,
        ),
        (
            "an empty JOIN batch within the bounds",
            "U1",
            batches("C26", "left forward", [6, 0]),
            3,
        ),
        (
            "JOIN batches that miss a row",
            "U2",
            batches("C26", "left forward", [5]),
            3,
        ),
        (
            "fewer JOIN batch sizes than batches",
            "U1",
            _edit("C26", "left forward", "O", lambda o: _replaced(o, 7, 2)),
            3,
        ),
        (
            "a JOIN's fixed outcome changed",
            "U1",
            _edit("C26", "inner forward", "O", lambda o: _replaced(o, 1, "UNKNOWN")),
            3,
        ),
        (
            "a self join's bytes counted twice",
            "U1",
            _set("C27", "bytes:self join once", "raised", limit),
            3,
        ),
        (
            "a charge without validity bitmaps",
            "U1",
            _set("C25", "bytes at the limit", "bytes", 65),
            3,
        ),
        (
            "bytes cut before the second batch",
            "U1",
            _edit(
                "C25",
                "bytes cut after two batches",
                "O",
                lambda o: _replaced(o, 7, 1),
            ),
            3,
        ),
        (
            "a reader close failure under the close step",
            "U1",
            _edit(
                "C25",
                "reader close fails",
                "cleanup_failures",
                lambda f: [[f[0][0], "close", f[0][2]]],
            ),
            5,
        ),
        (
            "the reader closed after unregister",
            "U2",
            _edit(
                "C25",
                "reader close fails",
                "calls",
                lambda c: [c[0], c[1], c[3], c[2], c[4]],
            ),
            5,
        ),
        (
            "the first tier's byte boundary kept",
            "U2",
            returned("C25", "bytes one below", [[["Int", "1"], ["Text", "61"]]]),
            3,
        ),
        (
            "a close after the last batch committed",
            "U1",
            _edit(
                "C25",
                "close after the last batch",
                "O",
                lambda o: _replaced(o, 1, "COMMIT_ACK"),
            ),
            3,
        ),
        (
            "a cancel after the last batch committed",
            "U3",
            _edit(
                "C25",
                "cancel after the last batch",
                "O",
                lambda o: _replaced(o, 1, "COMMIT_ACK"),
            ),
            3,
        ),
        (
            "a deadline after the last batch never sent",
            "U1",
            _set("C25", "deadline after the last batch", "calls", lived),
            5,
        ),
        ("a later sum's group with a wrong total", "U1", later(wrong_total), 3),
        ("a later sum delivered whole", "U1", later(whole), 3),
        ("a later sum's batch cut short", "U2", later(short), 3),
        (
            "L2 committed",
            "U1",
            _edit("C11", "L2", "O", lambda o: _replaced(o, 1, "COMMIT_ACK")),
            3,
        ),
        (
            "L8 before its batch",
            "U1",
            _edit("C11", "L8", "O", lambda o: _replaced(o, 7, 0)),
            3,
        ),
        ("L7 without an interrupt", "U1", _set("C11", "L7", "calls", lived), 5),
        (
            "L12 committed",
            "U3",
            _edit("C11", "L12", "O", lambda o: _replaced(o, 1, "COMMIT_ACK")),
            3,
        ),
        (
            "a nanosecond timestamp admitted",
            "U1",
            _set("C27", "typed:timestamp ns", "raised", None),
            3,
        ),
        (
            "a list taken as inputs",
            "U2",
            _set("C27", "names:list", "raised", None),
            3,
        ),
        (
            "the rows of two inputs added",
            "U1",
            _set("C27", "rows:each input at the limit", "raised", limit),
            3,
        ),
        (
            "a shared input's bytes counted twice",
            "U1",
            _set("C27", "bytes:shared input once", "raised", limit),
            3,
        ),
        ("a key check above its peak bound", "U1", above, 5),
        ("a sorted read above its peak bound", "U1", run_above, 5),
        (
            "a sorted read out of order",
            "U2",
            _edit("C28", "sorted read", "rows_seen", lambda r: [r[0], False]),
            4,
        ),
        (
            "the 1 GiB margin attempt completed",
            "U1",
            _set("C28", "memory margin", "raised", None),
            3,
        ),
        (
            "a Float min having that loses a zero's group",
            "U1",
            _edit("C18", "low == param forward", "rows", lambda r: r[:-1]),
            4,
        ),
        (
            "a peak not measured",
            "U2",
            _set("C28", "int key", "capture_peak_kib", None),
            5,
        ),
        (
            "a tier 2 rule-two form with a blocker more",
            "U0",
            _edit(
                "C22",
                "T3",
                "blockers",
                lambda b: [*b, [*b[0][:2], "filter_predicate_not_admitted", None, []]],
            ),
            3,
        ),
        (
            "an empty tuple of inputs taken",
            "U0",
            _edit("C02a", "", "seen", lambda s: s[:-1]),
            5,
        ),
        (
            "a shared input of another size",
            "U1",
            _set("C27", "bytes:shared input once", "fixture_miss", {"nbytes": 1}),
            "VOID",
        ),
    ]


def _wrong_total(report: dict) -> None:
    """The completed outcome of an out-of-range group's statement with a
    wrong total, which neither admitted outcome allows."""
    facts = _facts(report, "C17", "filtered overflow forward")
    facts["rows"] = [[*row[:2], ["Int", "0"]] for row in facts["rows"]]


def self_test(expected: dict) -> list[tuple[str, dict[str, Any]]]:
    """Each unit's honest report is ACCEPTED, with either admitted outcome of
    a sub-case that has two; each fabricated shape gets the verdict it must
    get and never ACCEPTED. Raises AssertionError otherwise."""
    results = []
    # Each mutation gets a fresh JSON report from its unit's honest case.
    # No mutable record is shared between shapes.
    templates = {}
    for unit in expected["units"]:
        report = honest(expected, unit)
        templates[unit] = json.dumps(report)
        verdict = check(report, expected)
        results.append((f"honest {unit}", verdict))
        assert verdict == {"unit": unit, "verdict": "ACCEPTED"}, (unit, verdict)
    other = honest(expected, "U1", alternative=1)
    verdict = check(other, expected)
    results.append(("the other admitted outcome", verdict))
    assert verdict == {"unit": "U1", "verdict": "ACCEPTED"}, verdict
    _wrong_total(other)
    verdict = check(other, expected)
    results.append(("an out-of-range group's wrong total", verdict))
    assert verdict["verdict"] == "REFUSED" and verdict["law"] == 3, verdict
    for name, unit, change, wanted in _shapes():
        report = json.loads(templates[unit])
        report["expected"] = expected
        change(report)
        report.pop("expected", None)
        if report.pop("honest_unobserved", False):
            report = honest(expected, unit, observed=False)
        verdict = check(report, expected)
        results.append((name, verdict))
        if wanted in ("VOID", "DEGRADED"):
            assert verdict["verdict"] == wanted, (name, verdict)
        else:
            assert verdict["verdict"] == "REFUSED" and verdict["law"] == wanted, (
                name,
                verdict,
            )
    return results


def _report(evidence: Path) -> dict[str, Any]:
    records = []
    path = evidence / "facts.jsonl"
    for line in path.read_text(encoding="utf-8").splitlines() if path.exists() else []:
        try:
            records.append(json.loads(line))
        except ValueError:
            records.append(None)
    identity_path = evidence / "identity.json"
    return {
        "unit": evidence.name,
        "identity": json.loads(identity_path.read_text(encoding="utf-8"))
        if identity_path.exists()
        else None,
        "records": records,
    }


def main(argv: list[str]) -> int:
    """`selftest EXPECTED`, `identity EVIDENCE` (law 2 only) or `check
    EVIDENCE` (writes EVIDENCE/verdict.json)."""
    command, target = argv[0], Path(argv[1])
    if command == "selftest":
        expected = json.loads(target.read_text(encoding="utf-8"))
        for name, verdict in self_test(expected):
            print(json.dumps([name, verdict]))
        return 0
    expected = json.loads((target / "expected.json").read_text(encoding="utf-8"))
    report = _report(target)
    if command == "identity":
        problem = identity_problem(report["identity"], expected, report["unit"])
        print(json.dumps({"unit": report["unit"], "identity": problem or "MEETS"}))
        return 0 if problem is None else 1
    verdict = check(report, expected)
    (target / "verdict.json").write_text(
        json.dumps(verdict, indent=1) + "\n", encoding="utf-8"
    )
    print(json.dumps(verdict))
    return 0 if verdict["verdict"] in ("ACCEPTED", "DEGRADED") else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
