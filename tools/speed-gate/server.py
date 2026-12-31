"""The part of the speed gate that runs beside a database: `python server.py` in a directory that holds this file, model.py,
model/ and job.json. It makes the tables, starts the server that the job names, compares both texts' rows, times them, and
writes results.jsonl, node.txt and, for each slower pair, plans/. gate.py writes the job and reads the answer.

Docker runs PostgreSQL and MySQL from images that are here already (--pull never); DuckDB and SQLite run in this process,
whose libraries must have the releases that the job names.
It needs Linux, duckdb, and for the two servers psycopg and mysql-connector-python."""

import collections
import contextlib
import json
import math
import multiprocessing
import os
import pathlib
import re
import secrets
import shutil
import signal
import sqlite3
import statistics
import subprocess
import sys
import threading
import time
from concurrent.futures import (
    FIRST_COMPLETED,
    ProcessPoolExecutor,
    ThreadPoolExecutor,
    wait,
)
from concurrent.futures.process import BrokenProcessPool
from decimal import Decimal

import model

HERE = pathlib.Path(__file__).resolve().parent
SCALE = {
    "postgres": 0.4,
    "mysql": 0.1,
    "duckdb": 1.0,
    "sqlite": 0.2,
}  # so that most programs run for more than 133 ms, of which 15 % are 20

SLOWER, FLOOR_MS = 1.10, 20  # the rule: slower by more than 10 % and by more than 20 ms
MOST = 12  # blocks of a pair: 24 runs of each text
LIMIT_S = 40  # for one statement


def docker(*args):
    p = subprocess.run(["docker", *map(str, args)], capture_output=True, text=True)
    if p.returncode:
        raise RuntimeError(f"docker {args[0]}: {p.stderr.strip()[-600:]}")
    return p.stdout.strip()


def stage(engine, wanted, scale):
    """DB.db for each dataset: DuckDB files with the tables of `wanted` ({(dataset, design): tables})."""
    import duckdb

    for db in {db for db, _ in wanted}:
        names = set().union(*(ts for (d, _), ts in wanted.items() if d == db))
        with duckdb.connect(
            f"{HERE}/{db}.db",
            config={"temp_directory": f"{HERE}/tmp", "memory_limit": "4GB"},
        ) as con:
            con.execute(model.MACROS)
            for table, select in model.rows(db, scale).items():
                if table in names:
                    con.execute(model.create(table, table, "duckdb", "bare"))
                    con.execute(f"INSERT INTO {table} {select}")
                    if engine in ("postgres", "mysql"):
                        (HERE / "load").mkdir(exist_ok=True)
                        con.execute(
                            f"COPY {table} TO '{HERE}/load/{table}.tsv' (FORMAT csv, HEADER false, DELIMITER '\t', NULLSTR '\\N', QUOTE '', ESCAPE '')"
                        )


def waits():
    """How long this thread has been ready to run and had no core, in ns."""
    return int(pathlib.Path("/proc/thread-self/schedstat").read_text().split()[1])


class Engine:
    """thread(con) says of the thread that works for the session how long it has run and waited for a core, in ns."""

    def timed(self, con, sql):
        """(own time, wall time): own is without the waits for a core, so that a busy machine does no harm. The working thread's
        own running time bounds it from below: two threads can wait at once, and that one also after its last answer."""
        ran, waited = self.thread(con)
        began, here = time.perf_counter(), waits()
        self.run(con, sql)
        here = waits() - here  # before thread() waits for its answer
        wall = time.perf_counter() - began
        now_ran, now_waited = self.thread(con)
        own = max(wall - (now_waited - waited + here) / 1e9, (now_ran - ran) / 1e9)
        return own, wall


