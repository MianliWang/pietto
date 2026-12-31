"""gate.py OLD NEW: does the compiler in the wheel NEW write SQL that the databases run more slowly than OLD's?

It compiles the programs beside it with both wheels, for PostgreSQL, MySQL, DuckDB and SQLite, as files and as projects, and
times the pairs whose SQL differs: on this computer, or where --runner takes them. A pair runs once for its rows and then in
blocks of four on one connection (old new new old, next time new old old new) until its ratio is certain or the time is over.
README.md says how to read the answer. Exit: 0 PASS; 1 slower, other rows, or refused or failing now; 2 a pair or a
server gave no results, an engine had nothing to compare, or the gate itself failed; 3 nothing is slower, but some pairs are undecided."""

import argparse
import collections
import contextlib
import io
import json
import os
import pathlib
import re
import shlex
import shutil
import signal
import statistics
import subprocess
import sys
import time
import traceback
import zipfile
from concurrent.futures import ThreadPoolExecutor

import model
from server import SLOWER, verdict

HERE = pathlib.Path(__file__).resolve().parent
PINS = HERE.parents[1] / "tests/phase66_target_pins.json"
SETS = ("first", "best", "other", "worst")
DESIGNS = (
    "",
    "keys",
    "bare",
)  # of the tables, for the set "worst" on the two servers: keys and indexes, the declared keys alone, none


# ---- both wheels' SQL ----


def cells(out, releases):
    """Every program for every engine and mode, written as a project or as one file below OUT; a program that two sets share only once."""
    tables = {db: set(model.tables(db)) for db in model.DATASETS}
    found, seen = [], set()
    for name in SETS:
        for task in sorted(
            {f.name.split(".")[0] for f in (HERE / "programs" / name).glob("*.pietto")}
        ):
            for engine in model.TARGET:
                source = next(
                    (
                        f
                        for f in (
                            HERE / f"programs/{name}/{task}{x}.pietto"
                            for x in (f".{engine}", "")
                        )
                        if f.exists()
                    ),
                    None,
                )
                if not source or (engine, source.read_text()) in seen:
                    continue
                text = source.read_text()
                seen.add((engine, text))
                db = next(
                    db
                    for db, has in tables.items()
                    if has >= set(re.findall(r"\bsource (\w+)", text))
                )
                parts = {
                    "types.pietto": model.types(db, engine),
                    "binding.pietto": model.binding(db, engine),
                }
                for mode in (
                    ("file", "project") if engine != "duckdb" else ("project",)
                ):  # DuckDB is no dialect of single files
                    d = out / f"{task}.{name}.{engine}.{mode}"
                    d.mkdir(parents=True)
                    main = d / f"{task.lower()}.pietto"
                    if mode == "file":
                        lines = [
                            x
                            for part in (*parts.values(), text)
                            for x in part.splitlines()
                        ]
                        main.write_text(
                            "\n".join(
                                x
                                for x in lines
                                if not x.startswith(('from "', "export "))
                            )
                            + "\n"
                        )
                        argv = [
                            "emit-sql",
                            str(main),
                            "--dialect",
                            engine,
                            "--format",
                            "json",
                        ]
                    else:
                        contract = json.dumps(
                            model.contract(db, engine, releases.get(engine))
                        )
                        project = (
                            'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
                        )
                        for file, content in {
                            **parts,
                            "contract.json": contract,
                            "pietto.toml": project,
                            main.name: text,
                        }.items():
                            (d / file).write_text(content)
                        argv = [
                            "emit-sql",
                            "--project",
                            str(d),
                            "--module",
                            main.name,
                            "--kind",
                            "query",
                            "--name",
                            task.lower(),
                            "--dialect",
                            engine,
                            "--emission-contract",
                            "contract.json",
                            "--format",
                            "json",
                        ]
                    found.append(
                        {
                            "task": task,
                            "set": name,
                            "engine": engine,
                            "mode": mode,
                            "db": db,
                            "dir": str(d),
                            "argv": argv,
                        }
                    )
    return found


