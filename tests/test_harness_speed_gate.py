"""The speed gate (tools/speed-gate): its rule, its comparison of rows, its programs, and a whole call for SQLite."""

import importlib
import json
import random
import shlex
import sqlite3
import subprocess
import sys
import zipfile
from decimal import Decimal
from pathlib import Path
from typing import Any

import pytest

TOOL = Path(__file__).resolve().parents[1] / "tools/speed-gate"
sys.path.insert(0, str(TOOL))
gate: Any = importlib.import_module("gate")
model: Any = importlib.import_module("model")
server: Any = importlib.import_module("server")
sys.path.remove(str(TOOL))


def blocks(
    old: float,
    ratio: float,
    count: int,
    drift: float = 0,
    noise: list[float] | None = None,
) -> list[dict[str, Any]]:
    out, run = [], 0
    for i in range(count):
        first, ms = "new" if i % 2 else "old", []
        for side in server.ORDER[first]:
            wobble = noise[run % len(noise)] if noise else 0
            ms.append(
                old * (ratio if side == "new" else 1) * (1 + drift * run) * (1 + wobble)
            )
            run += 1
        out.append({"first": first, "ms": ms})
    return out


@pytest.mark.parametrize(
    ("old", "ratio", "count", "word"),
    [
        (1000, 1.0, 1, None),  # one block never decides
        (1000, 1.0, 2, "ok"),
        (1000, 0.5, 2, "ok"),
        (1000, 1.3, 3, None),  # nor do three that it is slower by less than half
        (1000, 1.3, 4, "slower"),
        (1000, 1.8, 2, "slower"),
        (200, 1.15, 12, "slower"),
        (200, 1.05, 12, "ok"),
        (100, 1.15, 12, "ok"),  # 15 ms are below the floor
        (2, 40, 2, "slower"),  # a page of ten rows that reads the whole table now
    ],
)
def test_a_text_is_slower_by_more_than_a_tenth_and_twenty_ms(
    old: float, ratio: float, count: int, word: str | None
) -> None:
    assert server.verdict(blocks(old, ratio, count))["word"] == word


def test_a_drift_leaves_the_ratio_alone_and_a_noisy_pair_goes_on() -> None:
    assert server.verdict(blocks(500, 1.2, 3, drift=0.05))["ratio"] == pytest.approx(
        1.2, abs=0.003
    )
    dice = random.Random(5)
    rough = [dice.gauss(0, 0.15) for _ in range(97)]
    assert server.verdict(blocks(500, 1.08, 3, noise=rough))["word"] is None
    assert server.verdict(blocks(500, 1.08, server.MOST, noise=rough))["word"] in (
        "ok",
        "slower",
    )


@pytest.mark.parametrize(
    ("old", "new", "said"),
    [
        ([(1, "a")], [(1, "a")], "same"),
        ([(1,), (2,)], [(2,), (1,)], "order"),
        ([(1, Decimal("2.50000"))], [(1, Decimal("2.5000000"))], "same"),
        ([("a", Decimal("0.3333"))], [("a", Decimal("0.333333"))], "close"),
        ([("a", Decimal("0.3333"))], [("a", Decimal("0.3344"))], "DIFFERENT"),
        (
            [(1, Decimal("5.00"))],
            [(1, Decimal("5.01"))],
            "DIFFERENT",
        ),  # money, no average
        ([(1, Decimal("1.0000"))], [(1, Decimal("1.0001"))], "DIFFERENT"),
        ([(1, Decimal("1.0000"))], [(1, Decimal("1.000100"))], "DIFFERENT"),
        ([(1, 10**10)], [(1, 10**10 + 1)], "DIFFERENT"),
        ([(1, 10**10)], [(1, Decimal(10**10 + 1))], "DIFFERENT"),
        ([(0.1 + 0.2,)], [(0.3,)], "close"),
        ([(Decimal("0.3"),)], [(0.1 + 0.2,)], "close"),
        ([(1,)], [(1,), (1,)], "DIFFERENT"),
        ([(1, 2)], [(1, 2, 3)], "DIFFERENT"),
        ([(1, None)], [(1, 0)], "DIFFERENT"),
        ([(1, 5), (2, 6)], [(1, 6), (2, 5)], "DIFFERENT"),
        ([(1, [1, 2])], [(1, [2, 1])], "DIFFERENT"),
    ],
)
def test_other_rows_are_named(old: list[Any], new: list[Any], said: str) -> None:
    assert server.compared(old, new).startswith(said)