class Server(Engine):
    """PostgreSQL or MySQL in a container; a worker process opens its own session for each database."""

    def start(self, image, wanted):
        subprocess.run(["chmod", "-R", "a+rX", HERE / "load"], check=True)
        self.box, self.password = (
            f"speed-gate-{secrets.token_hex(4)}",
            secrets.token_hex(16),
        )
        self.up(image)
        for _ in range(360):
            try:
                self.open(None).close()
                break
            except self.driver().Error:
                time.sleep(0.5)
        else:
            raise RuntimeError(
                "the server does not answer: "
                + docker("logs", "--tail", "20", self.box)
            )
        for (db, design), names in wanted.items():
            self.load(named(db, design), design, names)

    def stop(self):
        if hasattr(self, "box"):
            subprocess.run(["docker", "rm", "-f", self.box], capture_output=True)

    def clock(self, con, status):
        """The session's thread in the server, by its entry in the container's /proc: a shell there reads it on request."""
        ask = f"while read x; do cat /proc/{status}/schedstat || echo; done"
        con.clock = subprocess.Popen(
            ["docker", "exec", "-i", self.box, "sh", "-c", ask],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )
        self.thread(con)
        return con

    def thread(self, con):
        con.clock.stdin.write("\n")
        con.clock.stdin.flush()
        ran, waited, _ = con.clock.stdout.readline().split()
        return int(ran), int(waited)

    def gone(self, con):
        """Has this session ended? A text that the server refuses or stops leaves it."""
        try:
            self.rows(con, "SELECT 1")
        except self.driver().Error:
            return True
        return False

    def close(self, con):
        con.clock.kill()
        con.close()


class Postgres(Server):
    def driver(self):
        import psycopg

        return psycopg

    def up(self, image):
        os.environ["POSTGRES_PASSWORD"] = self.password
        settings = (
            "fsync=off",
            "synchronous_commit=off",
            "full_page_writes=off",
            "shared_buffers=2GB",
            "work_mem=64MB",
            "max_parallel_workers_per_gather=0",
            "autovacuum=off",
        )  # a late ANALYZE would change plans between two runs
        docker(
            "run",
            "-d",
            "--rm",
            "--pull",
            "never",
            "--name",
            self.box,
            "-e",
            "POSTGRES_PASSWORD",
            "-e",
            "POSTGRES_INITDB_ARGS=--locale=C --encoding=UTF8",
            "-p",
            "127.0.0.1::5432",
            "-v",
            f"{HERE}/load:/load:ro",
            "--shm-size",
            "1g",
            image,
            *(x for s in settings for x in ("-c", s)),
        )
        self.port = int(
            docker("port", self.box, "5432/tcp").splitlines()[0].rsplit(":", 1)[1]
        )

    def open(self, db):
        return self.driver().connect(
            host="127.0.0.1",
            port=self.port,
            user="postgres",
            password=self.password,
            dbname=db or "postgres",
            connect_timeout=5,
            autocommit=True,
            prepare_threshold=None,
        )  # else a sixth run of a text keeps an older plan

    def load(self, db, design, names):
        with self.open(None) as con:
            con.execute(f"CREATE DATABASE {db}")
        with self.open(db) as con:
            for t in names:
                con.execute(model.create(t, t, "postgres", design))
                con.execute(f"COPY {t} FROM '/load/{t}.tsv'")
                for columns in model.indexes(t, design):
                    con.execute(f"CREATE INDEX ON {t} ({columns})")
            late = {t: rows for t, rows in model.LATE.items() if t in names}
            for t, rows in late.items():
                con.execute(f"CREATE TABLE late_{t} AS SELECT * FROM {t} WHERE {rows}")
                con.execute(f"DELETE FROM {t} WHERE {rows}")
            con.execute("VACUUM (ANALYZE)")
            for t in late:
                con.execute(f"INSERT INTO {t} SELECT * FROM late_{t}")
            con.execute("CHECKPOINT")

    def session(self, db):
        con = self.open(db)
        con.execute(f"SET statement_timeout = '{LIMIT_S}s'")
        return self.clock(con, con.execute("SELECT pg_backend_pid()").fetchone()[0])

    def run(self, con, sql):
        con.execute(
            sql
        )  # the whole result is here then, not yet made into Python values

    def rows(self, con, sql):
        return con.execute(sql).fetchall()

    def plan(self, con, sql):
        return "\n".join(
            r[0]
            for r in con.execute("EXPLAIN (ANALYZE, BUFFERS OFF) " + sql).fetchall()
        )