def arrow_views(doc, d):
    """The views that DuckDB's SQL of a project reads: pietto_arrow_N shows one table's columns as cK, cK+1, ..."""
    line = {
        i: m[1]
        for i, x in enumerate((d / "binding.pietto").read_text().splitlines(), 1)
        if (m := re.match(r"source (\w+):", x))
    }
    columns = {
        s["selector"]["name"]: [f["column"] for f in s["fields"]]
        for s in json.loads((d / "contract.json").read_text())["sources"]
    }
    raw, table = doc["sql"].encode(), {}
    for r in doc["ranges"]:
        if m := re.fullmatch(
            r'(?:temp\.main\.)?"pietto_arrow_(\d+)"',
            raw[r["start"] : r["end"]].decode(),
        ):
            for s in (
                s.get("location") or {} for o in r["origins"] for s in o["sources"]
            ):
                if (
                    str(s.get("path")).endswith("binding.pietto")
                    and s.get("line") in line
                ):
                    table[int(m[1])] = line[s["line"]]
    if set(table) != {int(x) for x in re.findall(r'"pietto_arrow_(\d+)"', doc["sql"])}:
        raise RuntimeError(f"{d.name}: tables of the Arrow views not found")
    views, at = [], 0
    for n in sorted(table):
        cols = columns[table[n]]
        views.append(
            f'CREATE OR REPLACE TEMP VIEW "pietto_arrow_{n}" AS SELECT '
            + ", ".join(f'"{c}" AS "c{at + i}"' for i, c in enumerate(cols))
            + f' FROM "{table[n]}"'
        )
        at += len(cols)
    return views


def sql_of(cell):
    """The SQL, or the refusal, of one cell by the pietto that this process imports."""
    from pietto.cli import main

    out, err = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            main(cell["argv"])
        doc = json.loads(
            out.getvalue()
            or json.dumps(
                {"cli_errors": [{"code": "CLI", "message": err.getvalue()[-300:]}]}
            )
        )
        found = (
            doc
            if cell["mode"] == "project"
            else next(
                (
                    a
                    for a in doc.get("artifacts") or []
                    if a["name"] == cell["task"].lower()
                ),
                {},
            )
        )
        if found.get("sql"):
            return {"sql": found["sql"].strip().rstrip(";")} | (
                {"views": arrow_views(doc, pathlib.Path(cell["dir"]))}
                if cell["engine"] == "duckdb"
                else {}
            )
        hard = [
            x
            for k in ("blockers", "diagnostics", "cli_errors")
            for x in doc.get(k) or []
            if x.get("severity", "error") == "error"
        ]
        return {
            "refused": f"{hard[0].get('code')} {hard[0].get('message') or hard[0].get('reason')}"
            if hard
            else "no SQL and no reason"
        }
    except KeyboardInterrupt:
        raise
    except BaseException as x:  # a panic of the wheel is none of Python's Exceptions; the other programs still have their turn
        return {"refused": f"CRASH {type(x).__name__}: {x}"[:300]}


def compiled(wheel, side, todo, out):
    """Each cell's SQL by WHEEL, from four processes that import it from where it is unpacked."""
    site = out / f"site-{side}"
    with zipfile.ZipFile(wheel) as z:
        z.extractall(site)

    def part(n):
        asked, answer = out / f"{side}.{n}.in", out / f"{side}.{n}.out"
        asked.write_text(json.dumps(todo[n::4]))
        subprocess.run(
            [
                sys.executable,
                "-B",
                "-s",
                "-E",
                __file__,
                "--compile",
                site,
                asked,
                answer,
            ],
            check=True,
        )
        return json.loads(answer.read_text())

    sql = [None] * len(todo)
    with ThreadPoolExecutor(4) as pool:
        for n, answers in enumerate(pool.map(part, range(4))):
            sql[n::4] = answers
    shutil.rmtree(site)
    return sql


# ---- the calls: one for each server ----

CALLS = set()  # those that have not ended


