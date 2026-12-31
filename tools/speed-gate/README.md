# Speed gate: does a change make the emitted SQL slower?

`gate.py` compiles the programs beside it with two wheels, for PostgreSQL,
MySQL, DuckDB and SQLite, as files and as projects. It times the pairs whose
SQL differs and shows both plans of each program that became slower. Run it for
a change that touches emitted SQL, on the wheel of the change and the wheel of
the commit that it stands on.

It needs no credential and no network. Its tables are made on the spot from
fixed hashes. They have TPC-H's columns and, where a program depends on them,
its published distributions, but they are not `dbgen`'s: no time here is a
TPC-H result.

## Run it

On Linux, with Docker for the two servers. The wheels need not be installed:

```bash
uv sync --locked --no-install-project --group engine-oracle --extra execute-duckdb
.venv/bin/python tools/speed-gate/gate.py OLD.whl NEW.whl --out /tmp/speed
```

- The servers' images are those of `tests/phase66_target_pins.json`. They must
  be here already; the gate never pulls one.
- DuckDB and SQLite are the libraries of this Python, in the releases that
  `model.py` names, since another one chooses other plans. The CPython that uv
  installs can hold an older SQLite. [The development guide](../../docs/development.md#sqlite-target-validation)
  says how to build and load the right one. Without it, leave SQLite out.
- On one computer the four engines run one after another. `--servers
  duckdb=0,sqlite=0` leaves engines out, `--tasks A15,XPAGE` takes only these
  programs, and `--minutes 5` bounds the time on each server (10 without it).
- A small computer can take smaller tables: `--scale 0.05`. Differences below
  20 ms do not count, so smaller tables find less.
- `--all` also times the pairs whose SQL is the same. The answer must be PASS;
  anything else says how far this computer errs.

**On other machines.** `--runner COMMAND` runs the part beside the server
elsewhere, all engines at the same time, and `--servers postgres=2` splits the
pairs of an engine over two servers. The gate calls `COMMAND ENGINE DIR` for
each server. The command runs `python server.py` in a copy of `DIR` on a machine
that has `duckdb`, `pyarrow`, `psycopg`, `mysql-connector-python`, and a
`docker` with the image that `job.json` names; for DuckDB and SQLite it names
the release of the library. The command brings `results.jsonl`,
`node.txt` and `plans/` back into `DIR`.

## Read the answer

| Exit | Meaning | What to do |
| --- | --- | --- |
| 0 | PASS | |
| 1 | SLOWER, by more than 10 % and more than 20 ms | read the two plans; repair the text, or say why it must be so |
| 1 | OTHER ROWS, FAILS NOW, REFUSED NOW | an error, or a change that you meant: say which |
| 2 | NO RESULTS of a server | it or its machine failed: read the log that the line names |
| 2 | NO RESULTS of a pair | the server or a worker process ended while it ran: run it again with `--tasks`; if it alone ends the server too, look at its texts |
| 2 | NOTHING COMPARED | no program of this engine and mode compiles with both wheels: take an old wheel that accepts the pinned release; or the engine finished none of the old texts: take smaller tables |
| 2 | an error message | the gate itself failed, or was called wrongly |
| 3 | UNDECIDED | the time was over: run these programs again with `--tasks`; the ratio beside a name is what was seen so far |

The lowest of these exit codes that applies is the one you get, so read the
lists too: with exit 1 a server can still have given no results.

Four lists do not fail the gate. "Slower by more than 10 %, but by less than
20 ms" becomes a slowdown on a larger table. "The same rows in another order" is
an error if the program orders its rows completely. The two lists "not compared"
name programs that only the new wheel compiles, and pairs whose old text the
engine refused or did not finish.

```text
mysql file A04 first     2.165  2.065 .. 2.269     1911     4120     2    same      SLOWER
```

This line names the engine, file or project, the program, its set, and for the
set `worst` the design of the tables. Then come the ratio new/old with its 99 %
interval, both medians in ms, the blocks of four runs, and the rows (`same`, or
`close` for averages rounded to other places and the last digits of a Float;
Ints, and Decimals with the same places, must be equal).

## How it measures

- A pair runs once for its rows. Then it runs in blocks of four on one
  connection: old new new old, next time new old old new. A block gives one
  ratio, which a slow drift of the machine does not touch.
- The times are *own* times: the wall time without the time in which the
  session's thread was ready to run and had no core, but never less than that
  thread has run. Do not quote them as wall times. On cluster nodes with loads
  up to six times their cores one block erred by 1 to 3 %; on a desktop with
  twice as many tasks as cores by 13 %, and there `--all` can find a slowdown
  that is none. Repeat such a pair with `--tasks` when the computer is quiet.
- A pair stops when the interval of its ratio lies on one side of 1.10, when it
  is narrower than 3 % to each side, or after 12 blocks; a slowdown of less than
  one half needs at least four blocks.
- TPC-H's tables have scale 0.4 on PostgreSQL, 0.1 on MySQL, 1 on DuckDB and
  0.2 on SQLite, so that 10 % are more than 20 ms for most programs.

## The programs

| Set | What it holds |
| --- | --- |
| `first` | the 38 questions of the comparison (22 of TPC-H, 16 of a shop) as 0.2.7 could write them; those that no release accepts any more are gone |
| `best`, `other` | the same questions as the language allows them now, and a second way for six |
| `worst` | programs that a rewrite made slower while it was designed or checked |

`worst` runs on PostgreSQL and MySQL over three designs of the tables: with keys
and indexes, with the declared keys alone (`keys`), and with neither (`bare`).

| Program | Why a plausible rewrite loses on it |
| --- | --- |
| XPAGE, XLAST | a page of ten rows in the order of the key: a server can stop early, unless it has to compute something for every row first |
| XTOP | the first ten by a total, where every group counts |
| XTOTAL | nearly as many groups as rows beside their total: a window over all of them stores each once more |
| XVAL | a relation that is read for each outer row |
| XBIG | the partner of a JOIN is larger than the grouped table |
| XUNREAD | rows with a number that nothing reads: a server leaves it out, and any work for its partitions is lost |
| XSMALL, XRECENT | a table of 25 rows, or the first rows of a large one, beside a large partner that the reader tests: where no index answers the partner's key, the server reads all of it |
| XONCORR | tests that say the same thing: PostgreSQL multiplies their shares and expects one row where 20,000 come |
| XONPAGE | the first ten users with the total of their purchases, tested in the aggregate: PostgreSQL looks up the events of ten users, and reads all of them once where the test stands in the JOIN |
| XONDAY (MySQL) | the visits of each day that are done: `visits` has an index on the status and none on the day, so where the test stands plain in the JOIN, MySQL reads the rows of the status by it again for each day |
| XONTODAY | the visits of the newest day for each city: the day's rows came after PostgreSQL's last `ANALYZE`, so of a plain test it expects one row, and compares all of them with each person |
| XRANGE | a table beside itself by a key and `<`, both with an index: where the statement hides the key alone, MySQL searches the other index for every row |
| XONE, XLIST | a few rows of a table beside itself, which one row of an `any` or a list names: where the statement hides the key, MySQL reads the table whole; where it leaves `<` plain and no index has the key, it searches another for each row |
| XEXTR | several running `min` and `max` calls over partitions of ten rows: where each has a window of its own on MySQL, each costs a sort |
| XTIES | pairs of a `min` and a `max` over two windows with ties and partitions of ten rows: where each call sorts by its value, or a second window looks at the rows that tie beside the first, MySQL takes several times as long |
| XFULL | a FULL JOIN whose lone rows a condition drops, behind a LEFT JOIN: MySQL stores the rows of its UNION ALL, but merges an ordinary JOIN and then can join the two tables as a product |
| XKEY, XGROUP | the reader compares a key of the groups with a constant: a server takes that below them, unless it stores the groups; MySQL can still read the whole table in the order of the other key |
| XSINCE | the same with the last month of the days |
| XOWN | one key by the filter of another input: a second read of the table cannot use it |
| XMOST, XBOUND | a test inside an `any` that most rows meet, a bound of a list among them: where the statement leaves the key plain, or in XMOST the test of the primary key, MySQL starts at those rows and looks the others of each key up |
| A15, T17, T20 | tests that keep every row, so that all added work is lost |

To add a program, put `NAME.pietto` with a query `name` into a set. It reads the
sources of one dataset in `model/`. `NAME.sqlite.pietto` is its text for SQLite
alone, and so on.

## Limits

- DuckDB has one thread and PostgreSQL no parallel workers: a text that only
  loses parallelism passes.
- Everything is in memory. The rows are compared on this data only; the gate is
  no differential test.
- Both wheels must accept the releases that the pins and `model.py` name. If one
  does not, as 0.2.9 does not accept SQLite 3.53.2, its projects have nothing to
  compare and the exit is 2.