class MySQL(Server):
    def driver(self):
        import mysql.connector

        return mysql.connector

    def up(self, image):
        os.environ |= {"MYSQL_ROOT_PASSWORD": self.password, "MYSQL_ROOT_HOST": "%"}
        docker(
            "run",
            "-d",
            "--rm",
            "--pull",
            "never",
            "--name",
            self.box,
            "-e",
            "MYSQL_ROOT_PASSWORD",
            "-e",
            "MYSQL_ROOT_HOST",
            "-p",
            "127.0.0.1::3306",
            "-v",
            f"{HERE}/load:/load:ro",
            image,
            "--character-set-server=utf8mb4",
            "--collation-server=utf8mb4_0900_bin",
            "--secure-file-priv=/load",
            "--skip-log-bin",
            "--innodb-flush-log-at-trx-commit=0",
            "--innodb-buffer-pool-size=1G",
            "--innodb-stats-auto-recalc=OFF",
        )
        self.port = int(
            docker("port", self.box, "3306/tcp").splitlines()[0].rsplit(":", 1)[1]
        )

    def open(self, db):
        return self.driver().connect(
            host="127.0.0.1",
            port=self.port,
            user="root",
            password=self.password,
            connection_timeout=5,
            autocommit=True,
            **({"database": db} if db else {}),
        )

    def do(self, sql):
        with contextlib.closing(self.open(None)) as con:
            self.rows(con, sql)

    def load(self, db, design, names):
        def one(t):
            self.do(model.create(t, f"{db}.{t}", "mysql", design))
            self.do(
                f"LOAD DATA INFILE '/load/{t}.tsv' INTO TABLE {db}.{t} CHARACTER SET utf8mb4"
            )
            for n, columns in enumerate(model.indexes(t, design)):
                self.do(f"CREATE INDEX ix_{n} ON {db}.{t} ({columns})")
            self.do(f"ANALYZE TABLE {db}.{t}")

        self.do(f"CREATE DATABASE {db}")
        with ThreadPoolExecutor(6) as pool:
            list(pool.map(one, names))

    def session(self, db):
        con = self.open(db)
        self.rows(con, f"SET SESSION max_execution_time = {LIMIT_S * 1000}")
        [[thread]] = self.rows(
            con,
            "SELECT THREAD_OS_ID FROM performance_schema.threads WHERE PROCESSLIST_ID = CONNECTION_ID()",
        )
        return self.clock(con, f"1/task/{thread}")

    def run(self, con, sql):
        cur = con.cursor(raw=True, buffered=True)
        cur.execute(sql)
        cur.close()

    def rows(self, con, sql):
        cur = con.cursor()
        cur.execute(sql)
        return cur.fetchall() if cur.with_rows else []

    def plan(self, con, sql):
        return "\n".join(str(r[0]) for r in self.rows(con, "EXPLAIN ANALYZE " + sql))


class InProcess(Engine):
    """DuckDB or SQLite: a file that each worker process opens for itself, and works on in the thread that asks."""

    def accept(self, found, release):
        """The job names the library's release as it names a server's image: another one chooses other plans."""
        if found != release:
            raise RuntimeError(
                f"this Python has {type(self).__name__} {found}, and the contracts name {release}"
            )

    def stop(self):
        pass

    def gone(self, con):
        return False

    def close(self, con):
        con.close()

    def thread(self, con):
        return time.thread_time_ns(), 0  # what it waits is in waits()

    def timed(self, con, sql):
        # inside the limit, so that its timer's start and end are not timed
        timed = super().timed
        return self.limited(con, lambda: timed(con, sql))

    def limited(self, con, work):
        timer = threading.Timer(LIMIT_S, con.interrupt)
        timer.start()
        try:
            return work()
        finally:
            timer.cancel()