def stop(number, _):
    """A stopped gate takes its calls with it."""
    for child in list(CALLS):
        with contextlib.suppress(ProcessLookupError):
            os.killpg(child.pid, signal.SIGTERM)
    os._exit(128 + number)


def call(say, runner, out, name, job):
    """One server with its share of the pairs; returns its lines, or the reason why there are none."""
    d = out / name
    shutil.copytree(HERE / "model", d / "model")
    for f in ("server.py", "model.py"):
        shutil.copy(HERE / f, d)
    (d / "job.json").write_text(json.dumps(job))
    command = (
        [*runner, job["engine"], str(d)]
        if runner
        else [sys.executable, "-B", str(d / "server.py")]
    )
    with open(d / "log", "w") as log:
        child = subprocess.Popen(
            command, stdout=log, stderr=subprocess.STDOUT, cwd=d, start_new_session=True
        )
        CALLS.add(child)
        child.wait()
        CALLS.discard(child)
    if not (d / "results.jsonl").exists():
        text = (d / "log").read_text()
        return (
            f"{name}: see {d / 'log'}: "
            + (re.findall(r"^server\.py: .*", text, re.M) or [" ".join(text.split())])[
                -1
            ][-300:]
        )
    say(f"{name}: {(d / 'node.txt').read_text()}")
    if (d / "plans").exists():
        shutil.copytree(d / "plans", out / "plans", dirs_exist_ok=True)
    return [json.loads(x) for x in open(d / "results.jsonl")]


# ---- the whole run and its answer ----


def the_wheel(text):
    path = pathlib.Path(text)
    found = [path] if path.is_file() else sorted(path.glob("*.whl"))
    if len(found) != 1:
        raise argparse.ArgumentTypeError(f"{path} holds {len(found)} wheels, not one")
    return found[0].resolve()


def arguments():
    p = argparse.ArgumentParser(
        formatter_class=argparse.RawDescriptionHelpFormatter, description=__doc__
    )
    p.add_argument(
        "old",
        type=the_wheel,
        help="the wheel to compare with, or a directory that holds one",
    )
    p.add_argument("new", type=the_wheel, help="the wheel to judge")
    p.add_argument(
        "--out",
        type=pathlib.Path,
        required=True,
        help="a new directory for everything that the run writes",
    )
    p.add_argument("--tasks", help="only these programs, such as A04,XPAGE")
    p.add_argument(
        "--servers",
        default="",
        help="how many of each engine: postgres=2,mysql=3 (1 each without it, 0 leaves an engine out)",
    )
    p.add_argument("--minutes", type=float, default=10, help="at most, for each server")
    p.add_argument(
        "--runner",
        default="",
        help="a command that runs server.py elsewhere: it gets the engine and a directory (README.md)",
    )
    p.add_argument(
        "--scale",
        type=float,
        default=0,
        help="of TPC-H's tables, in place of each engine's own",
    )
    p.add_argument(
        "--all",
        action="store_true",
        help="also the pairs whose SQL is the same: how far does this run err?",
    )
    a = p.parse_args()
    a.servers = dict.fromkeys(model.TARGET, 1) | {
        k: int(v) for k, _, v in (x.partition("=") for x in a.servers.split(",") if x)
    }
    if set(a.servers) != set(model.TARGET):
        p.error(f"--servers knows {', '.join(model.TARGET)}")
    a.tasks = a.tasks and a.tasks.split(",")
    known = {f.name.split(".")[0] for f in (HERE / "programs").glob("*/*.pietto")}
    if strange := set(a.tasks or ()) - known:
        p.error(f"--tasks: no program is called {', '.join(sorted(strange))}")
    return a