def row(
    name: str, blocks: list[dict[str, Any]], same: str | None = "same", **failed: str
) -> dict[str, Any]:
    return {"name": name, "blocks": blocks, "same": same, "failed": failed}


A04, T15 = "mysql.file.A04.first", "mysql.file.T15.best"


@pytest.mark.parametrize(
    ("got", "code", "said"),
    [
        (
            [row(A04, [], None, old="refused"), row(T15, [], None, old="stopped")],
            2,
            "NOTHING COMPARED: 1\n  mysql file: the engine refused or stopped the old text of every pair\n",
        ),
        (
            [row(A04, [], None, old="refused"), row(T15, blocks(1000, 1, 2))],
            0,
            "not compared, the engine refused the old text or stopped it after 40 s: 1\n  mysql file A04 first",
        ),
        (
            [row(A04, [], None, lost="closed"), row(T15, blocks(1000, 1, 2))],
            2,
            "NO RESULTS: 1\n  mysql file A04 first: closed\n",
        ),
        (
            [row(A04, blocks(1000, 1.3, 3))],
            3,
            "UNDECIDED when the time was over: run these again with --tasks: 1\n  mysql file A04 first x1.30 (300.0 ms)\n",
        ),
        (
            [row(A04, blocks(1000, 1.3, 1), timing="stopped")],
            3,
            ": 1\n  mysql file A04 first x1.30 (300.0 ms) stopped\n",
        ),
        (
            [row(A04, blocks(30, 1.5, 2))],
            0,
            "slower by more than 10 %, but by less than 20 ms at this size: 1\n  mysql file A04 first x1.50 (15.0 ms)\n",
        ),
    ],
)
def test_the_answer_says_why_a_pair_has_none(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    got: list[dict[str, Any]],
    code: int,
    said: str,
) -> None:
    assert gate.answer(print, tmp_path, got) == code
    lists = capsys.readouterr().out
    assert said in lists
    assert sum(line.endswith(": 1") for line in lists.splitlines()) == 1, lists


class Broken(server.Engine):
    """An engine whose texts all fail, and whose sessions end if GONE says so."""

    def __init__(self, gone: bool = False, reached: bool = True) -> None:
        self.ended, self.reached, self.opened = gone, reached, 0

    def session(self, db: str) -> object:
        if not self.reached:
            raise ConnectionError("no server")
        self.opened += 1
        return self

    def rows(self, con: object, sql: str) -> list[Any]:
        raise ValueError("no such column")

    timed = rows

    def gone(self, con: object) -> bool:
        return self.ended

    def close(self, con: object) -> None:
        pass


PAIR = {
    "name": A04,
    "db": "tpch",
    "design": "",
    "old": {"sql": "SELECT 1"},
    "new": {"sql": "SELECT 1"},
}