class DuckDB(InProcess):
    def start(self, release, wanted):
        import duckdb

        self.accept(duckdb.__version__, release)  # stage() made its files

    def session(self, db):
        import duckdb

        # With four threads the ratio of a text to itself errs by 9 % in one block, with one by 3 %.
        return duckdb.connect(
            f"{HERE}/{db}.db",
            read_only=True,
            config={
                "threads": 1,
                "memory_limit": "8GB",
                "temp_directory": f"{HERE}/tmp",
            },
        )

    def run(self, con, sql):
        con.sql(sql).to_arrow_table()

    def rows(self, con, sql):
        return self.limited(con, lambda: con.execute(sql).fetchall())

    def plan(self, con, sql):
        return self.limited(
            con, lambda: con.execute("EXPLAIN ANALYZE " + sql).fetchall()[-1][1]
        )


class SQLite(InProcess):
    def start(self, release, wanted):
        import duckdb

        self.accept(sqlite3.sqlite_version, release)
        shown = {
            "Decimal": "CAST({} AS DOUBLE)",
            "Date": "CAST({} AS VARCHAR)",
            "Timestamp": "strftime({}, '%Y-%m-%d %H:%M:%S.%f')",
        }
        for (db, _), names in wanted.items():
            with (
                contextlib.closing(sqlite3.connect(f"{HERE}/{db}.sqlite")) as con,
                duckdb.connect(f"{HERE}/{db}.db", read_only=True) as made,
            ):
                con.execute("PRAGMA journal_mode = OFF")
                for t in names:
                    columns = model.tables(db)[t][1]
                    con.execute(model.create(t, t, "sqlite") + " STRICT")
                    got = made.execute(
                        f"SELECT {', '.join(shown.get(kind, '{}').format(c) for c, kind, *_ in columns)} FROM {t}"
                    )
                    while part := got.fetchmany(50_000):
                        con.executemany(
                            f"INSERT INTO {t} VALUES ({', '.join('?' * len(columns))})",
                            part,
                        )
                    for n, indexed in enumerate(model.indexes(t)):
                        con.execute(f"CREATE INDEX ix_{t}_{n} ON {t} ({indexed})")
                con.commit()
                con.execute("ANALYZE")

    def session(self, db):
        return sqlite3.connect(f"file:{HERE}/{db}.sqlite?mode=ro&immutable=1", uri=True)

    def run(self, con, sql):
        con.execute(sql).fetchall()

    def rows(self, con, sql):
        return self.limited(con, lambda: con.execute(sql).fetchall())

    def plan(self, con, sql):
        depth, lines = {0: -1}, []
        for i, parent, _, text in con.execute("EXPLAIN QUERY PLAN " + sql):
            depth[i] = depth.get(parent, -1) + 1
            lines.append("  " * depth[i] + text)
        return "\n".join(lines)


ENGINES = {"postgres": Postgres, "mysql": MySQL, "duckdb": DuckDB, "sqlite": SQLite}


def named(db, design):
    return f"{db}_{design}" if design else db


# ---- rows, times and plans, in worker processes ----


def worker(engine):
    global ENGINE, CON
    ENGINE, CON = engine, {}


def session(pair, side):
    """This worker process's own session of the pair's database."""
    db = named(pair["db"], pair["design"])
    if db not in CON:
        CON[db] = ENGINE.session(db)
    for view in pair[side].get("views", ()):
        CON[db].execute(view)
    return CON[db]


class Lost(Exception):
    """The server or this session of it is gone, which says nothing about the text."""


def words(e):
    return " ".join(f"{type(e).__name__}: {e}".split())[:300]


def attempt(pair, side, work):
    """(what WORK gives, None) or (None, the engine's error); a session that failed is not used again."""
    try:
        return work(session(pair, side), pair[side]["sql"]), None
    except Exception as e:  # the engine's own words, whatever its driver calls them
        db = named(pair["db"], pair["design"])
        gone = db not in CON or ENGINE.gone(CON[db])
        # what ended one session of a process has most likely ended them all
        for one in list(CON) if gone else [db]:
            with contextlib.suppress(Exception):
                ENGINE.close(CON.pop(one))
        if gone:
            time.sleep(2)  # a server that comes back needs a moment
            raise Lost("the server or the session is gone: " + words(e)) from None
        return None, words(e)