def main():
    a, began, lines = arguments(), time.time(), []
    wheels = {"old": a.old, "new": a.new}
    out = a.out.resolve()
    out.mkdir(parents=True)
    pins = json.loads(PINS.read_text())["targets"]

    def say(*x):
        lines.append(" ".join(map(str, x)))
        print(lines[-1], flush=True)

    # 1. both wheels' SQL
    todo = [
        c
        for c in cells(out / "programs", {k: v["release"] for k, v in pins.items()})
        if a.servers[c["engine"]] and (not a.tasks or c["task"] in a.tasks)
    ]
    sql = {side: compiled(w, side, todo, out) for side, w in wheels.items()}
    pairs, count, both, refused, fresh, seen = (
        collections.defaultdict(list),
        collections.Counter(),
        collections.Counter(),  # of the programs that both wheels compile
        [],
        [],
        set(),
    )
    for c, old, new in zip(todo, sql["old"], sql["new"]):
        name = f"{c['engine']} {c['mode']} {c['task']} {c['set']}"
        word = (
            "refused by both"
            if "refused" in old and "refused" in new
            else "compiled now"
            if "refused" in old
            else "refused now"
            if "refused" in new
            else "same SQL"
            if old == new
            else "other SQL"
        )
        count[word] += 1
        both[f"{c['engine']} {c['mode']}"] += word.endswith(" SQL")
        if word == "compiled now":
            fresh.append(name)
        if word == "refused now":
            refused.append(f"{name}: {new['refused'][:150]}")
        elif word == "other SQL" or word == "same SQL" and a.all:
            for design in (
                DESIGNS if c["set"] == "worst" and c["engine"] in pins else ("",)
            ):
                if (
                    key := json.dumps([c["engine"], c["db"], design, old, new])
                ) not in seen:  # a file and a project can give the same text
                    seen.add(key)
                    pairs[c["engine"]].append(
                        {
                            "name": f"{name} {design}".strip().replace(" ", "."),
                            "db": c["db"],
                            "design": design,
                            "old": old,
                            "new": new,
                        }
                    )
    say(f"old {wheels['old']}\nnew {wheels['new']}")
    say(
        f"{len(todo)} programs: "
        + ", ".join(f"{n} {w}" for w, n in count.most_common())
        + f" ({time.time() - began:.0f} s)"
    )

    # 2. the servers: all at the same time elsewhere, one after another here
    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, stop)
    jobs = {}
    for engine, mine in pairs.items():
        image = (
            f"{pins[engine]['repository']}@{pins[engine]['platform_digest']}"
            if engine in pins
            else model.RELEASE[engine]  # of a library that server.py imports
        )
        for n in range(min(a.servers[engine], len(mine))):
            jobs[f"{engine}{n + 1}"] = {
                "engine": engine,
                "image": image,
                "scale": a.scale,
                "seconds": a.minutes * 60,
                "pairs": mine[n :: a.servers[engine]],
            }
    with ThreadPoolExecutor(len(jobs) or 1 if a.runner else 1) as pool:
        back = list(
            pool.map(lambda n: call(say, shlex.split(a.runner), out, n, jobs[n]), jobs)
        )
    broken = [x for x in back if isinstance(x, str)]
    got = [r for x in back if not isinstance(x, str) for r in x]
    (out / "results.jsonl").write_text("".join(json.dumps(r) + "\n" for r in got))

    # 3. the answer
    empty = [k for k, n in both.items() if not n]
    code = answer(say, out, got, refused, broken, empty, fresh)
    say(
        f"{'PASS' if code == 0 else 'NOT PASSED'}: {len(got)} pairs in {time.time() - began:.0f} s; everything is in {out}"
    )
    (out / "report.txt").write_text("\n".join(lines) + "\n")
    sys.exit(code)


