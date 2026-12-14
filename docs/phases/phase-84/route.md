# Phase84 route — packages fetched by pin, and the dbt and Cube export

Phase84 owns the Phase 84 row of the [roadmap](../../roadmap.md) as its
Gate 1 shaped it: an absent dependency package arrives by its exact pin,
from a local folder or over HTTPS, and is verified before any byte is
written (`pietto fetch`, the package stream and the manifest key
`source`); and a one-way export of verified project SQL to dbt models and
thin Cube models. It adds no registry, solver, signing or cache; diamonds
stay Phase85's. Compile layers contain and call no network code.

## Gate 0

Integration starts from `main` at `b00496febb664d3fa96660d884528dd125fbd557`,
tree `da3db39c20f1513d75f95a4a49f24cf987e5c393`. The remote head matched.
Natural CI run `49067823080` passed. The integration checkout started
clean. The earlier Phase84 midpoint read run `48997922199` as WATCH with
insufficient evidence for a scheduling change. No new health observation
is inferred from a green run.

The batch uses [native validation](../../development.md#native-validation),
one acquisition review per line, one combined tree for Gate 2 and one
natural push run. The owner's December 13 instruction authorizes a
fast-forward after Gate 2 and excludes a release.

The midpoint profiled ten slow tests on the native install. Git subprocesses
dominated nine of them. The observed 26.3-minute CI run ended on the
Windows execution shard. Its timing alone warrants no placement change.
The package example acquires a fresh directory for each transport and a
separate tampered child. The Rust loopback fixture supplies DNS for the
manifest-source path.

## Gate 1 record

| Id | Rule in this route | Slices |
| --- | --- | --- |
| PL.158 (Q1 C) | Fetch reads local folders and `https:` locations, with the optional manifest key `source` naming a stream base; the stream at `<location>/<pin>` is hashed before any byte is decoded | S1–S4 |
| PL.158 (Q2 B, Q3 A) | The export line runs under its own plan; the fetch ledger is `C42/F250/D4,300/S6` under PL.15 | [Budget](#budget) |
| PL.161, P84 N1 A | Following `source` needs `--sources`, which needs `--ca-file`; a `source` names only a DNS name of two or more labels on port 443, with no IP literal, port or single-label name; resolved addresses are not filtered, and the documents say so; a `--from` may also use an IPv4 literal and a port | S1, S3 |
| PL.161, P84 N2 A | No redirect is followed: every 3xx is a refusal | S3 |
| PL.161, P84 export (EQ1 B, EQ2 A, EQ3 B′, EQ4 A, EQ5 A, EQ6 A) | The export line of [its section](#the-export-line) | X slices |
| PL.150; PL.158 (3) | Releases stay `0.2.x`; `0.2.3` is a regression oracle | All |
| Lead (L1–L22) | `source` is a base, hashed before decode; CLI locations first, then sources, and only ENOENT in a held directory, 404 and 410 move on; `pietto-fetch` is a runtime member reached only through `ShellEnd::Fetch`, and `cli::main` refuses `fetch`; the guard is an allowlist plus clippy socket bans that every base and compile root forbids anyone to allow; TLS 1.3 and 1.2, no session resumption; an interrupt removes what the run created and propagates uncaught; fetch's own texts carry no computed digest; `source` is data that only an explicit `pietto fetch --sources` acts on; the alpha lists and `AGENTS.md` name fetch (Q1's approval) | S1–S4 |
| Lead rulings at S2 | `pietto-fetch`'s member edges are exactly `pietto-package`, `pietto-project-base`, `pietto-cli-core`, `pyvalue` and `pietto-project-core` (rule 12); the name rule also refuses the superscript device names, a device stem before spaces or dots, and `< > " \| ? *`, and paths of one package equal under case folding are refused before any write; a later module goes only into a folder this run made and still holds; RG-P84-1 registers the 20 `api.cli` cells that list the subcommands | S2 |

Not in Phase84: a registry or index, version solving, diamonds and the
lockfile (Phase85), signing and publisher identity, a pin command, a
package-qualified module path, a persistent cache, redirects, address
filtering, proxies, credentials, the system trust store, HTTP/2, retries,
`pietto fetch` on Windows, and network use by any other command.

## Acceptance

Each item is checked as true (what a user observes), present (the
material) and connected (the path that runs end to end).

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| J1 | A packed stream's `sha256sum` is the pin; each malformed stream fails at its exact stage, a tampered one at the pin; `source` is accepted and refused per N1 A everywhere | `pietto-package` vectors | `package_pack.py`, `package_digest.py` and the decoder agree in `docs/project-package.md` |
| J2 | Local fetch places absent dependencies, nested mounts included; output is then byte-identical to the hand-vendored tree; every refusal has its exact text and leaves the listing unchanged; races create nothing outside the root; `--sources` without `--ca-file` is a usage error; Windows gives TD5 | `pietto-fetch`, `pietto-cli-core`, `tests/test_project_package_fetch.py` | Narrowed sentences, alpha lists, support matrix, fragments |
| J3 | HTTPS fetch over loopback: every head split and truncation, every refusal stage, 404/410 move on, 3xx refused, TLS refuses a wrong CA or host, deadlines hold against a silent peer and a stuck resolver | `pietto-fetch`; the Python owner on Linux | The architecture sentence; the support matrix's TLS section |
| J4 | `check`, `emit-sql`, `compile_sql` and `compile_query` with a `source` on an absent dependency report `project_resource` and contact nothing; the guard's mutants fail | `tests/test_repo_crate_graph.py`; J2's owner | `scripts/crate_graph.py` rules 10–12, `rust/clippy.toml` |
| J5 | The closing example (pack, fetch by folder and by `source`, check, emit-sql, a tampered child refused) runs as documented | J2's owner | `docs/project-package.md` |

Regression: Gate 2's corpus run moves only RG-P84-1's 20 `api.cli` cells
for the three new commands. The other slices account for their own changes.

## Slices and order

| Slice | Content | Owner |
| --- | --- | --- |
| S0 | Gate 0, records, briefs | lead |
| S1 | Stream decoder and pre-write validation, the stream cap, `source` and its grammar in one function, the occurrence text, vectors, `package_pack.py` | `pietto-package` |
| S2 | The one named `Cargo.lock` commit; local `pietto fetch` (entry, walk, limits, placement and name rules, descriptor-relative create-new writes, cleanup, run-end load, TD5, interrupt); the no-network guard; documents | `pietto-fetch`, `pietto-cli-core`, `pietto-native`, `scripts/` |
| — | The manifest normalizer made linear (S1's finding), its own commit after S2 | `pietto-package` |
| Midpoint | S/H/L/K/Q, CI health, acquisition reserve: a lead stop before any network code | lead |
| S3 | `--ca-file`, resolver, TCP, TLS, the HTTP/1.1 GET, deadlines, the `fetch_transport` texts, `--sources` live, frozen limits, J3, the architecture sentence, the support matrix's TLS section | `pietto-fetch`, `pietto-cli-core`, `pietto-native` |
| S4 | J5, capabilities, roadmap, the version named in the "refuse `source`" sentences, this route, the acquisition review | lead's lane |
| Close | Batch audit with a security round over the transport, the guard and the write path; Gate 2 with native checks; Gate 3; natural CI. This batch excludes a release. | lead |

Each implementation slice is one commit with an independent verification
lane that verifies, mutates the safety checks and does not fix.

## Stop points

1. A member, dependency edge or third-party requirement beyond the Gate 1
   record's five edges, or a `Cargo.lock` change outside the one named
   lock commit.
2. An authored key or JSON member other than `source`; network code
   outside `pietto-fetch`.
3. A redirect, an address filter, a proxy, a credential or a system-root
   path.
4. A cap or deadline below the slowest measured shape.
5. A new fetch kind, or a frozen text changed without a reported table
   edit before Gate 2.
6. Deduplication or resolution (Phase85).
7. A compile-output corpus cell moves.
8. A verifier reports a write outside the root or an unverified byte made
   visible (PL.150 (2)).
9. A ledger figure reaches a ceiling after PL.15.
10. A change of version line, scope, bytes or channel (Q4 A voids).

## Budget

The fetch ledger P84 is `C42/F250/D4,300/S6` under PL.15, opened at Gate
1. C, F and S are booked per lane; verification lanes book inside the
slice they verify, the normalizer inside S2, and the replay onto
`088dc1f1c` inside Close. Planning medians, not caps:

| Slice | C | F | D | S |
| --- | ---: | ---: | ---: | ---: |
| S0 | 2 | 8 | 300 | 0 |
| S1 | 9 | 50 | 800 | 1 |
| S2 | 13 | 80 | 1,350 | 2 |
| S3 | 10 | 65 | 1,100 | 2 |
| S4 | 3 | 22 | 350 | 1 |
| Close (with the release) | 5 | 25 | 400 | 0 |
| **Total** | **42** | **250** | **4,300** | **6** |

The export line has its own ledger (EQ5 A).

## Deferrals

Latest points written "`0.3.0`'s Gate 1" have no calendar bound while
releases stay `0.2.x`.

| Item | Owner | Trigger | Latest point |
| --- | --- | --- | --- |
| Proxies, credentials, the system trust store, other schemes, HTTP/2 | the owner | a named host that needs one | `0.3.0`'s Gate 1 |
| Redirects | the owner | a named user whose host answers only by redirect and whom a download tool plus `--from DIR` cannot serve | `0.3.0`'s Gate 1 |
| Address filtering of sources (N1 C) | the owner | a reported source that reaches an internal host, or a named user | `0.3.0`'s Gate 1 |
| A fuzz harness for the response parser | the lead | a parser defect found outside the enumerated vectors | the next Gate 1 after it |
| `pietto fetch` on Windows; command cells on macOS and Linux aarch64 | the lead | a handle-relative create route at a reviewed `pietto-winfs` FFI site with a `windows.yml` receipt; a receipt on each other platform | `0.3.0`'s Gate 1 |
| Package signing, a signed index, publisher identity, revocation, yank | the owner | a public index, a second independent publisher, or a reported pin substitution | `0.3.0`'s Gate 1 |
| Release attestation or Trusted Publishing | the owner | a named consumer, or the owner reopening PL.153 (3) | `0.3.0`'s Gate 1 |
| A persistent cache or store over packages | the owner (Phase91 if it opens first) | a named consumer of cross-run reuse | `0.3.0`'s Gate 1 |
| Bundle signing; Arrow IPC frame trust | the execution owner | a bundle or frame that crosses a trust boundary | the first Gate 1 that lets one cross |

## The export line

PL.161's export clauses approve `pietto export-dbt` (EQ2 A: alpha,
PostgreSQL 18.6, one output directory, all or nothing,
`require-dbt-version >=1.12.0,<2.0.0`), `order by` and `limit` kept in
the verified SQL with the sort keys in `meta.pietto.order_by` (EQ3 B′),
no data tests in Phase84 (EQ4 A, whose ownership returns with the
completion audit), `pietto export-cube` (EQ6 A: alpha, stdout YAML, no
joins, measures or primary keys). The export budget (EQ5 A) allocates
`C22/F135/D3,350/S3` to dbt and `C13/F80/D1,800/S1` to Cube.

### Slices

| Slice | Content | Owner |
| --- | --- | --- |
| X01 | Paper: census of the emission outcome (source reads, name ranges, final ORDER BY keys and LIMIT), the dbt record with sources, the pin request, the spec page draft | lead (lane) |
| X02 | The batch writer takes a named tree with a completion file written last; batch bytes unchanged | `pietto-cli-text` |
| X05a | Probe on dbt 1.12 in both modes: type spellings, `depends_on`, Jinja in YAML, `meta` and description placement | witness |
| X03 | The exporter, the subcommand, the refusals and their frozen texts, the goldens, the docs, fragment `84-x03` | `pietto-emit`, `pietto-cli-core` |
| X05b | Campaign on dbt 1.12: manifest assertions, builds as views and tables in both modes, row bags, catalog types, negative controls; the receipt | witness; docs commit |
| XRQ | On dbt 1.13's GA: X05b again; a receipt in a docs commit | witness |

### Acceptance

Each item is checked as true, present and connected.

- **84-XA1.** On Linux and Windows, `export-dbt` writes the tree of the
  spec page: per model the depends_on lines, the VERIFIED `sql` byte for
  byte and a final newline; the two YAML files; `dbt_project.yml` last.
  Two runs give identical bytes.
- **84-XA2.** Every refusal R1 to R13 writes nothing, with its frozen kind
  (`dbt_statement` exit 1, `dbt_input` exit 2, `batch_output_limit` for
  the tree limit), its text and its order; existing texts are unchanged.
- **84-XA3.** An ordered statement exports with its order keys in
  `meta.pietto.order_by` and its description; a key outside the output is
  refused.
- **84-XA4.** No compile output moves: in the corpus A/B only the
  `api.cli` cells that list the subcommands move, under a register row the
  lead approved; no PIE code, JSON member, crate, dependency or
  `Cargo.lock` change.
- **84-XA5.** The receipt on dbt 1.12: the parsed manifest as written;
  `dbt build` as views and as tables, in the default mode and under
  `--warn-error`; row bags equal to the VERIFIED SQL's; catalog types equal
  to the declared ones; the negative controls fail where expected. The
  support-matrix cell claims no more than the receipt.
- **84-XA6.** The spec page, the alpha lists, AGENTS.md's sentence, the
  architecture row, the roadmap split, `capabilities.md` and the fragment
  say what the command does; macOS's refusal is witnessed by
  `native_tests`.
- **84-XA7.** Each verification lane's verdict is PASS after its repairs,
  and the batch audit's security round covered the writer, the YAML strings
  and the name, character and data-loss rules (lesson 83-3).

### dbt deferrals

| Item | Owner | Trigger | Latest point |
| --- | --- | --- | --- |
| dbt data tests of every kind (one-field keys and non-null fields first) | the export line, returned to the owner at Phase84's completion audit | Phase87's declared-key work, or a named user | Phase84's completion audit names it |
| An ORDER BY key outside the output | the export owner | a named user | `0.3.0`'s Gate 1 |
| `pg_uuid` columns | the export owner | dbt-postgres registers a `uuid` typecaster, or the owner accepts `--warn-error` failures | `0.3.0`'s Gate 1 |
| `export-dbt` on macOS (with batch `--output DIR`) | the lead | a named macOS user, a writer route with a receipt | `0.3.0`'s Gate 1 |
| `ref()` between exported models | the export owner | a named user slowed by inlined relations, an emitter mode with its proof | `0.3.0`'s Gate 1 |
| MySQL and SQLite export | the export owner | a named user and that dialect's qualification | `0.3.0`'s Gate 1 |
| JSON output or a Python API | the export owner | a named consumer | `0.3.0`'s Gate 1 |
| dbt semantic models (MetricFlow) | the owner of "Measure and metric definitions" | a named MetricFlow team and a D74.12 metrics decision | that owner's Gate 1 |

Standing row: requalification at each dbt Core minor that reaches GA (1.13
next), owned by the lead as export owner, `C1/F6/D200/S0` per minor; a pass
adds a receipt in a documentation commit, a failure goes to the owner and is
repaired in the next `0.2.x`.


### Cube export

C01 checks the Cube Core 1.8 compiler offline on Node 22. C02 adds the
[Cube export](../../spec/cube-export-v1.md) and shares selection, emission,
order and refusal handling with dbt. C03 recompiles the golden document
and the PostgreSQL fixture exports, checks the dimension types and SQL
and adds a measure through a separate file. A refused selection yields
no document. The dbt goldens and the 20 CLI cells of RG-P84-1 cover
the shared boundary.

The owner confirmed three additional reserved names on December 13 after
the compiler rejected them. A cube named `constructor` and dimensions
named `sql` or `sql_table` fail with the existing refusal for their origin.
The exporter preserves every other admitted name. PostgreSQL octal text
escapes fail the Cube compiler, so the backslash refusal stays in force.

The owner decides when to add Cube joins, time dimensions and primary
keys. A named consumer can reopen time-zone handling, other dialects,
JSON or a Python API with the export owner. Revisit these at the latest
at the Gate 1 for `0.3.0`. The lead requalifies at Cube Core 1.9 GA.

## Closure and handoff

Phase84 closes with its completion audit after its last batch publishes.
It records the slices and their rework, the acceptance's three layers and
regression, the ledgers' use with any PL.15 raise, CI health and the
ten-slowest profile, Gate 2 durations, the release records, lessons and
the untaken items. Its handoff gives Phase85 fetch by pin, which consumes
any pins unchanged, and sources as hints, never winners; gives the owner's
`0.3.0` Gate 1 the deferral rows; and returns the export line's data-test
ownership with its triggers (EQ4 A).