def check(pair):
    """The first run of both texts, not timed: do they give the same rows?"""
    began, got, failed = time.time(), {}, {}
    for side in ("old", "new"):
        got[side], failed[side] = attempt(pair, side, ENGINE.rows)
    return {
        "rows": None if got["new"] is None else len(got["new"]),
        "failed": {s: f for s, f in failed.items() if f},
        "s": round(time.time() - began, 3),
        "same": compared(got["old"], got["new"]) if not any(failed.values()) else None,
    }


def compared(a, b):
    """same; order: other order; close: equal but for the places of a rounded Decimal or a Float's last digits; or what differs."""
    if a == b:
        return "same"
    if len(a) != len(b):
        return f"DIFFERENT: {len(a)} and {len(b)} rows"
    if len(a[0]) != len(b[0]):
        return f"DIFFERENT: {len(a[0])} and {len(b[0])} columns"
    a, b = (
        [
            tuple(repr(v) if isinstance(v, (list, dict, bytearray)) else v for v in r)
            for r in rows
        ]
        for rows in (a, b)
    )  # nested values are not hashable
    if collections.Counter(a) == collections.Counter(b):
        return "order"
    columns = list(zip(zip(*a), zip(*b)))
    exact = [
        c
        for c, (x, y) in enumerate(columns)
        if collections.Counter(x) == collections.Counter(y)
    ]
    rest = [c for c in range(len(columns)) if c not in exact]
    for c in rest:
        if not all(
            v is None or isinstance(v, (int, float, Decimal))
            for side in columns[c]
            for v in side
        ):
            return f"DIFFERENT values in column {c + 1}"

    def key(r):
        return [(r[c] is None, str(r[c])) for c in exact], [
            (r[c] is None, float(r[c] or 0)) for c in rest
        ]

    for x, y in zip(sorted(a, key=key), sorted(b, key=key)):
        if [str(x[c]) for c in exact] != [str(y[c]) for c in exact]:
            return "DIFFERENT rows"
        for c in rest:
            if not near(x[c], y[c]):
                return f"DIFFERENT: {x[c]} and {y[c]} in column {c + 1}"
    return "close"


def near(x, y):
    if x is None or y is None or x == y:
        return x is y or x == y
    if isinstance(x, float) or isinstance(y, float):
        return math.isclose(x, y, rel_tol=1e-9) or x != x and y != y
    if not (isinstance(x, Decimal) and isinstance(y, Decimal)):
        return False
    places = sorted((-x.as_tuple().exponent, -y.as_tuple().exponent))
    # one average, rounded or cut to other places; what has the same places is exact
    return 4 <= places[0] < places[1] and abs(x - y) < Decimal(1).scaleb(-places[0])


def block(pair, order, cold):
    """Four timed runs on one connection, in ms, or the engine's error: most likely the limit for one statement."""
    ms = []
    for side in ("old",) * cold + order:
        timed, failed = attempt(pair, side, ENGINE.timed)
        if failed:
            return {"failed": {"timing": failed}}
        # the rule takes logarithms, and a time that is rounded to 0 has none
        ms.append([max(round(x * 1000, 3), 0.01) for x in timed])
    own, wall = zip(*ms[cold:])
    return {"first": order[0], "ms": own, "wall": wall}


def plans(pair):
    return {
        side: got if failed is None else failed
        for side in ("old", "new")
        for got, failed in [attempt(pair, side, ENGINE.plan)]
    }