def answer(say, out, got, refused=(), broken=(), empty=(), fresh=()):
    """Says every pair, the plans of the slower ones and the lists that README.md explains; returns the exit code."""
    broken = list(broken)
    slower, other, order, regressed, unfit, small, undecided, total, refusals = (
        [],
        [],
        [],
        [],
        [],
        [],
        [],
        collections.defaultdict(list),
        collections.defaultdict(list),  # was a pair's old text refused?
    )
    if got:
        say(f"\n{'':48}ratio  99 % interval     old ms   new ms  blocks  rows")
    judged = sorted(
        (r | verdict(r["blocks"]) if r["blocks"] else r for r in got),
        key=lambda r: -r.get("ratio", 0),
    )
    for r in judged:
        name = r["name"].replace(".", " ")
        if (r.get("same") or "").startswith("DIFFERENT"):
            other.append(f"{name}: {r['same']}")
        if r.get("same") == "order":
            order.append(name)
        kind = " ".join(name.split()[:2])
        refusals[kind].append("old" in r["failed"])
        ms = r["old"] * (r["ratio"] - 1) if r["blocks"] else 0
        if "lost" in r["failed"]:
            broken.append(f"{name}: {r['failed']['lost']}")
        elif "old" in r["failed"]:
            unfit.append(f"{name}: {json.dumps(r['failed'])}")
        elif "new" in r["failed"]:
            regressed.append(f"{name}: {r['failed']['new']}")
        elif r["failed"] or not r["blocks"] or r["word"] is None:
            seen = [f"x{r['ratio']:.2f} ({ms:.1f} ms)"] if r["blocks"] else []
            undecided.append(" ".join([name, *seen, *r["failed"].values()]))
        if not r["blocks"]:
            continue
        total[kind].append(r["ratio"])
        if r["word"] == "slower":
            slower.append(
                f"{name} x{r['ratio']:.2f} ({r['old']:.0f} to {r['new']:.0f} ms)"
            )
        elif r["word"] == "ok" and r["low"] > SLOWER:
            small.append(f"{name} x{r['ratio']:.2f} ({ms:.1f} ms)")
        say(
            f"{name:45} {r['ratio']:7.3f}  {r['low']:.3f} .. {r['high']:.3f} {r['old']:8.0f} {r['new']:8.0f}  {r['blocks']:4}    {r['same'].split(':')[0]:9} "
            + {"slower": "SLOWER", "ok": "", None: "undecided"}[r["word"]]
        )
    if total:
        say(
            "\nall pairs of an engine and mode, geometric mean: "
            + ", ".join(
                f"{k} x{statistics.geometric_mean(v):.3f} ({len(v)})"
                for k, v in sorted(total.items())
            )
        )
    for r in judged:
        if r.get("word") == "slower":
            for side in ("old", "new"):
                f = out / "plans" / f"{r['name']}.{side}.txt"
                say(f"\n--- plan, {side}: {f} (the SQL beside it in .sql)")
                say(
                    "\n".join(
                        x[:170]
                        for x in (f.read_text() if f.exists() else "none").splitlines()[
                            :45
                        ]
                    )
                )
    nothing = [f"{k}: no program compiles with both wheels" for k in empty] + [
        f"{k}: the engine refused or stopped the old text of every pair"
        for k, pairs in refusals.items()
        if all(pairs)
    ]
    say()
    for title, found in (
        ("SLOWER by more than 10 % and 20 ms", slower),
        ("OTHER ROWS", other),
        ("FAILS NOW", regressed),
        ("REFUSED NOW", refused),
        ("NO RESULTS", broken),
        ("NOTHING COMPARED", nothing),
        ("UNDECIDED when the time was over: run these again with --tasks", undecided),
        (
            "not compared, the engine refused the old text or stopped it after 40 s",
            unfit,
        ),
        ("not compared, the old wheel refuses the program", fresh),
        ("slower by more than 10 %, but by less than 20 ms at this size", small),
        (
            "the same rows in another order: right only where the program leaves the order open",
            order,
        ),
    ):
        if found:
            say(f"{title}: {len(found)}\n  " + "\n  ".join(found))
    return (
        1
        if slower or other or regressed or refused
        else 2
        if broken or nothing
        else 3
        if undecided
        else 0
    )


if __name__ == "__main__":
    if sys.argv[1:2] == ["--compile"]:
        site, asked, answers = sys.argv[2:]
        sys.path.insert(0, site)
        pathlib.Path(answers).write_text(
            json.dumps([sql_of(c) for c in json.loads(pathlib.Path(asked).read_text())])
        )
    else:
        try:
            main()
        except Exception:  # Python's own exit code for it is 1, which says "slower"
            traceback.print_exc()
            sys.exit(2)