def test_a_lost_session_is_not_taken_for_an_error_of_the_text(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(server.time, "sleep", lambda _: None)

    def in_a_worker(engine: Broken) -> Broken:
        monkeypatch.setattr(server, "ENGINE", engine, raising=False)
        monkeypatch.setattr(server, "CON", {}, raising=False)
        return engine

    words = "ValueError: no such column"
    engine = in_a_worker(Broken())
    assert server.check(PAIR)["failed"] == {"old": words, "new": words}
    assert server.block(PAIR, ("old", "new"), False) == {"failed": {"timing": words}}
    assert engine.opened == 3  # a session that failed is not used again
    for engine, reason in (
        (Broken(gone=True), words),
        (Broken(reached=False), "ConnectionError: no server"),
    ):
        in_a_worker(engine)
        server.CON["shop"] = engine
        with pytest.raises(server.Lost, match=reason):
            server.check(PAIR)
        assert not server.CON  # what ended one session has most likely ended them all
        with pytest.raises(server.Lost, match=reason):
            server.block(PAIR, ("old", "new"), False)


def test_a_time_that_rounds_to_nothing_leaves_the_rule_a_logarithm(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    class Quick(Broken):
        def timed(self, con: object, sql: str) -> tuple[float, float]:
            return 1e-7, 0

    monkeypatch.setattr(server, "ENGINE", Quick(), raising=False)
    monkeypatch.setattr(server, "CON", {}, raising=False)
    twice = [server.block(PAIR, server.ORDER[x], x == "old") for x in ("old", "new")]
    assert [len(b["ms"]) for b in twice] == [4, 4]
    assert server.verdict(twice)["word"] == "ok"


@pytest.mark.parametrize(
    ("asking", "late", "ran", "own"),
    [
        (5_000_000, 0, 0, None),  # this thread waits for a core while it asks the clock
        (0, 9_000_000, 1_000_000, 0.001),  # the server's thread after its last answer
    ],
)
def test_a_short_run_on_a_busy_computer_keeps_a_time_of_its_own(
    monkeypatch: pytest.MonkeyPatch, asking: int, late: int, ran: int, own: float | None
) -> None:
    now = {"here": 0, "ran": 0, "waited": 0}

    class Busy(server.Server):
        def thread(self, con: object) -> tuple[int, int]:
            now["here"] += asking
            return now["ran"], now["waited"]

        def run(self, con: object, sql: str) -> None:
            now["ran"] += ran
            now["waited"] += late

    monkeypatch.setattr(server, "waits", lambda: now["here"])
    got, wall = Busy().timed(None, "")
    assert got == (wall if own is None else own) > 0


@pytest.mark.skipif(
    sys.platform != "linux", reason="the gate reads a thread's waits from Linux"
)
def test_a_statement_in_this_process_is_timed_and_stopped(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = server.SQLite()
    with sqlite3.connect(":memory:") as con:
        short = [engine.timed(con, "SELECT 1") for _ in range(1000)]
        assert min(own for own, _ in short) > 0
        monkeypatch.setattr(server, "LIMIT_S", 0.05)
        with pytest.raises(sqlite3.OperationalError, match="interrupted"):
            engine.timed(
                con,
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c",
            )


def test_a_socket_that_this_process_may_not_use_is_never_chosen(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    for n, cores in enumerate(("0-3", "4-7")):
        (tmp_path / f"node{n}").mkdir()
        (tmp_path / f"node{n}/cpulist").write_text(cores + "\n")
    stat = tmp_path / "stat"  # no core has an idle moment
    stat.write_text("cpu  0 0 0 0\n" + "".join(f"cpu{i} 1 1 1 5\n" for i in range(8)))
    nodes = list(tmp_path.glob("node*/cpulist"))
    monkeypatch.setattr(server.pathlib.Path, "glob", lambda *_: nodes)
    monkeypatch.setattr(server, "open", lambda _: stat.open(), raising=False)
    monkeypatch.setattr(server.time, "sleep", lambda _: None)
    monkeypatch.setattr(
        server.os, "sched_getaffinity", lambda _: {4, 5, 6, 7}, raising=False
    )
    assert server.idler_socket() == {4, 5, 6, 7}


def wheel(at: Path, cli: str) -> Path:
    with zipfile.ZipFile(at, "w") as z:
        z.writestr("pietto/__init__.py", "")
        z.writestr("pietto/cli.py", "import json, pathlib\n" + cli)
    return at


def test_what_was_not_compared_and_a_gate_that_fails_are_no_pass_and_no_slowdown(
    tmp_path: Path,
) -> None:
    says = """
def main(argv):
    if "--project" in argv and REFUSES:
        print(json.dumps({"blockers": [{"code": "PTO", "message": "no such release"}]}))
    else:
        print(json.dumps({"sql": "SELECT 1", "artifacts": [{"name": pathlib.Path(argv[1]).stem, "sql": "SELECT 1"}]}))
"""
    old = wheel(tmp_path / "old.whl", says.replace("REFUSES", "True"))
    new = wheel(tmp_path / "new.whl", says.replace("REFUSES", "False"))
    dead = wheel(tmp_path / "dead.whl", "raise ImportError('this wheel does not load')")

    def called(*wheels: Path) -> tuple[int, str]:
        done = subprocess.run(
            [sys.executable, "-B", str(TOOL / "gate.py"), *map(str, wheels)]
            + ["--out", str(tmp_path / f"out-{wheels[1].stem}")]
            + ["--tasks", "T06,XVAL", "--servers", "duckdb=0,sqlite=0"],
            capture_output=True,
            text=True,
        )
        return done.returncode, done.stdout + done.stderr

    code, said = called(old, new)
    assert code == 2, said
    assert (
        "NOTHING COMPARED: 2\n  postgres project: no program compiles with both wheels\n  mysql project: no program"
        in said
    )
    assert "the old wheel refuses the program: 6\n  postgres project T06 first" in said
    assert "NOT PASSED: 0 pairs" in said
    code, said = called(new, dead)
    assert (code, "CalledProcessError" in said) == (2, True), said
    code, said = called(new, tmp_path / "no.whl")
    assert (code, "holds 0 wheels, not one" in said) == (2, True), said


def test_a_job_names_the_release_of_a_library_and_another_one_is_refused(
    tmp_path: Path,
) -> None:
    pytest.importorskip("duckdb")
    says = """
def main(argv):
    print(json.dumps({"sql": "SELECT N", "artifacts": [{"name": pathlib.Path(argv[1]).stem, "sql": "SELECT N"}]}))
"""
    wheels = [
        wheel(tmp_path / f"{n}.whl", says.replace("SELECT N", f"SELECT {n}"))
        for n in "12"
    ]
    subprocess.run(
        [sys.executable, "-B", str(TOOL / "gate.py"), *map(str, wheels)]
        + ["--out", str(tmp_path / "out"), "--tasks", "T06"]
        + ["--servers", "postgres=0,mysql=0,duckdb=0"]
        + ["--runner", shlex.join([sys.executable, "-c", "pass"])],
        capture_output=True,
    )
    job = json.loads((tmp_path / "out/sqlite1/job.json").read_text())
    assert job["image"] == model.RELEASE["sqlite"]
    for engine in (server.DuckDB(), server.SQLite()):
        with pytest.raises(RuntimeError, match="and the contracts name 0.0.0"):
            engine.start("0.0.0", {})


# What a target does not have today: a relation let in a file, a nested result.
REFUSED = {
    ("A11", "first", "postgres", "file"),
    ("A11", "best", "postgres", "file"),
    ("A08", "best", "sqlite", "file"),
}


def test_every_program_compiles_where_its_target_has_the_language(
    tmp_path: Path,
) -> None:
    releases = {
        k: v["release"] for k, v in json.loads(gate.PINS.read_text())["targets"].items()
    }
    cells = gate.cells(tmp_path, releases)
    assert {c["set"] for c in cells} == set(gate.SETS)
    answers = [(c, gate.sql_of(c)) for c in cells]
    refused = {
        (c["task"], c["set"], c["engine"], c["mode"]): a["refused"]
        for c, a in answers
        if "refused" in a
    }
    assert set(refused) == REFUSED, refused


def test_the_rules_change_the_programs_that_they_are_made_for(tmp_path: Path) -> None:
    """The first row of each event beside an ASOF JOIN, to which a project adds a test of its own,
    and the small orders against an average, whose test has the product of a Decimal."""
    releases = {
        k: v["release"] for k, v in json.loads(gate.PINS.read_text())["targets"].items()
    }
    changed = {
        (cell["task"], cell["engine"], cell["mode"])
        for cell in gate.cells(tmp_path, releases)
        if cell["set"] == "first"
        and cell["task"] in ("A15", "T17")
        and cell["engine"] in ("postgres", "mysql")
        and gate.sql_of(cell)["sql"]
        != gate.sql_of({**cell, "argv": [*cell["argv"], "--rewrite-rules", "off"]})[
            "sql"
        ]
    }
    # MySQL wants an index of the part, which the gate's tables do not declare.
    assert changed == {
        (task, engine, mode)
        for task, engine in (("A15", "postgres"), ("A15", "mysql"), ("T17", "postgres"))
        for mode in ("file", "project")
    }


def test_the_rows_keep_what_the_contracts_say(tmp_path: Path) -> None:
    duckdb = pytest.importorskip("duckdb")
    with duckdb.connect(config={"temp_directory": str(tmp_path)}) as con:
        con.execute(model.MACROS)
        for db in model.DATASETS:
            for table, select in model.rows(db, 0.005).items():
                con.execute(
                    model.create(table, table, "duckdb")
                )  # with its key and NOT NULL
                con.execute(f"INSERT INTO {table} {select}")
                for column, kind, numbers, _ in model.tables(db)[table][1]:
                    if kind in ("Text", "Int"):
                        [least, longest] = con.execute(
                            f"SELECT min({column})::VARCHAR, max(length({column}::VARCHAR)) FROM {table}"
                        ).fetchone()
                        assert least is None or not least.startswith("-"), (
                            table,
                            column,
                        )
                        assert kind == "Int" or longest <= numbers[0], (table, column)


WORK = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < {}) SELECT count(*) AS n FROM c, (SELECT count(*) FROM region)"


def called(at: Path, runner: str, texts: dict[str, tuple[str, str]]) -> dict[str, Any]:
    """What a whole call for SQLite gives for each pair. A runner gets the engine and a directory, and has to run server.py in it."""
    (at / "runner.py").write_text(runner)
    job = {
        "engine": "sqlite",
        "image": sqlite3.sqlite_version,
        "scale": 0.005,
        "seconds": 60,
        "pairs": [
            PAIR | {"name": name, "old": {"sql": old}, "new": {"sql": new}}
            for name, (old, new) in texts.items()
        ],
    }
    command = [sys.executable, "-B", str(at / "runner.py")]
    got = gate.call(print, command, at / "out", "sqlite1", job)
    assert not isinstance(got, str), got
    return {r["name"]: r for r in got}


@pytest.mark.skipif(
    sys.platform != "linux", reason="the gate reads a thread's waits from Linux"
)
def test_a_call_finds_the_slower_text_the_other_rows_and_the_error(
    tmp_path: Path, capfd: pytest.CaptureFixture[str]
) -> None:
    pytest.importorskip("duckdb")
    texts = {
        "equal": (WORK.format(300_000), WORK.format(300_000)),
        "slower": (
            WORK.format(100_000),
            WORK.format(900_000).replace("count(*) AS n", "min(100000, count(*)) AS n"),
        ),
        "rows": (
            "SELECT r_name FROM region ORDER BY 1",
            "SELECT r_name FROM region WHERE r_regionkey > 0 ORDER BY 1",
        ),
        "error": ("SELECT r_name FROM region", "SELECT r_title FROM region"),
    }
    by_name = called(
        tmp_path,
        "import subprocess, sys\nassert sys.argv[1] == 'sqlite'\nsys.exit(subprocess.call([sys.executable, '-B', 'server.py'], cwd=sys.argv[2]))\n",
        texts,
    )
    got = list(by_name.values())
    assert by_name["equal"]["same"] == by_name["slower"]["same"] == "same"
    assert by_name["rows"]["same"] == "DIFFERENT: 5 and 4 rows"
    assert "no such column: r_title" in by_name["error"]["failed"]["new"]
    assert server.verdict(by_name["slower"]["blocks"])["word"] == "slower"
    assert gate.answer(print, tmp_path / "out", got, [], []) == 1
    said = capfd.readouterr().out
    assert "SLOWER by more than 10 % and 20 ms: 1\n  slower x" in said
    assert "--- plan, new:" in said and "SCAN region" in said
    assert gate.answer(print, tmp_path / "out", [by_name["equal"]], [], []) == 0


@pytest.mark.skipif(
    sys.platform != "linux", reason="the gate reads a thread's waits from Linux"
)
def test_a_worker_process_that_dies_costs_its_own_pair_alone(
    tmp_path: Path, capfd: pytest.CaptureFixture[str]
) -> None:
    pytest.importorskip("duckdb")
    # server.py, but the process that has one of two pairs ends, as a computer without memory would end it
    dies = """import os, sys
sys.path.insert(0, sys.argv[2])
import server
check, block = server.check, server.block
def rows(pair):
    return os._exit(9) if pair["name"].endswith("rows") else check(pair)
def times(pair, order, cold):
    return os._exit(9) if pair["name"].endswith("times") else block(pair, order, cold)
server.check, server.block = rows, times
if __name__ == "__main__":
    server.main()
"""
    names = ["dies.for.rows", "dies.for.times", *(f"equal.{n}.first" for n in range(9))]
    text = WORK.format(100_000)
    by_name = called(tmp_path, dies, dict.fromkeys(names, (text, text)))
    lost = {name: r["failed"] for name, r in by_name.items() if r["failed"]}
    assert set(lost) == set(names[:2])
    assert all(f["lost"].startswith("BrokenProcessPool: ") for f in lost.values())
    assert all(r["blocks"] for name, r in by_name.items() if name not in lost)
    assert gate.answer(print, tmp_path / "out", list(by_name.values())) in (1, 2)
    assert "NO RESULTS: 2\n  dies for " in capfd.readouterr().out