class Workers:
    """N worker processes, each a pool of its own: one that dies costs the pair that it has, and another takes its place."""

    def __init__(self, n, engine):
        self.engine = engine
        self.free = [self.new() for _ in range(n)]

    def new(self):
        return ProcessPoolExecutor(
            1,
            mp_context=multiprocessing.get_context("spawn"),
            initializer=worker,
            initargs=(self.engine,),
        )

    def each(self, queue, call, until=math.inf):
        """(i, the answer to CALL(i)) for each i of QUEUE as it comes; no call starts after UNTIL, and the caller may add to QUEUE."""
        running = {}
        while True:
            while queue and self.free and time.time() < until:
                i, pool = queue.popleft(), self.free.pop()
                try:
                    future = pool.submit(*call(i))
                except BrokenProcessPool:  # its process has died
                    pool = self.new()
                    future = pool.submit(*call(i))
                running[future] = i, pool
            if not running:
                return
            for future in wait(running, return_when=FIRST_COMPLETED)[0]:
                i, pool = running.pop(future)
                self.free.append(pool)
                if (e := future.exception()) is None:
                    yield i, future.result()
                else:
                    said = str(e) if isinstance(e, Lost) else words(e)
                    yield i, {"failed": {"lost": said}}


# ---- the rule ----

ORDER = {"old": ("old", "new", "new", "old"), "new": ("new", "old", "old", "new")}
NOISE, WEIGHT = (
    0.02,
    6,
)  # the standard deviation of one block's log ratio as measured on a busy cluster, counted like WEIGHT blocks seen


def verdict(blocks):
    """The ratio new/old, its 99 % interval, both medians in ms, and slower, ok or None while it is uncertain.

    Each block gives one log ratio, free of the machine's slow drift; the interval is Student's, with the spread of these ratios
    pooled with the usual one, since two or three blocks alone would tell nothing about it. For the same reason only a text that is
    slower by half (exp(0.4)) is so after fewer than four: on a computer with too few cores one block can err by 13 %."""
    logs, runs = [], {"old": [], "new": []}
    for k in blocks:
        a, b, c, d = map(math.log, k["ms"])
        logs.append((b + c - a - d) / 2 * (1 if k["first"] == "old" else -1))
        for side, x in zip(ORDER[k["first"]], k["ms"]):
            runs[side].append(x)
    n, mean = len(logs), statistics.fmean(logs)
    free = WEIGHT + n - 1
    z = 2.5758  # Student's 99.5 % quantile from the normal one, right to 1 % from five degrees of freedom on
    t = z + (z**3 + z) / (4 * free) + (5 * z**5 + 16 * z**3 + 3 * z) / (96 * free**2)
    half = t * math.sqrt(
        (WEIGHT * NOISE**2 + sum((x - mean) ** 2 for x in logs)) / free / n
    )
    old, new = statistics.median(runs["old"]), statistics.median(runs["new"])
    limit = math.log(SLOWER)
    over = mean > limit and old * math.expm1(mean) > FLOOR_MS
    if n < 2:
        word = None
    elif mean + half < limit or old * math.expm1(mean + half) < FLOOR_MS:
        word = "ok"
    elif over and mean - half > (limit if n > 3 else 0.4) or half < 0.03 or n >= MOST:
        word = "slower" if over else "ok"
    else:
        word = None
    return {
        "ratio": math.exp(mean),
        "low": math.exp(mean - half),
        "high": math.exp(mean + half),
        "old": old,
        "new": new,
        "blocks": n,
        "word": word,
    }


# ---- the job ----


def idler_socket():
    """The cores of the NUMA node that was idle for longer during a second."""

    def idle():
        return {
            int(x[0][3:]): int(x[4])
            for line in open("/proc/stat")
            if re.match(r"cpu\d", line)
            for x in [line.split()]
        }

    before = idle()
    time.sleep(1)
    after, nodes = idle(), [os.sched_getaffinity(0)]
    for f in pathlib.Path("/sys/devices/system/node").glob("node[0-9]*/cpulist"):
        cores = {
            c
            for part in f.read_text().strip().split(",")
            for a, _, b in [part.partition("-")]
            for c in range(int(a), int(b or a) + 1)
        }
        if cores & nodes[0]:  # this process may have been kept to one of them
            nodes.append(cores & nodes[0])
    return max(
        nodes[1:] or nodes, key=lambda cores: sum(after[c] - before[c] for c in cores)
    )


def main():
    signal.signal(
        signal.SIGTERM, lambda *_: sys.exit(143)
    )  # so that the server ends too
    began = time.time()
    job = json.loads((HERE / "job.json").read_text())
    pairs, engine, said = job["pairs"], ENGINES[job["engine"]](), []

    def say(*x):
        said.append(f"{time.time() - began:.0f} s " + " ".join(map(str, x)))
        print(said[-1], flush=True)

    cores = idler_socket()
    os.sched_setaffinity(
        0, cores
    )  # and with it whatever starts from here: a session that changes the socket reads far memory
    workers = max(
        1, min(8, len(cores) // 2)
    )  # eight are no noisier than four on twenty cores
    say(
        f"{len(pairs)} pairs, {workers} at a time on cores {min(cores)} to {max(cores)}, load {os.getloadavg()[0]:.0f}"
    )
    seen = [{"failed": {}, "s": 0, "blocks": []} for _ in pairs]
    wanted = collections.defaultdict(set)
    for p in pairs:
        text = " ".join(
            x
            for side in ("old", "new")
            for x in (p[side]["sql"], *p[side].get("views", ()))
        )
        wanted[p["db"], p["design"]] |= {
            t for t in model.tables(p["db"]) if re.search(rf"\b{t}\b", text)
        }
        if p["design"] and job["engine"] == "mysql":  # its texts name the database
            for side in ("old", "new"):
                p[side]["sql"] = p[side]["sql"].replace(
                    f"`{p['db']}`.", f"`{named(p['db'], p['design'])}`."
                )
    try:
        stage(job["engine"], wanted, job["scale"] or SCALE[job["engine"]])
        engine.start(job["image"], wanted)
        say("loaded")
        crew, until = Workers(workers, engine), began + job["seconds"]
        todo = collections.deque(range(len(pairs)))
        for i, found in crew.each(todo, lambda i: (check, pairs[i]), until):
            seen[i] |= found
        say(f"rows compared, load {os.getloadavg()[0]:.0f}")
        queue = collections.deque(
            sorted(
                (i for i, r in enumerate(seen) if not r["failed"]),
                key=lambda i: -seen[i]["s"],
            )
        )  # the longest first

        def next_block(i):
            n = len(seen[i]["blocks"])
            # DuckDB keeps what it read in the process: the first of four runs would be the slowest
            cold = job["engine"] == "duckdb" and not n
            return block, pairs[i], ORDER["new" if n % 2 else "old"], cold

        for i, found in crew.each(queue, next_block, until):
            if "failed" in found:
                seen[i] |= found
                continue
            seen[i]["blocks"].append(found)
            if verdict(seen[i]["blocks"])["word"] is None:
                queue.appendleft(i)
        say(f"timed, load {os.getloadavg()[0]:.0f}")
        slow = [
            i
            for i, r in enumerate(seen)
            if r["blocks"] and verdict(r["blocks"])["word"] == "slower"
        ]
        (HERE / "plans").mkdir()
        for i, two in crew.each(collections.deque(slow), lambda i: (plans, pairs[i])):
            for side in two.keys() - {"failed"}:
                at = HERE / "plans" / f"{pairs[i]['name']}.{side}"
                at.with_name(at.name + ".txt").write_text(two[side].strip("\n") + "\n")
                at.with_name(at.name + ".sql").write_text(pairs[i][side]["sql"] + "\n")
        say(f"{len(slow)} pairs of plans")
        (HERE / "node.txt").write_text("; ".join(said))
        (HERE / "results.jsonl").write_text(
            "".join(
                json.dumps({"name": p["name"], **r}) + "\n" for p, r in zip(pairs, seen)
            )
        )
    finally:
        engine.stop()
        for f in (*HERE.glob("*.db"), *HERE.glob("*.sqlite")):
            f.unlink()
        for d in ("load", "tmp"):
            shutil.rmtree(HERE / d, ignore_errors=True)


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        print(f"server.py: {type(e).__name__}: {' '.join(str(e).split())}", flush=True)
        raise
