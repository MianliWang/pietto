# Phase90 route — the Rust stage on `main`

Phase90 owns the Phase 90 row of the
[roadmap](../../roadmap.md#phase90-scope): the Rust rewrite that PL.109
decided, brought to `main` layer by layer behind a second build entry
while the default install stays the Python implementation, and one switch,
`90-SW`, that makes the native build the only implementation and releases
`0.2.4` (PL.109 (3), PL.117, PL.152 (1)). On `main` the Rust stage is this
one phase, which runs the phase initiation gate and its Gate 0 and Gate 1 once,
before the first landing; each landing of Rust code, five in this route,
is one of its batches, reviewed by the comparison byte for byte over the
whole corpus and one round of focused batch review (PL.115, PL.125 (4)).
The port runs in the Rust sandbox by the `migrate-to-rust` flow (PL.112,
PL.119), which never writes `main`: the sandbox is evidence, never
authority, and its output enters `main` only through a landing's Gate 2
and natural CI.

Its Gate 1 is the owner's answers already given, which the
[Gate 1 record](#gate-1-record) cites by their rows, the owner's answers
of 2026-12-04 that PL.138 records, the lead's rulings and readings that
PL.139 records, the owner's answers of 2026-12-05 and 2026-12-06 and the
lead's rulings at L2 that PL.141–PL.145 record, the lead's record after
L2's landing that PL.146 holds, the owner's answers of 2026-12-07 for L3
and the L5 plan that PL.147 and PL.148 record, the owner's answers of
2026-12-07 and 2026-12-08 for L4 and L5 and the alpha compatibility rule
that PL.149 and PL.150 record, the owner's answers of 2026-12-08 that L5
carries, which PL.151–PL.154 record, and the decisions this route marks
lead.
The start pack (the start gate, the Gate 0 prefill, the Gate 1 decisions
and dialogs, the landing plan and the risk register), the sandbox's
records and the lead's records are owner-held working records outside
Git; this route binds what they decide for Phase90.

Rust code could land on `main` only after the freeze release (PL.124 (3),
PL.127). Phase83 published `0.2.3` (PL.137), so this record opens the
phase. It is the first commit of L1's batch and reaches `main` with L1's
push (PL.138 (6)); `AGENTS.md`'s native clauses and the native validation
of `docs/development.md` land in that batch too (PL.138 (4)), not in this
commit.

## Gate 0

Gate 0 binds the newest published head, Phase83's closure batch: `main` at
`a3f6f748741b829a5e28b75419629a8b7a82719f` (tree
`79897c302ce805af932037e841518fc7067ddd14`), one commit on the release
commit `6e2883f3`, to which the tag `v0.2.3` peels, with the post-release
documentation and Phase83's
[completion audit](../phase-83/completion-audit.md). Its Python 3.13 Gate
2, `p83-d4`, ran from 21:10:19Z to 21:31:48Z on 2026-12-04 on tree
`79897c30` and passed 37,826 tests with 328 skips, every extra cell with
exit code 0, and it was pushed at 21:32:11Z under PL.135 (2). At the
binding, at 21:53:53Z on 2026-12-04, `git ls-remote` gave that commit for
`refs/heads/main`, local `main` equalled `origin/main`, the working tree
and index were clean and no Git operation was in progress. Its natural
exact-head CI `47429568599`, push/main attempt 1, completed with success,
all 43 jobs from 21:32:14Z to 21:50:32Z (about 18.3 minutes), so Gate 0
holds.

CI health: NOT_OBSERVED, since no PL.07 reading was made: the lead does
not read the owner's configuration, a standing rule; its signals are
advisory and no proof of green (PL.07). The ten-slowest profile that the
[Phase82 audit](../phase-82/completion-audit.md#ten-slowest-profile) and
the [Phase83 audit](../phase-83/completion-audit.md#ten-slowest-profile)
hand to this Gate 0 is NOT_RUN for the same reason, since its nodes come
from that health; it is owed to the first PL.07 reading, which is the
owner's, since the lead does not read the owner's configuration, and at
the latest to Phase90's phase-end acquisition consolidation before L5's
audit-only boundary, which runs the bounded profile (field 13); with no
reading by then it stays NOT_RUN in the completion audit. Phase90's own
profile belongs to its phase-end acquisition consolidation (field 13).

The reference's anchor is `0.2.3` as published (PL.109 (5), PL.137): the
tag `v0.2.3` at the release commit
`6e2883f3a7bde65d786d53a2f2f2d2f3a405c8d0`, the wheel
`5c2da5bfd50b3164414a39a789ebc3f6853bf15558187a8f11da9e07c3ff6ac2` and the
sdist `4229cc733eee6804b6ca22e2ad816c77d0753d06f42ca6e58e66dfb796b04574`
by their SHA-256 in its `SHA256SUMS`, on the freeze γ `91e531ed` (tree
`d1c75eff`), which landed on the owner's "冻结" (translated: "freeze") of
16:00:00Z on 2026-12-04. The sandbox's recaptures bind it: at γ's push,
sandbox `7e8465a1`, and at `0.2.3`, sandbox `e11c2c9e`, the integrator's
report of 21:10Z on 2026-12-04, whose 11 database-free baselines, 75,230
cells, differ from γ's only in version strings (2 corpus cells, 1,096 LSP
cells and 120 LSP-test cells) and in the 580 bundle cells whose
code-identity fields the divergence register masks (PL.125 (1)).

The sandbox's state at this binding, from that report and its `main` at
`2aa84c87` (21:52:33Z), is Gate 0's snapshot, which the lead rebinds
before L1's push:

- **Parity.** The native build of sandbox `4838afa1` equals the freeze
  push on the compile corpus's 73,061 cells, `api.compiler`'s 1,348 and
  the bundle's 674 among them, 580 of those masked, and on the LSP
  records' 1,099 and the LSP tests' 131; against `0.2.3` only the version
  strings differ, which the twin `rrepair6` (`e5ab1a13`) aligns and the
  next integrator round verifies. In process 341 of the 939 execution
  cells are equal; the other 598 are the 595 DuckDB cells that wait for
  the bundled DuckDB `2.0.1` (PIE-R2002 `DRIVER_PROFILE`) and 3 module
  docstrings of the landing base. The 1,212 engine cells, all equal at the
  integrator's report of 08:10Z, need database containers and were not
  recaptured.
- **Lanes.** The lanes that prepare L1, added at 21:40Z: `l1tests`,
  `g6tool` and `hashpins` done, `landsplit` and `ci17` running.
  `identitycover` (PL.139 (1)), `rrepair6` and `emitfix2` are done;
  `duckdbbump`, which moves the bundled DuckDB to the crate `1.20001.0`
  (v2.0.1), eligible under the 14-day rule since 20:35Z, is running, and
  `duckdbpending` (PL.139 (4)) waits for it. After this binding the lead
  ruled R-W9-53 (sandbox `98f72291`, 22:34:49Z) and opened its lane
  `identityalign` (PL.139 (1)).
- **Cost.** Stage 2 had used about D35,090 of its D300,000 (PL.114,
  PL.119).
- **Platforms.** The last platform run, `47286913370` on candidate
  `1dfae61b` (`bae16d65` with the landing series 0001–0014 and the
  sandbox's `rust/`), ran from 07:09:16Z to 10:08:25Z on 2026-12-04 and
  failed only as the integrator had triaged: one Linux test that the lane
  `sqliteguardfix` repaired and A/B cells that `argparsever` and
  `nativefix2` repaired. Cold, with no cache, the whole workspace's
  `cargo test` took 50.6, 54.5, 58.7 and 62.7 minutes on Linux x86-64,
  Linux aarch64, macOS arm64 and Windows x86-64, and the wheels 22.2,
  23.9, 38.3 and 47.5 minutes; Windows' `cargo test` of the whole
  workspace passed for the first time, its wheel with DuckDB's C++ under
  MSVC having built already in run `47242591659`. The next candidate, v5,
  is not pushed. The run's branch `rust-ci/post022w56-platform`, at
  `1dfae61b`, was still on GitHub at 22:39:09Z; its results are read, so
  the lead deletes it (PL.139 (2)).

Since PL.128's split, the six natural CI runs of `main` from `42f5c674` to
this head passed all 43 jobs in 16.0 to 19.8 minutes, against about 37.5
minutes for the green runs before it.

Gate 0 consumes the Phase82 and Phase83 completion audits, their lessons
82-1 to 82-3 and 83-1 to 83-3, Phase83's handoff to the Rust stage (the
anchor and both recaptures; every later change of behaviour on `main` a
registered repair), and the lessons that round 1 of the
[macro rounds](#macro-rounds-the-initiation-gates-full-tier) names.
Phase-end acquisition consolidation is reserved against this head, and
again at the midpoint (field 13).

## Gate 1 record

The owner answered every question that this Gate 1 asked (PL.138), and
PL.139 records the lead's rulings and readings with when each was told to
the owner. Stop point 1 holds back no landing on those questions. Of
those it left open, the owner answered r19's 3.1 and 3.5 and whether
release wheels leave per-push `main` CI on 2026-12-05 (PL.141), with the
`90-SW` decision sheet's items that could be asked that day (PL.143),
and r19's 4.2 stayed open, its default holding, until the switch, `0.2.4`,
became the first `0.2.x` after L1 (PL.152 (1)); PL.142 widens Teach's
development work, and
PL.144 records the lead's rulings while L2 was prepared; PL.145 takes the
native 3.13 context off every push, and PL.146 removes PL.140's
queue-order gate after L2's measurement; PL.147 records the owner's
answers that L3 carries and the four-node Teach job, and PL.148 the
owner's answers on L5's plan and the linux-aarch64 check; PL.149 records
the owner's answers on RG-D-L3N2-2, SW-28, SW-26 and SW-17's reading, and
PL.150 the rule that no release owes compatibility with an earlier one
before the first stable release; PL.151–PL.154 record the owner's answers
of 2026-12-08 that L5 carries: the optional-dependency law's wording and
the next phase's draft (PL.151), the switch numbered `0.2.4` and every
release a `0.2.x` until the work of Phases 84–89 has shipped (PL.152), the
`90-SW` sheet's dialogs C and D (PL.153) and the approval of `AGENTS.md`'s
full rewrite (PL.154). The rows below
that cite them are DERIVED_MECHANICAL from those rows. A class names
`AGENTS.md`'s classes: USER for USER_DECISION_REQUIRED, ARCH for
ARCHITECTURE_DECISION and IMPL for IMPLEMENTATION_FREEDOM; "default"
marks a USER question whose fail-closed default holds.

| Row | Class | Rule in this route | Landing |
| --- | --- | --- | --- |
| PL.109 (1)–(3); PL.116; PL.119 | USER | The compiler, the CLI, `pietto lsp`, the drivers and `pietto.interop` move to Rust behind a PyO3 shell; every part is ported at once in the sandbox from `191f0eed` toward full parity, each later change of behaviour on `main` twinned; Rust lands layer by layer behind a second build entry, and the default install stays the Python implementation until one switch releases `0.3.0` with wheels for Linux x86-64 and aarch64, macOS arm64 and Windows x86-64 | All |
| PL.109 (5), (6); PL.124 (3); PL.127; PL.137 | USER | Byte equality of every output, diagnostic texts and JSON included, on CPython 3.13.13, against the freeze release `0.2.3` with every later repair registered; the freeze additions R1–R13; Rust lands only after `0.2.3`, now published | L1–L5 |
| PL.109 (7), (8); PL.117 | USER | `0.3.0` is the parity switch with PL.109 (7)'s retirements only; the optimizer and the declared-key field after full parity and after `0.3.0`; Phases 84, 87, 88 and 89 on Rust after full parity | L5; non-goals |
| PL.110; PL.112 | USER | The sandbox by the `migrate-to-rust` flow, with no gates inside it, while `main` keeps its gates; PL.112's due rule for r19's questions | All |
| PL.114; PL.119 (4) | USER | Stage 2's hard D300,000 for its first two weeks with a report at D240,000, after which the owner sets its total | Outside P90 |
| PL.115; PL.125 (4) | USER, with the lead's readings | One phase; each landing one batch with one commit per slice, one Gate 2 whose review is the full-corpus comparison and one focused round over identity, trust boundaries, the crate dependencies and layering, `unsafe` and panics, and the supply chain, a second round only after a medium or worse finding; the comparator verifies each slice with corpus cells and the focused review each slice without; the review's cost measured at L1 and reported | L1–L5 |
| PL.120 (11); PL.125 (1)–(3) | USER policy; ARCH | The crate licence policy, exact versions at least 14 days old and lock checksums; the masked bundle fields (R-W9-26), the Arrow crate set (R-W9-27) and `target-lexicon` | L1–L3 |
| PL.121 (1) | USER | `g++` on the host for development; release wheels from CI's native toolchains; zig never in a release | L4, L5 |
| PL.121 (2); PL.138 (5), (10) | USER, with the lead's reading | 18 native jobs at L1, PL.121 (2)'s 17 with the package checks split from the native coverage check (PL.138 (10)), with a native 3.13 context in `ci/workloads.toml` as topology 4; PL.121 (2) is the [CI workload governance](../../architecture/ci-workload-governance-v1.md)'s separate topology authority for them, since r19's 2.5 (a), which it answered, put the topology to the owner and its 17 jobs include the native 3.13 partitions, and PL.138 (5) and (10) for the jobs and shards that follow; sharded whenever a landing leaves `main`'s CI over 20 minutes ([Native CI](#native-ci-and-the-20-minute-line)) | L1–L4 |
| PL.121 (3); PL.124 (4); PL.139 (2) | USER, with the lead's reading | Temporary `rust-ci/**` branches, run on a push, read-only, SHA-pinned, no tag or release and no authority over `main`; platform rehearsals before each landing | L1–L5 |
| PL.121 (4) | USER | The hand-written parser stays, with an oracle generated from `Pietto.g4` as a development and CI gate; `AGENTS.md`'s generated-parser rule gains its sentence with L1 | L1 |
| PL.123; PL.138 (8); PL.139 (5) | USER | The Rust build's `QUALIFIED_SQLITE`: its own SQLite 3.53.1, the aligned options and the real `COMPILER=` of the release recipe's linux-x86_64 build, qualified by a campaign with receipts before L3; the engine-identity fields masked and registered; Python's table unchanged; the per-target list withdrawn | L3, L4 |
| PL.128 | USER | CI topology v3, the 43-job baseline against which the native CI is measured | L1 |
| PL.140; PL.146 | USER, with the lead's reading; ARCH | CI topology 5 after L1's 21.4 and 20.75 minutes: the nine Windows jobs off every push, in a workflow run each day and on each release commit, which `scripts/publish_release.py` requires green; the three `Compiler` jobs and the two target jobs waited, for queue order only, for the Linux wheel and the Rust checks until L2's natural CI measured the gate's precondition gone and the lead removed it (PL.146) ([Native CI](#native-ci-and-the-20-minute-line)) | L1–L4 |
| PL.138 (1); PL.139 (3) | USER; IMPL | The two-SQLite guard, fail closed where the overlap is detectable and documented where it is not, with R-W9-43's detail words; no Pietto path in a native install opens a store, sink or `sqlite_file` database through `sqlite3` | L3 |
| PL.138 (2) | USER | `0.3.0`'s interop: checks and refusals in Rust, the data through PyArrow; landing patch 0015 | L3 |
| PL.138 (3) | USER | `postgres_adbc` through the C++ driver of the user's PyPI package, loaded by Rust through ADBC's C interface; an exception to "the drivers move to Rust"; the code identity covers the driver library | L3 |
| PL.138 (4) | USER | `AGENTS.md`'s minimal native clauses (i)–(vi) and `docs/development.md`'s native validation, landing with L1 | L1 |
| PL.138 (6) | USER | The pushes of L1–L4 and their repair children pre-authorized in PL.56's shape | [Batches](#batches-and-pushes) |
| PL.138 (7) | USER | P90 `C45/F700/D16,000/S6` under PL.15 through L4 | [Budget](#budget) |
| PL.138 (9); PL.139 (4) | USER; ARCH | R-W9-51: the vendored `duckdb` crate with one reviewed patch; 3 cells equal and `C24/overflow-after-batches-forward` registered as RD-R-W9-51 | L3 |
| PL.139 (1) | ARCH | R-W9-52 as merged: the native identity is the build digest while every RECORD-listed Pietto code file matches, no unlisted `.py` file lies under the package and, while the Python parser ships, the ANTLR runtime is `4.13.2` and matches; R-W9-53: otherwise a native digest computed as the pure build's, so that after an edit every call answers as the pure install does, with no register row; L1's push waits for it (stop point 16) | L1 |
| r19's 3.4 DuckDB half, 4.1 and 7.1; S-3; r19's 5.1, 5.2 and 2.5 (b) | USER, default | Overdue under PL.112 or past their latest point, each default holds as the sandbox built it: only the exact qualified DuckDB identity, `duckdbbump` showing whether r19's T10-c is needed; depth limits never above the reference's measured minimum, registered R-CPY; the CLI's text byte-equal at any width; from PL.150, which L4 applies, the over-refusals of a depth limit that remain are lines of the landing's native fragment instead of R-CPY rows; `24:00:00` rejected as 3.13.13 does; the verification law, `tomllib` 1.0 and Teach unchanged until the switch, PL.143 (11) after it | L2–L4 |
| PL.141 (1), (2) | USER, with the lead's reading | r19's 3.1: until the switch the shell refuses a missing extra as the Python build does, and the Rust drivers sit behind features of the native build that `Cargo.lock` pins, inside its code identity; at the switch the law's wording names no implementation (`90-SW`). r19's 3.5: a cell whose SQL text and receipt digest are identical keeps its qualification, and only the execution families whose driver moved to Rust requalify | L3 |
| r19's 4.2 | USER, default | Native artifacts in `0.2.x`, by the first `0.2.x` after L1 (default: none); the default held: the first `0.2.x` after L1 is the switch, `0.2.4` (PL.152 (1)), and none came before it | REL |
| PL.138 (5); PL.141 (3) | USER, with the lead's reading | The release recipe's four-platform wheels stay off per-push `main` CI, which keeps its jobs, 43 from topology 6 (PL.145), with job 2's Linux x86-64 validation wheel: they run each day on `main`'s head and once on the release commit, which publication requires green ([Native CI](#native-ci-and-the-20-minute-line)); from L4 in `.github/workflows/rust-release.yml`, whose 13 jobs `scripts/publish_release.py` requires green | L4 |
| PL.142; PL.147 (3) | USER | Teach takes development work only, within PL.11's one job of at most 4 hours and 40 cores, from PL.147 (3) of up to 4 nodes, 160 cores: candidate native wheels, the pinned Rust toolchain with maturin and the public crates, and the corpus comparison's inputs may be uploaded; never part of Gate 2 or CI | L2–L5 |
| PL.143; PL.144 (6) | USER; ARCH | The `90-SW` sheet's first answers: five KNOWN_DIFFERENCE rows, the native TLS refusals of `postgres_rows` and `mysql_rows`, `VerifiedExport`'s object surface and the code identity's cases 1 and 2, which L3 carries in four rows with tests on `main` as reproducers, the two cases in one, and with `mysql_rows`' trust of the system's CAs repaired in the pure build (PL.147); the digest-pinned `manylinux_2_28` image pulled and run on the host only to build and compare Linux wheels, Gate 2's qualified wheel from L3 among them; `grammar/vocabulary.json` also in the wheel, as `pietto/vocabulary.json`, an alpha surface; `0.4.0` the next breaking release, `0.3.x` keeping `0.2.x`'s rules; no sdist for `0.3.0`; the PACKAGE_ROOT `def` and `relationship` items opened in the first `0.3.x` after `0.3.0` by the package-compilation work package PC, outside Phase90, so that `0.3.0` stays the equivalence switch; after the switch Teach runs its Gate 2 subset on the wheel that Gate 2 built, sent by sha256; one PL.07 reading by the owner before L5's acquisition consolidation | L3–L5 |
| PL.144 | ARCH; IMPL | The lead's rulings at L2: R-W9-54 and the identity's cases 3 and 4 aligned with the pure build; R-W9-55, path values as `PyStr` by type; the register's MASKED category with RG-0001 and its R-REPAIR rows; stop point 9's reading; rehearsals of the native platform jobs only; a register row's reproducer in the tree; CI installing the built wheel in L4's rehearsal; the generators' names, the test helper over `_PYTHON_ONLY` and the conditions on `project.emit.sqlite` and `project.emit.duckdb` | L2–L4 |
| PL.145 | USER, with the lead's reading | CI topology 6 after L2's projection: the native 3.13 context's nine jobs off every push, in `windows.yml` with its own Linux x86-64 wheel, each day and on the release commit, which `scripts/publish_release.py` requires green with 19 jobs; 43 jobs per push, job 2's A/B subset again, the cache measure viii | L2 |
| PL.147 (1), (2) | USER, with the lead's readings | DuckDB's `icu`, `json` and `parquet` in the native engine, its extensions and collations equal to `0.2.3`'s, the new licences on PL.120 (11)'s list and the native wheel's notices before `0.3.0`; RG-D-L3N2-2 registered beside RD-R-W9-42; two cancel fields compared by set membership, with no row; `mysql_rows`' trust of the system's CAs repaired in the pure build (RG-L3MYSQLCA-1), so that RG-SW-23-MYSQL registers the common-name check only | L3 |
| PL.148 | USER, with the lead's readings | Tests deleted only by witness and all handled before `0.3.0`, the forged-input tests ported into the crates and the Python implementation leaving the repository at L5; L5's and the release's figure `C20/F220/D9,350` on top of P90, revised once after L4; from L3 a push that changes `rust/` may pass 20 minutes until L5 measures the folded topology; job storage's native refusal on linux-aarch64, which the runner check found `0.2.3` does not share, registered at L5 for `0.3.0`'s notes | L3–L5 |
| PL.149 | USER, with the lead's readings | RG-D-L3N2-2 rewritten: the native PostgreSQL routes check the pinned driver distributions from installed metadata only and import no psycopg, so they connect where `0.2.3` refuses a findable `psycopg_c`, and ignore `PSYCOPG_IMPL` (PL.150 (5)); `0.3.0` requires CPython 3.13 or later (`abi3-py313`), 3.12 installs resolving to `0.2.x`, marked from `0.3.0` in the support matrix now; the GCC runtime and the static MSVC runtime on PL.120 (11)'s list as toolchain runtimes, with their notices in each wheel; SW-17's one PL.07 reading taken by the lead with its existing `gh` credential, which can write to the repository, by read-only calls, PL.07's token clause waived for that reading | L4; L5 |
| PL.150 | USER, with the lead's readings | Until the first stable release no release owes compatibility with an earlier one: `0.2.3` is a regression oracle, equality its default; a difference is a defect, and repaired, only where the answer is wrong, crashes, grows without bound, weakens a trust or security check or loses a refusal of invalid input; any other difference is one line of the landing's native fragment and, on a corpus cell, a register row the lead approves; depth and size limits exist, with thresholds of their own; Python tests deleted where a Rust test covers their class, ported only where they are an invariant's only check. It revises the other rows of this table, fields 2, 3, 9, 16 and 20 and stop point 10 where they ask byte equality with `0.2.3`, hold r19's 4.1 depth default or send a register row to the owner | L4; L5 |
| PL.151 | USER, with the lead's readings | From the switch the optional-dependency law names no implementation mechanism, in the words of SW-11's recommended option, and lands with the switch batch, T2-b's fallback wording void; the next phase's Gate 1 and question sheet drafted now, on paper only and authorizing nothing, the compute that L5 frees going first to PC's preparation | L5; outside P90 |
| PL.152 | USER, with the lead's readings | The switch, planned as `0.3.0`, is `0.2.4`; every release until the work of Phases 84–89 has shipped is a `0.2.x`, `0.2.5` for PC and `0.2.6` for the next phase, PC2, among them, and `0.3.0` is the release after all of it, which takes what PL.143 (6) kept for `0.4.0`; `0.2.3` stays the regression oracle. It revises the other rows of this table and this route's records of L1–L4 and the settled risks, which keep their words, where they say `0.3.0` for the switch, which reads `0.2.4`, a `0.3.x` for a release after it, which reads a `0.2.x` after `0.2.4`, `0.4.0` for the next breaking release, which reads `0.3.0`, or a `0.2.x` that carries no native artifact, which reads one before `0.2.4` | L5 |
| PL.153 | USER, with the lead's readings | The `90-SW` sheet's dialogs C and D: the switch batch's push and, once `90-PG`'s natural CI is green, `0.2.4`'s release pre-authorized under PL.135's conditions; the breaking list as drafted, updated for PL.150–PL.152; release trust A′ plus C, each platform's wheel built twice in CI and used only when equal byte for byte, the Linux x86-64 wheel built twice more on the host in the same image digest, each equal to CI's byte for byte, and equal to Gate 2's in its members and file contents; CI topology 7, one native wheel per platform, with the two-layer build cache and split jobs, and with the `process-portability` shard retired; `AGENTS.md`'s native rules rewritten in full; the frozen qualifications kept, with a wheel table; L5's figure revised from L1–L4's measurements. It revises PL.138 (6)'s pre-authorization, which reached only to L4, PL.145's topology 6 and PL.148 (2)'s figure for L5 | L5; [Budget](#budget) |
| PL.154 | USER, with the lead's readings | `AGENTS.md`'s full rewrite approved with the lead's four edits, which the switch batch carries; operational detail stays in [Development](../../development.md) only; a Gate 2 of a batch that changes only documentation or tests reuses the last passing Gate 2's wheel where the native closure, the image id and the build script are the same ([Native validation](../../development.md#native-validation)) | L5 |
| The `90-SW` decision sheet; PL.117 (iv) | USER, with the lead's readings | Before the `90-SW` landing, all answered: `0.2.4`'s approval, a conditional pre-authorization of the switch batch's push and of the release (PL.153 (1)), with its breaking list (PL.153 (2)); r19's 8.2, native release trust restated after PL.121 (1), but for PL.143 (4) (PL.153 (3)); the CI topology's fold under its own authority, topology 7 (PL.153 (4)); `AGENTS.md`'s full rewrite (PL.153 (5)), its text approved (PL.154 (1)); L5's figure, revised from L1–L4's measurements (PL.153 (7)); the optional-dependency law's wording at the switch, with the extras and pins (PL.151 (1)); and the support matrix for `0.2.4` with its wheel table (PL.153 (6)), whose 3.12 cells PL.149 (2) settles. SW-26 and SW-28, asked in text on 2026-12-07, are answered (PL.149) | L5 |
| This route (lead) | ARCH | Five landings along the crate graph's clean cuts (base, compile side, runtime side, surfaces, switch); crate-local vectors in their crates and the cross-implementation corpus in `tests/conformance/`; the 18 jobs' shape and levers within PL.121 (2) and PL.138 (10); test and harness placement by the deepest product layer; one divergence register on `main`, written by the lead, who adds on its own only masked identity-field rows (PL.125 (1), PL.138 (8)), the registered repairs that PL.109 (5) itself asks for and rows that a Gate 1 row or its holding default already admits (R-CPY under r19's 4.1, R-LAG under the roadmap's lag rule), any other row that departs from byte parity going to the owner, as PL.138 (9) did; each landing's Gate 2; the native toolchain in the host's environment record | All |

These existing decisions also bind Phase90: D74.09 (two-database
qualification), D76.17 (how D is counted), D77.06 (push conditions),
D77.19 (the Docker Engine), D77.70 (review rounds), PL.07 (CI health),
PL.14 (engine slot locks), PL.15 (ledger raises), PL.100 (what `0.2.x` may
change) and PL.101 (1) (bundles and jobs bound to the exact installed
code).

Not in Phase90: new features or spellings; the package-compilation work
package PC, which `0.2.5`, the release after `0.2.4`, carries (PL.143
(13), PL.152 (1)); the optimizer and the
declared-key field (PL.117); Nullability v2 and every other breaking item
but PL.109 (7)'s retirements; Phases 84–89; a native artifact in any
`0.2.x` release before `0.2.4`; an upstream contribution of R-W9-51's patch to
`duckdb-rs`, an external write that is the owner's later question; and a
database outside PL.14's slot locks.

## Landings

Each landing is one batch along the crate graph, whose three clean cuts
(the base with no Pietto semantics, the compile side, which depends on no
runtime crate, and the runtime side) need no refactoring of product code;
the PyO3 shell splits along the same cuts. Crate lines and counts are
those of sandbox `78e73021`; the sandbox has since added `pietto-adbc`
(PL.138 (3)), so the workspace has 33 crates.

| Landing | Sub-phases | Crates | Landing patches | Route keys live in the native build | Events |
| --- | --- | --- | --- | --- | --- |
| L1 Base | 90A; 90B's crates | `pyvalue`, `pietto-observe`, `-diag`, `-toml`, `-ast`, `-syntax`, `-argparse` (52,135 lines) and the L1 shell of `pietto-native` | 0001 build entry, 0003 dispatch, 0002 code identity | None | — |
| L2 Compile side | 90B–90E, compile | The 17 compile crates, from `pietto-semantic` to `pietto-cli-core` (382,975 lines), and the shell's compile seams | 0004 project emission, 0005 file, 0006 path, 0007 LSP | The 15 keys of L2's `routes.txt` | `90-C1`, `90-CP` |
| L3 Runtime side | 90E's bundles; 90F-D; 90F-R | `pietto-compiled`, `-results`, `-drivers`, `-exec`, `-jobs`, `-execution`, `-interop` (106,556 lines) and `pietto-adbc`, with the shell's bundle and runtime seams | 0008–0014; 0015 interop | `project.emit.bundle`, `api.execution`, `api.interop`, and `project.emit.sqlite` and `project.emit.duckdb`, whose families proved equal (PL.144 (9)) | — |
| L4 Surfaces | 90G | None new; L4's depth bounds and repairs in the existing crates | 0016 `api.cli`; the vocabulary export; the release recipe and its daily workflow | `api.cli`, 21 keys in all | `90-PG` rehearsed on `rust-ci/**` |
| L5 Switch | 90H | None; the Python implementation removed | The switch commit | All; the dispatch and the route table retire | `90-PG`, `90-SW`, `0.2.4` |

### L1 Base

- **Content.** This record; landing 0001, `[tool.maturin]` beside
  `uv_build`, the marker's `include`, `rust/.cargo/config.toml`, the SBOM
  off and `ci/maturin-requirements.txt` with hashes (`hashpins`); 0003,
  `src/pietto/_dispatch.py`; 0002, the code identity under R-W9-52 and
  R-W9-53. `rust/` holds L1's crates only, with a `Cargo.lock` pruned
  without moving a version (`landsplit`), a root `rust-toolchain.toml`
  (Rust 1.100.0) and `clippy.toml`. The L1 shell of `pietto-native` has
  only `routes()`, `code_identity()`, the silent panic hook and
  `_panic_witness`. `scripts/crate_graph.py` checks the 33-crate graph
  with the three `deny` exceptions, `pietto-native`, `pietto-winfs` and
  `pietto-adbc`, and the crate policy (`g6tool`). The 18 native jobs
  (PL.138 (10)), `ci/workloads.toml` as topology 4 and the CI scripts'
  native context (`ci17`); the pure-wheel guard test; `AGENTS.md`'s
  clauses of PL.138 (4) with PL.121 (4)'s parser sentence, and the native
  validation of `docs/development.md`.
- **Second build entry.** The native wheel builds in CI and in Gate 2 and
  claims no key, so every public call takes the Python path; the default
  install is unchanged. Native and pure installs refuse each other's
  bundles with PIE-R1005 and jobs with PIE-R1009 (PL.101 (1)).
- **CI.** The 18 jobs with the first two levers from the start, the
  native package checks not waiting for the shards among them (PL.138 (10);
  [Native CI](#native-ci-and-the-20-minute-line)). At L1 they prove the
  wiring: the crates are small and DuckDB is absent, and the native 3.13
  shards run the full suite on a native install that claims nothing.
- **ci_workload.** A fourth runtime context, native 3.13, whose shards
  reuse the seven 3.13 placement IDs; job 18 checks that its disjoint
  union equals U. No native-only family: the witnesses are ordinary tests
  with an observable branch on the installed implementation, in
  `tests/test_release_native_build.py` (new:
  dispatch, no fallback, fd 2 clean after a panic),
  `tests/test_execution_api_queries.py` (PIE-R1005 across implementations)
  and `tests/test_release_packaging_smoke.py` (the marker in RECORD and
  the pure-wheel guard).
- **Review.** The corpus is trivially equal, since no key is claimed; the
  crates' own tests run in CI on their in-tree fixtures, with the
  generated-oracle gate on the repository's sources and their mutants,
  while the oracle tests that read the sandbox's dumps stay ignored until
  their dumps land (R8). The focused round: identity (0002, the marker,
  RECORD, R-W9-52's coverage, and R-W9-53's answers after an edit equal to
  the pure install's); trust (no environment variable, no fallback, the
  build-time table); the crate graph (clean on the whole workspace and on
  L1's subset); `unsafe` and panics (none in L1's crates; the panic
  witness); tests that witness (no vacuous or sandbox-path pass in L1's
  crates, as `l1tests` showed); the package (the pure sdist and wheel, the
  installed smoke and the guard); the supply chain (L1's lock set,
  `target-lexicon` under PL.125 (3)); the workflow's security (read-only
  token, SHA pins, no secrets, fork behaviour); and a privacy scan of the
  fixtures. The lead measures and reports the review's cost (PL.115).
- **Rollback.** A child commit that reverts the batch; no release carries
  a native artifact, so no user sees it. A platform-only failure is
  reproduced on `rust-ci/**` first (PL.121 (3)).

### L2 Compile side

- **Content.** The compile crates and the shell's compile seams
  (`run_project_emit_sql`, `run_file`, `run_path`, `serve_lsp`); landings
  0004–0007; `routes.txt` with its 15 keys; the divergence register with
  its first rows; the parity harness `tests/test_harness_conformance.py`,
  its helpers `tests/_pietto_harness_conformance_*.py` and its data in
  `tests/conformance/`, one acquisition group on one shard, comparing O1
  with O2 in a pure context on O2's CPython 3.13.13, Gate 2's (CI's pure
  contexts run other patch releases, on some of which `argparse`'s
  messages differ, and skip it), and native with pure in the native one.
- **Second build entry.** The native build answers the CLI's file and
  project commands, `pietto.compiler` and, for a stdin that reads
  descriptor 0, `pietto lsp` (PL.144 (9)); argparse in Python still parses
  argv, but for `emit-sql --project` and `pietto.compiler`, whose arguments
  the native build parses with its port of argparse. `90-C1` and `90-CP`
  become `main` events only once this batch is green on `main`.
- **CI.** Topology 6 (PL.145): jobs 7–14 and 18 run in `windows.yml`,
  each day and on the release commit, behind its own job 2; no other new
  job unless the 20-minute line asks for shards. The native
  shards exercise the 15 keys, and the parity harness's native shard runs
  the CLI families. Job 1 also runs `portable_paths` and the two new
  generation checks; on each push the in-tree A/B runs on the wheels of
  jobs 2–5; the native caches are keyed by all of `rust/`, hashed in a
  step before the build (PL.144 (4)), and date `rust/` back on an exact hit
  (viii). L2's natural CI measured the Linux wheel ending after the Rust
  checks, so the lead removed PL.140's queue-order gate in a repair child
  (PL.146).
- **Review.** The corpus: the compile corpus's 72,387 cells outside the
  bundle's 674, which L3 claims, `api.compiler`'s 1,348 among them; LSP's
  1,099 and 131; the 43 goldens, the examples and the documentation
  blocks, against O1 and O2: O2 in Gate 2's corpus cell, O1 in the
  sandbox's `ab` run of the same tree's native and pure wheels. The
  focused round: the trust boundaries that go live (trusted package
  loading of regular files only, configuration TOML, path trust, the
  output writers with the Windows DACL of R-W9-34 and `pietto-winfs`'s 11
  `unsafe` FFI sites, and LSP's stdio); the identity of the new bytes; the
  crate graph's 50 port inversions; and the supply chain (`windows-sys`,
  `rustix`, `unicode-normalization`). The [midpoint](#midpoint) follows L3.
- **Rollback.** A child commit that removes keys from `routes.txt`, so
  those calls take the Python path at once.

### L3 Runtime side

- **Content.** The runtime crates with `pietto-adbc`, 33 members in all,
  and the shell's bundle and runtime seams with `arrow_ffi.rs`, whose
  Arrow C Data import allows `unsafe` in 5 blocks, `pietto-native` now
  denying it instead of forbidding it; the vendored `duckdb` with its
  one patch, which `scripts/vendor_duckdb.py --check` holds to the
  crates.io crate and the patch, its engine building `icu`, `json` and
  `parquet` beside its core functions (PL.147 (1));
  `scripts/gen_driver_tables.py`; landings 0008–0015 and
  `[tool.maturin] features = ["duckdb"]`; in the parity harness's pack,
  936 of the 939 execution cells in process, 3 whose inputs are not
  portable left out, and 181 Linux-only cells whose names or arguments
  are not UTF-8; the register's rows below; and the pure
  build's repair of `mysql_rows`, which trusts only the caller's CA file
  (PL.147).
- **Prerequisites, as met.** `duckdbbump` brought DuckDB `2.0.1`, and its
  595 cells are equal among the 939 in process but for RD-R-W9-51's one;
  the new lock's supply chain is the crate policy's, checked in CI and
  Gate 2; PL.123's campaign with receipts on the release recipe's
  linux-x86_64 wheel and the drivers' requalification under r19's 3.5 B
  (PL.141 (2)) are Gate 2's, on the qualified wheel that it builds
  ([Native validation](../../development.md#native-validation)); the
  linux-aarch64 check ran in L3's third rehearsal and found that `0.2.3`
  accepts job storage on a qualified ext4 there, so the native refusal
  is registered at L5 for `0.3.0`'s notes (PL.148 (4)); PL.143 (1)–(3)'s
  five differences are four KNOWN_DIFFERENCE rows, RG-SW-13 with the
  code identity's two cases, RG-SW-14, RG-SW-23 and RG-SW-23-MYSQL, and
  PL.147 (2) adds RG-D-L3N2-2, each with a test on `main` as its
  reproducer, beside RD-R-W9-35, RD-R-W9-42 and RD-R-W9-51, whose
  reproducers are crate tests; the R-REPAIR row RG-L3MYSQLCA-1 with its
  release-note fragment; the Rust twins of the runtime-liveness repairs
  `42f5c674` and `bae16d65` in the crates; landing 0015.
- **Second build entry.** The native build answers `compile_query`,
  `load_bundle`, `export_bundle`, `execute`, the workspace, job and sink
  calls, save and relay, publication and R2, saved reads, export and
  interop, and `pietto.compiler` and project emission for SQLite and
  DuckDB: `routes.txt` holds 20 keys, L3 adding `project.emit.bundle`,
  `api.execution`, `api.interop`, `project.emit.sqlite` and
  `project.emit.duckdb`, the last two since their 18 corpus cells were
  equal and PL.144 (9)'s other conditions held (lead). Every entry that
  opens a job store or sink switches in one commit, 0014, so a native
  install never opens one store through two SQLite copies on Pietto's
  own paths; `ResultBatch`, `ResultHandle`, `SavedRead` and
  `VerifiedExport` are then the extension's classes, given the Python
  classes' documented surface before their first instance. The review
  enumerates every path still reachable in a native install that opens
  a workspace, sink or user database through `sqlite3`:
  `_project/project_job_store.py`, `project_job_sink.py`,
  `project_job_workspace.py`, `execution/_sqlite.py` and their
  importers; one left unrouted blocks L3 (PL.138 (1)).
- **CI.** The same 43 jobs, topology 6. Job 1 adds the vendored
  `duckdb`'s check before the crate graph, clippy with the wheel's
  features and of the Windows-only code, the DuckDB feature's two test
  targets and DuckDB unit tests, and the driver tables' `--check`; the
  test jobs build at `opt-level` 1; each wheel's smoke installs the
  `execute-duckdb` extra and its A/B adds the exec cells, but on
  Windows. A push that changes `rust/` was projected at 23–30 minutes
  from L3, L3's first cold rehearsal taking 45, set by the macOS tests,
  and sharding the tests would triple the cache past the repository's
  10 GB; the owner accepted that wall until L5 measures the folded
  topology (PL.148 (3)); other pushes are projected near 20 with the
  cache measure viii, which the first push after L3 that leaves `rust/`
  alone measures. Native cells that
  need a database stay host campaigns in Gate 2 under PL.14's slot
  locks.
- **Review.** The corpus: the bundle's 674 cells (580 masked), the 1,212
  engine cells, the 939 execution cells in process with interop's 21 and
  qualification's 527, the execution class's 2,139 and the timing
  journeys. On an earlier cut lane `l3corpus` found no unregistered
  difference on the lead's qualified wheel, and the platform rehearsal
  `47816895531` compared the in-tree pack on each platform's native wheel
  with its Python path, 295,832 cells, none differing outside the
  register; Gate 2 compares again. The focused round: TLS through
  `rustls` and `ring`, SCRAM-SHA-256 only, channel binding, the caller's
  CA and no credential in argv or logs; the job store's lock order and the
  two-SQLite boundary; the Arrow C Data import, whose four older blocks
  the lead's review of `arrow_ffi.rs` found could read released or
  mismatched capsules through the batch reconstructor, repaired in L3's
  crates with their witnesses and reviewed again, and the hand-written
  IPC encoder (R-W9-29); the ADBC driver library's loading and its
  RECORD check (R-W9-42); the vendored patch's `unsafe` block; GIL
  release and cancellation; and the bulk supply chain, about 160
  packages with `adbc_core`, `adbc_ffi` and `libloading` and the build
  scripts that unpack bundled C and C++.
- **Known, outside the register, fixed forward (lead).** Found while L3
  was cut and rehearsed, none on a corpus cell, each repaired in L4 or
  L5 before `0.3.0`'s release commit assembles the native fragments,
  which claim equality but for the register's rows. On `api.execution`,
  a `duckdb_arrow` read that a cancel reaches while the reader already
  holds the next rows delivers that batch and refuses the following read
  with `EXECUTION_CANCELED`, where `0.2.3` raises the interrupt from that
  read as `OSError`, repaired in L4. On L2's keys, `emit-sql --project`
  refuses a
  shallowly nested table or query beside a deeply nested one, with
  `--all` and when `--name` selects the shallow one alone, where
  `0.2.3` judges each by its own depth; the realization, the project
  pre-check and the parser accept some expressions a few hundred levels
  deep that `0.2.3` refuses, against r19's 4.1 default, and refuse some
  that it accepts, over-refusals that no R-CPY row registers; and
  `pietto lsp` with a directory as its project root omits a PIE-S2301
  that `0.2.3` publishes beside a deeply nested capture's PIE-S2006.
  From L3 the project pre-check's bound also reaches
  `project.emit.duckdb` and `project.emit.sqlite`: an `inner join`
  whose `on` chains 488 field equalities emits SQL where `0.2.3`
  refuses with PIE-S2006, an under-refusal on L3's own keys, and one
  that chains 488 comparisons with a literal refuses with PIE-B1003
  where `0.2.3` gives PIE-S2006. Job storage's native refusal on
  linux-aarch64 is registered at L5 (PL.148 (4)). L4's entry records
  which of these L4 repairs.
- **For the later landings (lead).** L4's `rust/` is L3's with L4's own
  Rust commits, never L5's; the probes' test ports of the driver
  witnesses join L4's series if they are ready when L4 is cut, else
  L5's; after the switch RG-SW-14's reproducer takes its export through
  the public API from a PostgreSQL that CI provides, so that on `main`
  it never skips; and SW-28, asked in text, is answered: `0.3.0`
  requires CPython 3.13 (PL.149 (2)).
- **Rollback.** One child commit that removes `project.emit.bundle`,
  `api.execution`, `api.interop`, `project.emit.sqlite` and
  `project.emit.duckdb` from `routes.txt` and drops the `duckdb`
  feature.

### L4 Surfaces

- **Content.** One commit brings L4's `rust/` over L3's: the depth
  bounds of the parser's predictions, the project's semantic passes, the
  capture check, the completion's row typing, the PostgreSQL and MySQL
  realizations and `compile_query`, which now follow the caller's Python
  frames and recursion limit as `0.2.3`'s Python recursion did; the
  `duckdb_arrow` reader, which raises a recorded interrupt before it
  hands out rows that it already holds; a port's raised text, which
  keeps a `Class: message` apart and a verifier's `ValueError` message;
  the PostgreSQL routes' check of the pinned psycopg distributions from
  installed metadata only (PL.149 (1)); `routes.txt` with L3's claims,
  `pietto-project-core`'s dev edge to `pietto-syntax` for its frame
  tests, and the stray `rust/project_result_contract.rs` deleted. Then
  the test side: `api.cli` witnessed among the claimed keys, the probes'
  ports of the driver witnesses, ready when L4 was cut, for PostgreSQL,
  MySQL, DuckDB and the rows routes through the native public API, the
  saved-read test's import order, RG-D-L3N2-2's tests with its row
  rewritten (PL.149 (1), PL.150 (5)) and L3's native fragment's line,
  and the witnesses' types for pyright. Landing 0016 claims `api.cli`.
  `scripts/gen_vocabulary.py` writes `grammar/vocabulary.json`, whose
  packaged copy `src/pietto/vocabulary.json` both build entries' wheels
  ship, with its native fragment
  `90-l04-vocabulary-file.md`, and `AGENTS.md` lists it among the alpha
  surfaces (PL.143 (5), (10)). The release recipe in
  `tools/native/release/` (`relwheels`, `l4ci2`): `build-manylinux.sh`
  for `manylinux_2_28` x86-64 and aarch64 in the official images pinned
  by digest with `auditwheel`, `check_wheel.py`, `smoke.py`,
  `install_matrix.py` and the macOS check's hash-pinned requirements,
  owned by `tests/test_release_native_wheels.py`; and
  `.github/workflows/rust-release.yml`, the release wheels' workflow.
  The records' commits (PL.149, PL.150, the alpha rule and the midpoint
  report) and this landing's documentation complete the batch on
  `f5e4e250`.
- **Prerequisites, as met.** L3 on `main` at `f5e4e250`, its natural CI
  `47929226006` green at 22:50Z on 2026-12-07; L4's `rust/` is L3's with
  L4's own Rust commits, never L5's (branch `l4-rust`), and the sandbox's
  L3 landing equals `main`'s on all 5,745 files; no new crate, the lock's
  186 packages unchanged and `Cargo.lock` gaining only the dev edge's
  line, which `scripts/crate_graph.py` accepts (lead); the owner's
  answers PL.149 (1) for RG-D-L3N2-2, PL.143 (5) and (10) for the
  vocabulary file and PL.141 (3) for the release wheels, and PL.150's
  rule for the differences that remain.
- **Second build entry.** `routes.txt` holds 21 keys, L4 adding
  `api.cli`: every CLI entry, the main parser and the `check` and
  `emit-sql` JSON parsers, parses its argv in the extension with the
  running interpreter's `argparse` text (R-W9-45), the terminal width
  and the package version, while `cli.py` still writes the text and runs
  the command; a micro guard in `tests/test_cli_entrypoint.py` fails on
  a CPython micro outside the extension's read table, an R-LAG row until
  it is read. A candidate with the native default, the switch commit
  without the Python removal, is to run on `rust-ci/**` to rehearse
  `90-PG` in a push of its own and must equal `0.2.3` on every corpus
  cell outside the register, with the converted suite passing; it is
  evidence for the owner's approval of `0.3.0`, not the event (PL.121
  (3)).
- **CI.** `ci.yml` and `ci/workloads.toml` are unchanged: 43 jobs on each
  push, topology 6. L4 changes `rust/` and `Cargo.lock`, so its push is
  one that PL.148 (3) lets pass 20 minutes until L5 measures the folded
  topology; lane `ciperf`'s measurement for SW-05 found no native cache
  entry on `main` at about 06:20Z on 2026-12-08, so L4's push is expected
  to build cold, near L3's 50.35 minutes. The release recipe's four
  wheels run in `rust-release.yml`, never on a push: each day at 08:43
  UTC on `main`'s head and, by `workflow_dispatch`, on the release
  commit, 13 jobs, each platform's wheel built twice in independent jobs
  and compared byte for byte, one set kept with its `SHA256SUMS` as the
  run's artifact, and its installs resolved on each platform's
  interpreters, with no `actions/cache`, a read-only token and nothing
  signed or uploaded; `scripts/publish_release.py` requires its dispatch
  run green with all 13 jobs, beside natural CI and `windows.yml`'s run
  ([Native validation](../../development.md#native-validation)). The
  rehearsal push `rust-ci/landing-l4` at `cff390b5` (06:38:56Z on
  2026-12-08) runs the platform workflow, the release workflow under a
  `rust-ci/**` trigger, `windows.yml`'s native jobs and `ci.yml` whole on
  L4's tree, since L4's natural CI is `ci.yml` unchanged on a new tree;
  its results are read before L4's push.
- **Review.** On the cut's wheel, 47,722,873 bytes (L3's 47,676,281),
  development evidence that Gate 2 compares again: the compile corpus's
  73,061 cells, 72,475 equal, 580 masked (RG-0001, MASKED) and 6
  registered; LSP's 1,099 and 131 equal; the database-free execution
  cells 941 of 942 and 1 registered; the 1,212 engine cells equal, 1,200
  byte for byte and R-W9-37's 12 timing cells; 76,438 of 76,445 cells
  equal and 7 registered: RG-L2DEBTS-1 (R-REPAIR), the help text without
  `pietto lsp`'s "(alpha)" that the pure build shares, on
  `api.cli::help::cli/none::E0`, its `E0-c40` and `E0-c120`,
  `api.cli::noargs::cli/none::E0`, `api.cli::h-4f53cda18c2b::cli/none::E0`
  and `api.cli::h-52a5f911ec69::cli/none::E0`, and RD-R-W9-51
  (KNOWN_DIFFERENCE) on
  `exec.session::qualification::qualification/C24/overflow-after-batches-forward::E0`.
  `argparse`'s 395 cells are equal at every width but for those six. The
  cut's Rust checks: `cargo fmt`, clippy `-D warnings` with the wheel's
  features, the crate graph, the generation checks and the privacy scan
  clean, and the workspace's tests 517 passed, none failed and 55
  ignored (L3's 508, 0 and 52); its smoke lists the 21 keys and answers
  `pietto --help` natively, and `check_wheel.py` finds no build-host path
  in the qualified wheel, though its extension holds the image's fixed
  target directory `/build/target`, which the recipe does not remap.
  The focused round: the CLI's text and exits, the release tooling
  (hash pins, image digests, the replicas' reproducibility, the
  read-only workflow), the vocabulary export, the metadata-only psycopg
  check against the distributions' `RECORD`, and the depth bounds as
  guards against stack overflow.
- **L3's known differences (lead).** L4 repairs these of L3's entry's
  list: a `duckdb_arrow` read that a cancel reaches raises the interrupt
  on every read until the end, as `0.2.3` does, with `0.2.3`'s refusal
  of the cancelled call; `emit-sql --project` judges each table and query
  by its own depth; the PostgreSQL and MySQL realizations count
  `0.2.3`'s Python frames, so their under-refusals are gone; the project
  pre-check counts those frames instead of expression levels, so its
  under-refusals on L2's and L3's keys, the `on` of 488 field equalities
  among them, are gone; the parser's under-refusals are gone; and
  `pietto lsp` with a directory as
  its project root publishes the PIE-S2301 beside the deep capture's
  PIE-S2006. The `on` of 488 comparisons with a literal (PIE-B1003 where
  `0.2.3` gives PIE-S2006) was not measured again, so it stays a known
  difference, which L5 measures again and repairs or, under PL.150 (2),
  makes a line of its native fragment before `0.3.0`'s release commit
  assembles the native fragments. Over-refusals remain: by one level on a few
  shapes, by 6 to 20 on the parser's closed nests, and in
  `compile_query` under a recursion limit raised past 1000, which leaves
  its bounds where the default limit puts them; in `check`, `emit-sql`,
  `explain`, `pietto lsp` and `compile_query`, none on a corpus cell;
  under PL.150 (2) and (3) they are lines of L4's native fragment and
  need no register row. Job storage's native refusal on linux-aarch64
  stays L5's (PL.148 (4)). The sandbox's R-CPY rows that depend on the
  interpreter's version, `24:00:00`, `casefold` and `isprintable` on
  CPython 3.14, where the native build follows 3.13.13, are not L4's:
  L5, whose lane `l5native` found them, makes them lines of its native
  fragment under PL.150 (2) (lead).
- **Rollback.** A child commit that removes `api.cli` from `routes.txt`;
  the vocabulary file and the release workflow revert in children of
  their own.

### L5 Switch

- **Prerequisites.** L4's rehearsal and the full-corpus comparison in Gate
  2; the owner's approval of `0.2.4` before this landing, with the `90-SW`
  decision sheet (the Gate 1 record's row).
- **Prerequisites, as met.** L4 on `main` at `f1c098ab` (tree `e383f1fc`),
  20 commits on `f5e4e250`, pushed at 11:16:12Z on 2026-12-08 after its
  Gate 2 passed on that tree at 11:15:49Z: the pure suite 37,983 passed
  and 339 skipped, the native 37,976 and 346, and every other step, the
  full corpus, the execution cells, the qualified cell and the server
  cells among them, exited 0. That Gate 2 passed on its fourth launch on
  the same commit: the first stopped while the Rust stage's sandbox pools
  still worked, the second failed when the sandbox's head moved under the
  corpus step, and the third failed in one of the 14 server sets,
  PostgreSQL's `postgres_rows` R2 owner set, whose server logs differed
  from its cached oracle; the fourth passed that set and took 113
  minutes. Its natural CI `48048090530` passed 42 of its 43 jobs:
  `Native / Rust checks`, on a cold cache, reached its 60-minute limit and
  was cancelled in the parser-oracle step, after clippy (12.6 minutes) and
  the DuckDB route's tests (32.9). The head stays as it is. Its repair
  child `6033c2a0` (tree `a13b356b`) gives that job 90 minutes, as the
  other native jobs have; its Gate 2 passed on that tree at 12:46:34Z
  (37,983 passed and 339 skipped; the native checks and the corpus were
  not run again, since the child changes nothing in their closure), on
  its second launch, the first having stopped under resource pressure
  with no result; it was pushed at 12:46:49Z, and its natural CI
  `48063166729` passed all 43 jobs in 46.95 minutes, from 12:46:54Z to
  13:33:51Z. L5 is cut on `6033c2a0`. L4's rehearsal on `rust-ci/**`: at
  `cff390b5` the platform workflow `48003951341` passed all 68 jobs and
  `windows.yml`'s native jobs `48003951470` all 10; the release workflow
  `48003951410` built each platform's two replicas equal byte for byte,
  and its four install jobs failed, each only on CPython 3.15, where
  `pietto --version` fails in Python code that `0.2.3` shares and L5
  removes; `ci.yml` whole, `48003951551`, failed 3 of its 43 jobs from one
  root, its format gate on two files that only the rehearsal carried, and
  passed all 43 on L4's tree at `c62ec6bc` (`48008359546`); each of these
  runs ended before L4's push. The native default without the Python
  removal, on `f1c098ab`, failed its nine Windows jobs at `2b78e111`
  (`48058461149`) in a test helper whose imports reach the POSIX-only
  `fcntl` there, a helper that L5 deletes, and passed all 24 jobs at
  `5a71ee0a` (`48065166005`), which changes only that helper. The owner
  pre-authorized the switch batch's push and `0.2.4`'s release under
  conditions in PL.153 (1), and approved the text of `AGENTS.md`'s
  rewrite, which PL.153 (5) made the batch wait for, in PL.154 (1); the
  `90-SW` sheet's other answers are in PL.143, PL.145, PL.148, PL.149,
  PL.151 (1) and PL.153 (2)–(7).
- **Content.** The native build becomes the default; the Python
  implementation is removed, the shell becomes thin glue, and `_dispatch`
  and the route table retire; the build back end moves to maturin;
  `pietto.generated` and PL.109 (7)'s other interfaces retire; the CI
  topology folds under its own authority; the validation rules gain
  Teach's Gate 2 subset on the wheel that Gate 2 built and are sealed
  again (PL.143 (11)); the phase-end acquisition consolidation with the
  ten-slowest profile, on the PL.07 reading that PL.149 (4) records,
  before the audit-only boundary; the drop of CPython 3.12 and the two
  toolchain runtimes' notices (PL.149 (2), (3)); the completion audit;
  `0.2.4`'s release notes and breaking list, with free-threaded `cp314t`
  installs checked against the frozen matrix.
- **Sequence.** The switch batch lands; its naturally green head is
  `90-PG`; `0.2.4`'s release commit follows only then. A red head is kept
  and repaired in a child, and the release waits.
- **Review.** The full corpus against O2; the removal complete with no
  Python path left; the back end; the four wheels; release trust.
- **Rollback.** Before the release commit, a reverting child; after
  `0.2.4` is published, forward fixes only, in a later `0.2.x`, since no
  support window follows `0.2.4` for the releases before it (PL.100 (ix),
  PL.152 (1)).

What stays Python until L5: argv parsing until L4, the default install and
the reference implementation, the extension's vocabulary source until L4,
and interop's glue, which imports the library and calls its constructor,
for good (PL.138 (2)).

## Native CI and the 20-minute line

The 18 jobs of PL.121 (2) as PL.138 (10) revises it, named as `ci17`'s
candidate names them in `ci.yml`'s style, the Rust jobs on runner images
pinned as in the platform workflow (`ubuntu-24.04`, `ubuntu-24.04-arm`,
`macos-15`, `windows-2025`) and the native 3.13 jobs on `ci.yml`'s
`ubuntu-latest`, with the SHA-pinned actions `ci.yml` already uses, plus
first-party `actions/cache` and `actions/download-artifact`:

| # | Job | Needs | Does |
| ---: | --- | --- | --- |
| 1 | `Native / Rust checks` | — | `cargo fmt --check`, clippy `-D warnings` on every target with the wheel's features from L3, the crate graph and policy; from L2, `portable_paths`, a test of `pietto-cli-core`, and the `--check` of the two generators of Python-derived tables; from L3, the vendored `duckdb`'s `--check` before the crate graph, clippy of the Windows-only code, the DuckDB feature's two test targets and DuckDB unit tests, and the driver tables' `--check`; from L5 three jobs: `Native / Rust lint` (fmt, both clippy runs, the `--check` of the vendored `duckdb` and of the native notices, and the crate graph), `Native / DuckDB tests` (at `opt-level` 1) and `Native / parser oracle and paths` (`portable_paths`, the parser tables' and the vocabulary's `--check`, and the parser oracle) |
| 2 | `Native / wheel linux-x86_64` | — | `maturin build --release --locked` from hash-pinned tools, a smoke in a clean venv, from L3 with the `execute-duckdb` extra, the wheel as an artifact for jobs 7–14; from topology 6 `windows.yml`'s own job 2 does this for them, and `ci.yml`'s runs the A/B on the in-tree subset on its wheel instead (PL.145), from L3 with its exec cells; from L5 the release recipe, `tools/native/release/build-manylinux.sh`, builds it in the `manylinux_2_28` image pinned by digest, so that its SQLite is the qualified build, the run's 19 Python jobs install it, and its A/B is a job of its own, `Native / A/B linux-x86_64`, which needs it |
| 3–5 | `Native / wheel <platform>` on linux-aarch64, macos-arm64 and windows-x86_64 | — | The same on that platform, with no artifact, and from L2 the A/B on the in-tree subset on its wheel (PL.144 (4)), from L3 with its exec cells but on Windows; no job needs them; from L5 each uploads its wheel, and only `Native / A/B <platform>`, which needs it and the Linux A/B, compares, on linux-aarch64 with that run's Linux x86-64 outcomes, and on macos-arm64 and windows-x86_64 with `0.2.3` on the same runner, macOS's exec cells with the Linux outcomes; the `sqlite_file` route's cells expect its refusal off Linux x86-64 |
| 6, 15–17 | `Native / tests <platform>` on linux-x86_64, linux-aarch64, macos-arm64 and windows-x86_64 | — | `cargo test --locked --workspace` on that platform, without waiting for a wheel, from L3 at `opt-level` 1; from L5 three shards on each platform, `Native / tests <platform> exec`, `execution` and `rest`: `-p pietto-exec`, with linux-x86_64's PostgreSQL ADBC scripted cases, `-p pietto-execution` and the other crates, 12 jobs |
| 7–13 | `Native 3.13 /` the seven 3.13 partitions | 2 | The 3.13 partitions on the locked environment with the Linux x86-64 native wheel: the public tests on the native install and, from L2, the parity harness, native against pure; retired at L5, where every 3.13 and 3.14 job installs the run's native wheel |
| 14 | `Native 3.13 / package` | 2 | Package 3.13's installed checks on the native wheel, with an independent full collection on the native install; retired at L5 |
| 18 | `Native 3.13` | 7–14 | As `Python 3.13` does: the native context's disjoint union equals U, and the fourth runtime summary; the aggregate job needs it until topology 6; retired at L5 |

From L5, topology 7 with the two-layer build cache (PL.153 (4)), each
push runs 45 jobs, 19 native jobs from the start and at most 38 at once
([CI governance](../../architecture/ci-workload-governance-v1.md)).

The rule (PL.138 (5), as the lead reads it, and (10)). L1 starts with 18
jobs, not PL.121 (2)'s 17: the planned job 14, package and completion, is
split in two, so that the package checks no longer wait for the seven
shards; with 17 the native chain was about 30–35 minutes, with 18 about
the Linux wheel plus 16 minutes plus 1 (`ci17`'s estimates, not
measured). From L1, whenever a landing leaves `main`'s natural CI over 20
minutes, the lead splits each platform's `cargo test` job, 6 and 15–17,
into more jobs until it is back near 20 minutes, with three levers:
from the start, tests that do not wait for a wheel and a cache keyed by
`Cargo.lock` and the toolchain, from L2 by all of `rust/` (PL.144 (4)),
and, once L3 brings the heavy
differential tests, optimization for them. Each split revises the count again; the measured wall
is reported after each landing. Where a queue rather than a job sets the
wall, as at L1, no split reaches it: PL.140's topology 5 below ordered the
queue and took the Windows jobs off the push, and the measurement after
L2 removed its gate (PL.146). From L4, Windows' release wheel alone
takes about 47.5 minutes cold and sharding cannot shorten a wheel, so the
release wheels leave per-push `main` CI (PL.141 (3)): the per-push
workflow keeps its jobs, 52 then and 43 from topology 6, job 2's Linux
x86-64 validation wheel among them, and the release recipe's four wheels run in a workflow of their own
each day on `main`'s head and once, by `workflow_dispatch`, on the release
commit, which `scripts/publish_release.py` requires green, as it does
`windows.yml`'s run. Before L2's push the lanes project a push that changes
`rust/` at about 23.5 minutes and, as `ci-l2` stood before topology 6, every push at about
26, whether it changes `rust/` or not, and the sharding that PL.138 (5)'s
rule allows at about 22.5: where L2's rehearsal or a measurement confirms
a wall over 20 minutes for any push, the lead asks the owner before L2's
push, with those shards, a cache measure and taking the native 3.13
context off every push as the options (PL.144 (4)). The owner, asked on
the lanes' projection, took the native 3.13 context off every push,
topology 6 (PL.145): jobs 7–14 and
18 move into `windows.yml`, which gains its own job 2 and runs each day
and once on the release commit, `scripts/publish_release.py` requiring
its 19 jobs green; each push keeps 43 jobs, job 2 runs the A/B subset
again, and after an exact cache hit `rust/`'s sources are dated back so
that only the extension crate rebuilds (viii). The lanes project a push
that changes `rust/` at 19.0 minutes, set by `Native / tests
macos-arm64`, and one that does not at 18.1; L2's natural CI
`47622727457` took 18.0 minutes, and its repair child's `47627906225`
19.6 (PL.146). L3 brings the heavy differential tests, which its test
jobs build at `opt-level` 1 rather than split, since three groups per
platform would start more jobs than the account's about 40 at once and
triple the cache past the repository's 10 GB; the lanes project a push
that changes `rust/` at 23–30 minutes from L3, and the owner accepted
that until L5 measures the folded topology (PL.148 (3)); other pushes
are projected to stay near 20 minutes with the cache measure viii, a
projection that the first push after L3 that leaves `rust/` alone
measures. L4's push found no exact cache entry for any native job: its
natural CI `48048090530` ran 60.25 minutes and ended with
`Native / Rust checks` cancelled at its limit. Its repair child
`6033c2a0` changes only `ci.yml`, so it is that first push; it took
46.95 minutes (`48063166729`): every other native job restored an exact
cache entry, but `Native / Rust checks`, whose cancelled run had saved
none, built without one in 46.93 minutes; the next longest job,
`Native / tests linux-x86_64`, took 21.47. PL.148 (3) lets L4's own
push, which changes `rust/`, pass the line, as L4's entry says; the
child leaves `rust/` alone and ran cold after that cache loss. L5's
topology 7 (PL.153 (4)) splits `Native / Rust checks` in three and each
platform's tests in three (the table above); L5's natural CI measures
the folded topology, and SW-19 then returns to the owner with those
numbers, as PL.148 (3) answered.

The numbers it rested on before L1: the 43 jobs take 16.0–19.8 minutes today, 39 of
them at once under the account's limit of about 40 concurrent jobs; nine
of the 18 jobs need no other (1–6 and 15–17), so 48 of the 61 jobs want
to start at once and about 8 queue until the first jobs end (an estimate
from the needs edges); before that queue `ci17` estimates L1's native
chain at about 20–22 minutes, the Linux wheel 3–5, a shard up to 16 and
job 18 under 1; cold on runners, `cargo test` of the whole workspace
takes 50.6–62.7 minutes and the wheels 22.2–47.5 minutes (run
`47286913370`). A `rust-ci/**` workflow cannot reproduce the 61-job
contention, since `ci.yml` does not run there, so L1's own natural CI is
the first full measurement.

L1's measurement and topology 5 (PL.140). L1's natural CI took 21.4
minutes (run `47482566952`, in which the three Windows
`sql-a-f-and-areas` shards failed early and freed their slots) and its
repair child's 20.75 minutes (run `47486947402`, all 61 jobs green), both
over the line. The excess is a queue, not capacity: 48 jobs wanted to
start at once against about 40, and the eight native 3.13 jobs, queued
only when the Linux wheel ended at 0.6–0.8 minutes, waited 1.2–5.8
minutes behind the jobs queued at the start; in `47486947402` the
critical path was the wheel (0.55), the wait to 6.4 minutes,
`Native 3.13 / general-runtime-3` (12.4), job 18 (1.0) and the aggregate
(0.9). The `cargo test` jobs took 0.7–1.6 minutes, so splitting them
cannot reach the line, and more shards only lengthen the queue. The
owner's answer makes two changes, topology 5. The nine Windows jobs, with
their names, steps, pins and shards, leave every push and pull request for
`.github/workflows/windows.yml`, which runs them each day on `main`'s
head and, by `workflow_dispatch`, on each release commit; without that one
run green `scripts/publish_release.py` refuses the release. The per-push
workflow has 52 jobs. The three `Compiler` jobs and the two target jobs
need the Linux wheel and `Native / Rust checks` for queue order only,
whatever their result, so that a run starts 34 jobs and the native 3.13
jobs queue ahead of those five. The gate rests on a precondition: the
Linux wheel ends about a minute or more before the Rust checks (0.55–0.8
against 1.73–1.8 minutes at L1). Once the wheel ends with them or after
them the gate gains nothing on 52 jobs, and on the 61-job layout it lost
once the wheel ended after them. Each
landing's natural CI re-measures both end times and the native 3.13 jobs'
starts, and that measurement decides whether the gate stays: where the
precondition no longer holds, the lead removes the gate in a repair child
and reports it to the owner. L2's natural CI `47622727457` measured it
gone: the Rust checks ended at 07:36:00 and the wheel at 07:36:38, 38
seconds later (in rehearsal `47615850056` of a push that leaves `rust/`
alone, 2.7 against 3.1 minutes), and from topology 6 no native 3.13 job
is left to queue, so the gate only started the five jobs at 07:36:40.
The lead removed it in a repair child (PL.146): the five jobs again need
no job, as before PL.140, and a run starts 39 of its 43 jobs at once.
Replaying that run's own job durations with the five jobs starting with
the run gives the same 18.0 minutes, an estimate, set by
`Runtime 3.12 / general-runtime-2`, `Python 3.12` and the aggregate,
with the five jobs ending by 4.7 minutes instead of 16.6.

The expected wall. A FIFO model of the queue on 40 slots, fed with the
measured durations of the six green topology-3 runs, of both L1 runs and of
rehearsal 4 (`47475658159`), runs high: by 0.4 minutes on topology 3
(18.1 against a measured mean of 17.7) and by 1.3 and 1.35 minutes when
each L1 run's own durations are replayed (22.7 against 21.4 and 22.1
against 20.75). It puts topology 5 at 18.9 minutes on average (p90 19.9,
8% of green runs over 20), against 23.1 for topology 4 (p90 25.9); without
the gate 19.1 (p90 20.2, 16%), and with unlimited concurrency 18.9, so the
queue's cost is gone and the rest is the native chain. Replayed on
topology 5, both L1 runs' own durations give 18.2 minutes. The model, its
replay and their data are the lead's working records outside Git (w82).

## Batches and pushes

| Batch | Content | Push |
| --- | --- | --- |
| L1 | This record and L1's slices | Fast-forward under PL.138 (6): the exact tree passed Gate 2, the focused review has no open finding of medium or worse, and `main` has not moved since the rebind; repair or revert children likewise |
| L2, L3, L4 | Each landing's slices | As L1 |
| L5 | The switch batch; `0.2.4`'s release commit after `90-PG` | Only after the owner's approval of `0.2.4`, which PL.153 (1) gives under its conditions |
| Rehearsals | A landing's candidate, or the native-default candidate, on a temporary `rust-ci/**` branch | PL.121 (3) and PL.124 (4) as PL.139 (2) reads them; no authority over `main`; the lead deletes the branch once its results are read |

One Gate 2 and one natural CI per batch. Gate 2 runs the one authoritative
Python 3.13 validation with the native checks whenever their inputs change
(PL.138 (4)); the package checks at every landing, since each changes
`src/` and L1, L3 and L5 change `pyproject.toml`; the generated and golden
checks when their inputs change; and the full-corpus comparison on the
host, with the Stage 2 pools paused, and from L3, on the qualified wheel
that it builds, the SQLite campaign, the drivers' requalification, the
execution cells, the execution and job crates' tests on the qualified
ext4 and the server cells
([Native validation](../../development.md#native-validation)). Natural CI
owns the four platforms' `cargo test`. Before each Gate 2 the lead rebuilds the candidate on `main`
from the series and one sandbox snapshot and runs the comparison again. A
failed Gate 2 is repaired and run once more on the new tree; a failed
natural CI is kept and repaired in a child, never rerun; a native failure
seen only on one platform is reproduced on `rust-ci/**` first.

## Acceptance

Each landing is checked as true (what a user or caller observes), present
(the material) and connected (the path that runs end to end).

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| 90-L1 | The default install is unchanged; the native install answers like the pure one, claiming no key | The crates, patches 0001–0003, the 18 jobs, topology 4, the crate graph tool, `AGENTS.md`'s clauses | The dispatch takes no key and has no fallback; the identity covers every RECORD-listed code file; the 18 jobs run on the head and the native context's coverage equals U |
| 90-L2 | The CLI's commands, `pietto.compiler` and `pietto lsp` are byte-equal in the native build | The compile crates, patches 0004–0007, `routes.txt`, the register, the parity harness | Each claimed key's family is equal outside the register; `90-C1` and `90-CP` on a green `main` |
| 90-L3 | Bundles, execution, jobs, sinks and interop are byte-equal, and no store is opened through two SQLite copies | The runtime crates, patches 0008–0015, the guard, the campaign's receipts | Every store and sink entry switched in one landing; the drivers requalified; the qualified SQLite identity recorded |
| 90-L4 | Every public surface runs in the native build, byte-equal but for the register's rows and, from PL.150, the lines of the native fragments | Patch 0016, the vocabulary export, the release recipe | The native-default candidate equals `0.2.3` on every corpus cell outside the register on `rust-ci/**` |
| 90-L5 | `0.2.4` installs the native build only, on the four platforms | The switch commit, the release notes and breaking list | `90-PG` on the switch head's natural CI; the owner's approval; the release commit after it |

Regression: the pure build's full suite on CPython 3.13.13 in each Gate 2;
the 43 existing jobs stay green (from topology 5, 34 on each push and the
nine Windows jobs in their own workflow, whose latest daily run each
landing's report reads; a failure there is repaired in a child, as the
governance says); the A/B of pure against native; every
unregistered difference blocks publication.

## Stop points

The workflow scripts carry these.

1. A Gate 1 answer is missing: its fail-closed default holds.
2. A corpus cell differs and no register row holds it: the landing stops.
3. A candidate rebuilt on `main` differs from the sandbox's, or native
   code lies outside the code identity: the landing stops.
4. More than 3 R-LAG rows are open: new porting stops.
5. The focused review finds a medium or worse issue: a second round, and
   the push waits (PL.115, PL.138 (6)).
6. Gate 2 fails. 7. Natural CI fails (as the batches' paragraph says). 8.
   `main` moved since the rebind.
9. After a landing `main`'s natural CI passes 20 minutes: the lead shards
   before the next landing; if sharding cannot bring it back, because a
   wheel or the queue sets the wall, the lead reports to the owner;
   release wheels stay off per-push `main` CI (PL.141 (3)). L1 satisfies
   it with topology 5 (natural CI `47496834917`, 18.7 minutes); before
   L2's push the owner was asked on the lanes' projection (PL.144 (4)) and
   answered with topology 6 (PL.145); where L2's rehearsal or natural CI
   still measures over 20 minutes, the lead asks the owner again. L2's
   measured Linux wheel and Rust checks removed PL.140's queue-order gate
   (PL.146). From L3 a push that changes `rust/` may pass 20 minutes
   until L5 measures the folded topology, while other pushes stay under
   the line (PL.148 (3)).
10. A trust, data-loss or product-semantics question that no row answers,
    such as a crate outside PL.120 (11), a new public refusal or a
    register row other than a masked identity field, a registered
    repair or, from PL.150, a difference that is no defect, which the
    lead approves: it goes to the owner; a new detail word alone is
    IMPLEMENTATION_FREEDOM (PL.139 (3)).
11. DuckDB removes the pending C API: the `duckdb_arrow` route returns to
    the lead (R-W9-51).
12. The pinned image's compiler changes the qualified SQLite identity: the
    campaign runs again before a release.
13. A ledger figure reaches 80% (PL.15 raise, reported) or a ceiling
    (stop); L5's own figure is PL.148 (2)'s, revised once after L4.
14. L5 without the owner's approval of `0.2.4` and the `90-SW` decision
    sheet; PL.153 (1) gives that approval under its conditions, and the
    sheet is answered (the Gate 1 record's row).
15. The owner gives a new instruction, or a current contract conflicts
    with this route.
16. R-W9-53 has not landed in L1's candidate, so freeze ledger row 15 does
    not hold on a native install: L1's push stops (PL.139 (1)).

## Risks

The three highest at Gate 0: the CI wall against the 20-minute line (R7);
DuckDB `2.0.1` with R-W9-51's vendored patch (R2); the two SQLite copies
and the qualified identity on the release recipe's wheel (R3, R17).

| Id | Risk | State at Gate 0 | Mitigation | Owner | Latest |
| --- | --- | --- | --- | --- | --- |
| R1 | Platforms | Run `47286913370` failed only as triaged, with the repairs in the sandbox; Windows' `cargo test` passed for the first time; v5 not pushed | Candidate v5; on-runner A/B wider than 247 cells; `portable_paths` in job 1's checks, with its crate | Lead | Before L1's candidate; L2 for `portable_paths` |
| R2 | DuckDB `2.0.1` | The crate `1.20001.0` eligible since 20:35Z; `duckdbbump` running; 595 cells still `DRIVER_PROFILE`; the vendored patch uses calls deprecated since DuckDB v1.0.0 | Measure the 595 cells; the new lock's supply-chain check; RD-R-W9-51 registered; the vendored crate goes once `duckdb-rs` has an equivalent interface 14 days old; at L3 the 595 cells equal but RD-R-W9-51's one, and `scripts/vendor_duckdb.py --check` holding the vendored crate | Integrator; lead | L3 |
| R3 | Two SQLite copies in one process | Answered (PL.138 (1)); the Linux guard built in the sandbox; R-W9-35 (b) registered | L3 switches every store and sink entry at once, in 0014, and enumerates the `sqlite3` paths; RD-R-W9-35 registered at L3; the documentation's warning where the guard cannot see | Lead | L3; notes at L5 |
| R4 | `winapi-util` 0.1.11 (Unlicense OR MIT, taken as MIT) | Admitted (R-W9-31); dropped by lane `l2supply`, `pietto-winfs` making its one call through `windows-sys`, so neither L2's lock nor L3's holds it | Done | Lead | L2 |
| R5 | Unpinned build tools | Done in the sandbox (`hashpins`): maturin, ANTLR's runtime and `uv_build` by hash; the native wheel built offline from them | Land with 0001; the rehearsal checks the other platforms' hashes | Lead | L1 |
| R6 | Wheels not publishable | Validation wheels carry runner tags; `relwheels` drafted the release recipe, recommending `+crt-static` on Windows and r19's 8.1 B, which the owner chose: no sdist (PL.143 (7)); the recipe's two linux-x86_64 replicas byte-identical (run `47547729685`) and its four-platform rehearsal run `47567965169` a success, its macOS check and Windows smoke failing on branch defects since fixed | L4's recipe, off per-push CI and green on the release commit (PL.141 (3)); L4 carries the recipe in `tools/native/release/` and `rust-release.yml`'s 13 jobs, each day and on the release commit, its rehearsal's result read before L4's push; r19's 8.2 restated on the `90-SW` sheet, its sub-question (iii) answered (PL.143 (4)) | Lead; owner | L4; L5 |
| R7 | CI wall and concurrency | The 43 jobs took 16.0–19.8 minutes; L1's 61 jobs took 21.4 and 20.75 minutes, set by a queue of 48 jobs against about 40 slots; full `cargo test` 50.6–62.7 minutes and wheels up to 47.5 minutes cold; release wheels kept off every push (PL.141 (3)); after L2 a push that changes `rust/` projected at about 23.5 minutes and every push at about 26 as `ci-l2` stood before topology 6; L2's 43 jobs took 18.0 minutes (`47622727457`), the Linux wheel ending 38 seconds after the Rust checks; L3's took 50.35 minutes, its Rust checks and its Linux and macOS tests building without a cache (`47929226006`) | The levers from L1, sharding past 20 minutes, the wall reported after each landing; topology 5 (PL.140), 52 jobs per push, expected about 19 minutes; stop point 9, with the owner asked before L2's push where a measurement confirms the projection (PL.144 (4)); topology 6 (PL.145), the owner's answer when asked on the lanes' projection, the native 3.13 context off every push, 43 jobs, projected at 19.0 minutes for a push that changes `rust/` and 18.1 for one that does not; PL.140's queue-order gate removed after L2's measurement (PL.146), 39 of the 43 jobs starting at once; from L3 a push that changes `rust/` projected at 23–30 minutes, its test jobs at `opt-level` 1, accepted until L5 measures the folded topology (PL.148 (3)) | Lead; owner | Each landing; L2's push; L5 |
| R8 | Sandbox-only test data | None left in L1's crates (`l1tests`); the L2 and L3 classes listed; two product tables and a test pin the host's `COMPILER=gcc-15.2.0` | Move data in tree, give gated tests a pinned oracle, or delete them, before each crate lands; PL.138 (8)'s identity replaces the host pin | Sandbox lanes | L2; L3 |
| R9 | Candidate drift | The series' base is still `191f0eed`, its wheel named 0.2.2, and is to move to the Gate 0 head; the twin of `6e2883f3` done | Rebuild on `main` from the series and one snapshot before each Gate 2; stop point 3 | Integrator; lead | Each landing |
| R10 | Public exposure and size | `rust/` about 226 MB unpacked at `78e73021`, most of it fixtures; earlier scrubs found host paths | A privacy scan in every landing's Gate 2; fixtures land per landing | Lead | Each landing |
| R11 | Ageing toolchain and crates | Rust 1.100.0 pinned, 1.100.1 eligible after 2026-12-11 | Upgrade only as its own step with the full corpus | Lead | — |
| R12 | Validation-runner acceptance | L1 edits `ci.yml`, `ci/workloads.toml` and the CI scripts, which voids the VR2 Teach split until L1's natural CI reseals it | Record the native toolchain in the host's environment record; L1's Gate 2 on the host | Lead | L1 |
| R13 | Gate 2 time and host load | A native wheel takes about 27.5 minutes on a loaded host and a corpus pass about 48 minutes; PL.138 (4) adds the native checks to every Gate 2 that changes `src/` or `rust/` | Pause the Stage 2 pools during each Gate 2; build under `cargo-slot`; `cargo test` stays with CI but for the qualified tests of `pietto-execution` and `pietto-jobs`, which Gate 2 runs from L3 on the host's qualified ext4; from L3 the cells that share no slot run side by side, about two hours on a quiet host | Lead | Each landing |
| R14 | Interop's landing | Answered (PL.138 (2)); 0015 not written; 0/21 until DuckDB | Write 0015 after `duckdbbump`; done: 0015 lands with L3, interop's 21 cells equal | Sandbox lane | L3 |
| R15 | `postgres_adbc` | Answered (PL.138 (3)); the emulation removed, 225 of 225 cells equal through the real driver; `adbc_core`, `adbc_ffi` 0.25.0 and `libloading` 0.9.1 and the two loading sites to review; the native RECORD check stricter than Python | L3's review; RD-R-W9-42 registered; the pin and extras' wording on the `90-SW` sheet with r19's 3.1 | Lead | L3; L5 |
| R16 | Registered differences accumulate | Masked: the 580 bundle cells, RG-0001 on `main` from L2 (PL.144 (3)), and the SQLite identity fields (PL.125 (1), PL.138 (8)); under owner answers: R-W9-35 (b) (PL.138 (1)), RD-R-W9-42 (PL.138 (3)), RD-R-W9-51 (PL.138 (9)), and the native TLS refusals, `VerifiedExport`'s object surface and the code identity's cases 1 and 2 (PL.143 (1)–(3)); registered in the sandbox but admitted by no owner answer: DuckDB's `python_*` settings (R-W9-32), the pyclass names and the `ManagedBatch` cast gap; the native answers after an edited install are aligned under R-W9-53, with no row; at L3 those three were aligned, the settings reaching no public input and the classes' surface left only as RG-SW-14, and L3 registers RD-R-W9-35, -42 and -51, RG-SW-13, RG-SW-14, RG-SW-23, RG-SW-23-MYSQL and RG-D-L3N2-2 and the R-REPAIR RG-L3MYSQLCA-1 (PL.143, PL.147); L4 rewrites RG-D-L3N2-2 (PL.149 (1)) and adds no row, its remaining over-refusals being lines of its native fragment (PL.150) | One register on `main`, written by the lead, who adds on its own only masked identity-field rows, PL.109 (5)'s registered repairs and rows a Gate 1 row or its holding default admits (R-CPY, R-LAG); any other row goes to the owner, as PL.138 (9) did, or is aligned before the landing that carries it; its delta listed in each review | Lead; owner | Each landing; L3 for the sandbox's rows |
| R17 | Which SQLite build is qualified | Settled: the release recipe's linux-x86_64 wheel (PL.138 (8)); the `manylinux_2_28` image's compiler not yet measured; whether CPython 3.13.13's SQLite on linux-aarch64 equals the qualified identity not checked | The campaign on that wheel with receipts, recording its real `COMPILER=`; the linux-aarch64 check on a runner before L3, a difference there going to the owner; done: the check found `0.2.3` accepting job storage on linux-aarch64, and the native refusal is registered at L5 for `0.3.0`'s notes (PL.148 (4)) | Lead | L3 |
| R18 | Runtime-liveness repairs | `42f5c674` and `bae16d65` twinned in the sandbox | The L3 review checks the Rust runtime against both roots | Integrator; lead | L3 |
| R19 | The crate-graph tool | Done in the sandbox (`g6tool`): 33 crates, three `deny` exceptions, the crate policy; clean on the whole workspace and the L1 subset | Run again on `landsplit`'s final subset; CI job 1 runs it | Lead | L1 |

## Budget

Phase90's ledger P90 is `C45/F700/D16,000/S6` under PL.15 (PL.138 (7)),
opened at this Gate 1, covering Gate 0 and Gate 1 through L4; the lead
books on it the work on `main`: this record, each landing's rebuilt
candidate and full-corpus comparison, the focused review, Gate 2, the
push, natural CI and repairs. The sandbox's lanes, `landsplit` among them,
book on Stage 2's D300,000 (PL.114, PL.119). Planning medians, not caps:

| Position | C | F | D |
| --- | ---: | ---: | ---: |
| Gate 0 and Gate 1 record | 0 | 5 | 600 |
| L1 | 6 | 100 | 2,200 |
| L2, with the midpoint | 8 | 140 | 3,000 |
| L3, with PL.123's campaign and the drivers' requalification | 10 | 160 | 3,800 |
| L4, with the `90-PG` rehearsal | 6 | 100 | 2,200 |
| Reserve: rebases, repairs after the first 61-job CI, a second review round | 6 | 60 | 1,200 |
| **Total through L4** | **36** | **565** | **13,000** |

Beyond L4, the switch is about `C8/F100/D3,000` and `0.2.4`'s release
about `C12/F120/D6,350`; the owner opened their figure at these medians,
`C20/F220/D9,350` on top of P90 under PL.15, to be revised once from
L1–L4's measurements after L4 (PL.148 (2)). L1's measured review cost is
reported to the owner (PL.115).

## Single writers and the other lines

`docs/decisions.md`, `docs/status.md`, `docs/roadmap.md` and
`docs/phases/phase-90/` have one writer, the lead. Within a landing each
shared resolution is one commit: `pyproject.toml`, `uv.lock`,
`Cargo.lock`, the crates and `ci/workloads.toml` (lesson 80-4).
`AGENTS.md` and `docs/development.md` change in L1 under PL.138 (4), whose
option stated that the switch then needs no second change of the rules;
`docs/development.md` changes again at L5 as the switch needs, and any
change of `AGENTS.md` then is the owner's, on the `90-SW` decision sheet;
L4 adds PL.150's sentence to `AGENTS.md`, and L5 carries its full
rewrite, in the text that the owner approved (PL.153 (5), PL.154), with
the 3.13 floor of PL.149 (2).
`routes.txt` and the divergence register have one writer, the lead.
`grammar/Pietto.g4` stays the parser's authority; a grammar change edits
`.g4` first and then the hand-written parser, and the oracle checks both
(PL.121 (4)). The sandbox and its temporary branches never write `main`
(PL.112, PL.124 (4)). One Gate 2 on the integration host at a time;
containers under PL.14's slot locks.

## Midpoint

Moved (lead, 2026-12-07): no report was written after L2. L3 was
rehearsed while L2's natural CI was measured, and P90's actuals for S
were not assembled when L3 was composed, so the report is written with
L4's records, after L3 and its natural CI, and covers L1 to L3. The
acquisition consolidation reserved here ran in the Stage 2 sandbox; its
patch lands with L5.

After L3, with `90-CP` on `main`, the lead writes the midpoint report into
this route: S, the landings' states and cost against P90; H, the
applicable CI health and the measured wall against the 20-minute line; L,
the lessons; K, the agents' rules; then Q again over coverage, the locked
choices, the budget, the order and safe execution. The acquisition
consolidation is reserved again there.

### Report (lead, with L4's records, 2026-12-08)

**S, the landings.** All times are UTC; each push passed its Gate 2
first.

- L1, the base: pushed at 05:11:46Z on 2026-12-05, 12 commits from
  `a3f6f748` to `31e0bbdb`, whose natural CI `47482566952` failed only in
  a Windows test that L1 added (21.4 minutes); the repair child
  `3193d33a` (`47486947402`, 61 jobs, 20.75 minutes) and topology 5's
  child `b0b96c04` (`47496834917`, 52 jobs, 18.7 minutes) are green. No
  key is claimed.
- L2, the compile side: pushed at 07:24:36Z on 2026-12-06, 21 commits to
  `b8015539` (`47622727457`, 43 jobs, 18.0 minutes), 15 keys, `90-C1` and
  `90-CP` on `main`; PL.146's child `41bab00d` (`47627906225`, 19.6
  minutes).
- L3, the runtime side: pushed at 22:00:18Z on 2026-12-07, 29 commits to
  `f5e4e250` (`47929226006`, 43 jobs, 50.35 minutes), 20 keys. Its first
  Gate 2 failed on one execution cell, `requests/r2/selected`, which the
  sandbox's lane `r2recover` had added to the baseline with a fix that
  L3's Rust branch did not hold; the fix joined L3, which was cut and
  rehearsed again, and the second Gate 2 passed at 21:59:27Z: the pure
  suite 37,912 passed and 339 skipped, the native 37,906 and 345, and
  every other step, the full corpus, the execution cells, the qualified
  cell and the server cells among them, exited 0.
- Gate 2, from launch to result: L1 about 28 minutes, its repair child
  28, topology 5's child 39, L2 65, PL.146's child 16, and L3 108 for the
  failed run and 107 for the passing one.
- Cost: P90's actuals in C, F and D for L1–L3 were not tallied, and the
  lead's records keep no count booked on P90, so they cannot be set
  against the [Budget](#budget)'s medians (L1 `C6/F100/D2,200`, L2
  `C8/F140/D3,000`, L3 `C10/F160/D3,800`); PL.148 (2)'s revision of L5's
  figure after L4 lacks them too. What the records show: 65 commits on
  `main` from `a3f6f748` to `f5e4e250`, seven Gate 2 runs with one failed
  and six natural CI runs with one failed. Stage 2's lane ledger recorded
  D77,775 used of its D300,000 at 01:08Z on 2026-12-08 (PL.114, PL.119),
  against D35,090 at Gate 0; it is outside P90.

**H, health and the wall.**

- The PL.07 reading of PL.149 (4), on `47929226006`: INSUFFICIENT_EVIDENCE
  and WATCH, with 0 comparable samples, since the test set changed in all
  three runtimes; advisory and no proof of green (PL.07). Its slowest
  shard ran 981 seconds (`general-runtime-2` on 3.13, a 16.9-minute job)
  and its slowest node 384 seconds
  (`tests/test_harness_plan_conformance.py`, `shared-acquisition` on
  3.13). The ten-slowest profile runs at L5's acquisition consolidation.
- The walls: L1 21.4, 20.75 and 18.7 minutes; L2 18.0 and 19.6; L3 50.35,
  its 43 jobs from 22:00:26Z to 22:50:47Z. L3's wall is
  `Native / Rust checks` (50.35: clippy 10.1, the DuckDB route's tests
  with its engine 24.3, the parser against its generated oracle 11.3),
  then `Native / tests macos-arm64` 46.0, the macOS and Windows wheels
  42.5 and 41.7, the other three test jobs 31.3–36.3 and the Linux wheels
  27.4 and 29.7; the other 34 jobs ended by 22:19:25Z, 19.0 minutes in.
- Why: L3 changed `rust/Cargo.lock` (1,640 lines added, 75 removed), which
  every native cache key and its first restore prefix hash with the
  toolchain file. The Rust checks and the Linux and macOS test jobs found
  no cache under any key and built from nothing; the four wheels and the
  Windows tests restored an earlier lock's cache by the bare prefix.
  Why no older entry was left for the other four was not checked.
- Against the line: 30.35 minutes over 20, on a push that changes `rust/`,
  which PL.148 (3) (SW-19) lets pass the line until L5 measures the
  folded topology; it is over the 23–30 minutes projected and the 45 of
  L3's first cold rehearsal. At 01:08Z on 2026-12-08 no push that leaves
  `rust/` alone had run on `main` since L3, so the projection of about 20
  minutes for one was not measured, and `windows.yml`'s latest daily run
  was `47790381633` on `41bab00d`, green, none having run on `f5e4e250`.

**L, lessons.**

- A corpus cell and its fix enter a landing together: L3's first Gate 2
  failed on a cell added to the sandbox's baseline after the cut, at the
  cost of a re-cut, a rehearsal and a second Gate 2.
- One agent's error must not end a pool: a pool of 186 agents ended after
  3.5 hours when one worker returned no result; the pool script now
  catches the error, and its eight claims were reopened.
- Lanes read their own queue before they block: lanes stood blocked on
  questions their queue files already answered.
- Shared files are committed at once: 46 uncommitted shared files in the
  sandbox's checkout blocked fast-forward merges until a sweep.
- Gate 2 needs a quiet host and room: before L3's Gate 2 the pools were
  stopped, seven claims reset and 19 leftover sandbox processes ended;
  during the run free disk fell to 107 GB and lane build targets were
  deleted; the disk preflight that the launcher's review asked for (100
  GiB, `l3gate2fix`) checks only at the start.
- The first push of a landing that changes `Cargo.lock` is cold on
  `main`, so its wall is the cold one.

**K, the agents' rules added on 2026-12-07.** Each pytest base
directory and scratch tree is deleted after its run, full suites go to
Teach, and runs start only with enough free disk (03:40Z); while the host
is saturated, at most 4 local pytest workers and 8 corpus jobs, and never
two local full suites in one lane (04:36Z); native runs on Teach use only
`manylinux_2_28` wheels built in the pinned image by the lead's tool,
development evidence only, and no lane pulls an image (05:49Z, 06:13Z);
the lead puts the lanes on the critical path at the top of the lane
table, since claims follow its order (06:41Z); cargo builds keep line tables only, build without
incremental state and delete their targets when the lane is released
(07:09Z); the sandbox's Git lock is held only around Git operations
(07:42Z); a test that needs a sandbox-only artifact is no witness, one
that needs an installable artifact runs in CI and Gate 2, and a
path-gated check fails rather than skips under CI (10:37Z); shared-file
edits are committed at once, path-limited (11:11Z); a lane reads its
queue and the lead's rulings before it releases itself blocked (11:29Z);
the pool script catches an agent's error (12:33Z); a fix that would
change a registered difference the owner decided needs the owner first,
and the integrator routes it to the lead, not to a fix lane (19:37Z);
and, at 00:10Z on 2026-12-08, PL.150's rule.

**Q, again.**

- Coverage: every sub-phase keeps its landing, 90G in L4 and 90H in L5;
  L4 gains PL.149 (1), and L5 PL.149 (2) and (3).
- Locked choices: PL.150 makes `0.2.3` a regression oracle: the whole
  corpus is still compared and equality is the default, but a difference
  that is no defect becomes a release-note line and, on a corpus cell, a
  register row the lead approves (stop point 10); depth limits keep
  thresholds of their own; Python tests are ported only where they are an
  invariant's only check; `0.2.4` drops CPython 3.12 (PL.149 (2)). The
  trust boundaries, deterministic diagnostics, Gate 2, natural CI,
  privacy and identity rules are unchanged.
- Budget: P90's actuals are not tallied (S); Stage 2 has used about a
  quarter of its D300,000.
- Order: L4, then the owner's approval of `0.2.4` with the `90-SW` sheet,
  then L5; PL.149 and PL.150 add no landing and move none.
- Safe execution: fields 12–14 with stop points 2–5, 10–12 and 16, stop
  point 10 as PL.150 reads it; stop point 9 under PL.148 (3) for pushes
  that change `rust/`. The acquisition consolidation is reserved again
  here, for L5, on PL.149 (4)'s reading.

## Macro rounds (the initiation gate's FULL tier)

**Round 1 — R A C → B J0 → D E F G → H I S.**

- **R, review.** (1) The freeze landed on the owner's word and `0.2.3` was
  published with no failed gate (PL.137); its recapture differs from the
  freeze only in version strings and code identity. (2) The sandbox
  reached the compile corpus, LSP, `api.compiler` and the bundles equal;
  the 595 DuckDB cells wait for `2.0.1`; no `todo!()` is left. (3) The
  platform runs found test-data and platform defects only, all repaired in
  the sandbox, and a real Python regression, `create_reference_sink`
  failing to import on Windows since `aee68173`, repaired on `main`
  (`d3fdcdec`), so the twins run in both directions. (4) PL.128 cut the CI
  from about 37.5 to 16.0–19.8 minutes. (5) The ten-slowest profile was
  NOT_RUN in Phase81, Phase82 and Phase83 for lack of a PL.07 reading.
  Lessons taken: bind each platform expectation to its platform and keep
  paths portable (80-2); rebuild the candidate on `main` and rehearse the
  real launch before each Gate 2 (79-3); one commit per shared resolution
  (80-4); bound each universal sentence by the code (82-1); place each
  claimed repair at its line (83-1); settle the trust questions at Gate 1
  (83-2), which this Gate 1 did for the pushes and the SQLite identity.
- **A, capabilities.** Present in the sandbox: the second build entry, the
  dispatch with no fallback, the code identity over every RECORD-listed
  file, a 33-crate workspace, the A/B harness with masks, the
  four-platform workflow, hash-pinned build tools, the crate-graph tool,
  L1's tests witnessing, the release recipe's draft. Missing: R-W9-53's
  alignment (`identityalign`), L1's and L2's subsets (`landsplit`), the
  18-job candidate and its rehearsal (`ci17`), landings 0015 and 0016, the
  L2 and L3 sandbox-path tests' repairs, PL.123's campaign, and a PL.07
  reading.
- **C, cost.** P90 `C45/F700/D16,000/S6` through L4; Stage 2's own
  D300,000, about D35,090 used. Wall time per landing: Gate 2 about 21–25
  minutes plus the native checks and the corpus pass, natural CI about 20
  minutes held by sharding, review and repairs.
- **B, J0, the stage goal.** Rust's native build on `main` layer by layer,
  proven equal to `0.2.3` byte for byte, then `0.2.4` with the native
  build as the only implementation. Success at Phase90's end: `0.2.4`
  published from a naturally green `90-PG` head, on four platforms. It
  does not include new features, the optimizer, Phases 84–89 or a native
  artifact in a `0.2.x` before `0.2.4`.
- **D E F G, mission, scope, readiness, external evidence.** Mission and
  scope above; readiness: field 28; G: the
  [external references](#external-reference-records).
- **H I S, risks and deferrals.** The three highest risks are the
  [Risks](#risks)' first line. Deferrals, each with its owner and latest
  point: field 28. Stops: [Stop points](#stop-points).

**Round 2 — J V K L → Q.** J: [Acceptance](#acceptance). V: its regression
line. K, the agents' short rules: lanes never write the canonical worktree
or `main`; the lead lands; sandbox output enters `main` only through Gate
2 and natural CI; never read the owner's configuration; scratch under
`~/.pietto-host/tmp/`; every failure kept. L:
[Closure and handoff](#closure-and-handoff). Midpoint:
[after L3](#midpoint). Unfreeze: none; the Rust stage does not unfreeze
Phase82, and a behaviour change is a registered repair under PL.100 (iii).
**Q**: every sub-phase 90A–90H has a landing; the locked choices are the
Gate 1 record; the medians sit inside P90; each landing depends only on
earlier landings and owner answers, with no cycle; safe execution is
fields 12–14 with stop points 2–5, 10–12 and 16.

## Initiation-gate fields

| # | Field | Binding |
| ---: | --- | --- |
| 1 | Live authority | Gate 0: `a3f6f748` (tree `79897c30`) equal to `origin/main` and `git ls-remote`, clean, no Git operation, natural CI `47429568599` success, CI health NOT_OBSERVED; `AGENTS.md`; the rows that the Gate 1 record cites; the roadmap's Phase90 scope; the freeze record and the Phase82 and Phase83 completion audits. The sandbox is evidence, never authority (PL.112) |
| 2 | Outcome | Users of `0.2.x` see no change until L5, and no `0.2.x` before `0.2.4` carries a native artifact; on `main` each landing brings a native build equal byte for byte on each claimed key; at L5 `0.2.4` makes it the only implementation, with wheels for four platforms. Not: new features or spellings, the optimizer, the declared-key field, Nullability v2, Phases 84–89 |
| 3 | Semantic model | Preserved, not changed: the reference is `0.2.3` on CPython 3.13.13 with every later repair registered; until `90-SW` the authoritative roots stay the Python implementation's live semantic analysis and the frozen contract pages; the native build re-decides nothing |
| 4 | Identity | Code: a native install's identity is its build digest while every RECORD-listed Pietto code file and the ANTLR runtime `4.13.2` match and no unlisted `.py` file lies under the package, else a native digest computed as the pure build's, so that after an edit it answers as a pure install does (PL.139 (1): R-W9-52, R-W9-53); a pure install keeps its `.py` bytes; each refuses the other's bundles and jobs (PIE-R1005, PIE-R1009). The `postgres_adbc` driver library checked against its RECORD (PL.138 (3)). Bundle producer fields and SQLite engine-identity fields masked and registered per cell (PL.125 (1), PL.138 (8)). Route keys: a build-time table inside the identity, no environment variable and no runtime fallback. Divergence classes R-REPAIR, R-ADD, R-OPEN, R-CPY, R-LAG and masked. Forbidden: equal bytes minting semantic identity; a first or last winner in the register |
| 5 | Construction states | A landing is a sandbox candidate, then rebuilt on `main`, then Gate 2 sealed, pushed and naturally green; only the last makes `90-C1` or `90-CP` a `main` event. A key goes live only when its family is equal outside the register. `90-PG` is the switch head's natural CI after L4's rehearsal; `0.2.4` only after it. An unregistered difference blocks publication |
| 6 | Proof posture | Asserted: the PL rows and the lead's R-W9 rulings. Derived: the crate graph, its 50 port inversions and the landings' crate sets. Observed: the integrator's measurements, the platform runs, the recaptures. Verified: nothing native on `main` yet; each landing's Gate 2 and natural CI. Unknown: CI health (NOT_OBSERVED); the wall with heavy crates on `main`; DuckDB `2.0.1`'s 595 cells; the `manylinux_2_28` compiler; the release recipe's double-build time. Disproven: r19's 44–47-week schedule |
| 7 | Layer ownership | One crate per Python layer, 33 crates; only `pietto-native` depends on PyO3. Each new fact in one owner: the route table and identity in `pietto-native`'s build; dispatch in `src/pietto/_dispatch.py`; CPython value behaviour in `pyvalue`; drivers in `pietto-drivers` and the ADBC loading in `pietto-adbc`; the Windows DACL in `pietto-winfs`; the Arrow C Data import in `arrow_ffi.rs`; the two-SQLite guard in the crates that open a store, a sink or a `sqlite_file` database |
| 8 | Dependency direction | Crates depend only downward; no compile-side crate depends on a runtime crate; the crate graph check fails on an upward edge, a member without workspace lints other than the three `deny` exceptions, or PyO3 outside `pietto-native`. Python: `pietto.execution` imports `_project` only; the shell holds no logic |
| 9 | Versioning and migration | Until `90-PG` the native build changes default output only for parity; new public names wait for 90G; no breaking item lands. A `0.2.x` after the freeze was to add compatibly only (PL.100), but before the first stable release no release owes compatibility with an earlier one (PL.150), so the `0.2.x` freeze promises bind neither the switch nor the `0.2.x` releases after it (PL.152); `0.2.4` is the parity switch plus PL.109 (7)'s retirements (PL.117, PL.152 (1)); no migration of bundles or jobs across implementations (PL.101 (1)); no support window follows `0.2.4` for the releases before it (PL.100 (ix), PL.152 (1)); the next breaking release is `0.3.0`, after the work of Phases 84–89 has shipped (PL.152 (2)) |
| 10 | Requirements vs capabilities | Native qualification only on the frozen matrix; the Rust build's SQLite qualified by its own campaign on the release recipe's linux-x86_64 wheel before L3, Linux x86-64 only (PL.138 (8)); DuckDB's exact qualified identity (r19's 3.4 default); drivers requalified as r19's 3.5 says; a CI skip or a sandbox measurement qualifies nothing |
| 11 | Interchange | New: Python and `pietto._native` through PyO3, with argument records in and `(exit_code, stdout, stderr, written)` out; Arrow through the C Data Interface by PyCapsule, the data path PyArrow's for interop (PL.138 (2)); the hand-written IPC encoder, fail closed outside Pietto's shapes; the ADBC C interface to the user's PyPI driver (PL.138 (3)). Not crossing: Python objects as authority; panics, which the silent hook turns into `PanicException` |
| 12 | Execution | Moves to Rust at L3: `postgres_rows`, `postgres_adbc` through the real driver, `mysql_rows`, `sqlite_file` and `duckdb_arrow`; resources stay caller-supplied; campaigns under PL.14's slot locks; nothing native connects to a database before L3 |
| 13 | Resource lifecycle | Contracts unchanged, ported: the workspace lock order (publisher, generation lease, SQLite writer), bounded workers, frozen pyclasses with internal locks, the GIL released and signals polled in seams; the runtime-liveness twins before L3. Lanes own their scratch, the lead removes candidate refs, containers hold PL.14's locks. Phase-end acquisition consolidation is reserved at Gate 0 and again at the midpoint, and done before L5's audit-only boundary and seal with the bounded ten-slowest profile; the native harness and witnesses are new acquisition |
| 14 | Security and trust | Live from L1: the code identity and dispatch; from L2: trusted package loading, configuration TOML, path trust, the output writers with the Windows DACL, LSP's stdio; from L3: TLS, SCRAM-SHA-256 only, channel binding, the caller's CA, no credential in argv or logs, the job store and sink with the two-SQLite guard, the ADBC driver library's RECORD check. Supply chain under PL.120 (11): licences, exact versions 14 days old, checksums; the vendored `duckdb` with its reviewed patch. Workflows read-only, SHA-pinned, without secrets. A privacy scan in each landing, since a push publishes the fixtures. Never read the owner's configuration |
| 15 | Algorithms | A hand-written recursive-descent parser with ANTLR-like recovery, kept equal to `Pietto.g4` by a generated oracle; one arena per public call with `NodeId(u32)` and a bit set of verified nodes; a stable diagnostic merge; insertion-ordered maps wherever Python's dict order is observable |
| 16 | Complexity | R11's values on the frozen tree are the reference; the sandbox stays within r19's 4.1 default: the parser's depth calibrated and only over-refusing, JSON's measured, TOML emulating the 1000-frame budget. Build: the wheel with DuckDB about 48.7 MB; DuckDB's cold build 551–599 s; full `cargo test` 50.6–62.7 minutes cold on runners; a native identity check 3.3–3.6 ms a call against the pure 27–29 ms |
| 17 | Invalidation | A behaviour change on `main` gets a Rust twin, registered as R-REPAIR after `0.2.3`; a change to a patched file reruns the series' apply and the candidate's rebuild; a toolchain or crate upgrade reruns the full corpus; a compiler change in the pinned image reruns the SQLite campaign |
| 18 | Cache | Cargo's `target/` and CI's cache keyed by `Cargo.lock`, the toolchain and, from L2, all of `rust/` are build caches, never authority, and never in the release recipe's wheel jobs; the identity's digest cache is keyed by path and file metadata within one process (R-W9-50); sandbox baselines are observations |
| 19 | Concurrency | Python's ordering and determinism reproduced; bounded runtime workers with the same lock order; the two-SQLite guard fails closed where it detects an overlap (PL.138 (1)); R-W9-35 (b) a registered difference; timing journeys measured at load below 8 |
| 20 | Diagnostics | Codes, texts, locked orders and locations byte-equal; the 143 pinned recovery texts in the corpus; a panic never reaches stdout or stderr as bytes; the guard's details are R-W9-43's words (PL.139 (3)); the native answers after an edited install aligned with the pure install's under R-W9-53 before L1's push, with no register row |
| 21 | Inspection | `check`, `explain`, LSP and the package inspection stay read-only; native inspection is only `_native.routes()` and `code_identity()` |
| 22 | UX | `NOT_APPLICABLE`: Phase90 admits no spelling and adds no surface, the native build being invisible until L5 except to developers who install the second build entry; owner: the first Gate 1 that admits a spelling, a phase of 84–89 on Rust (PL.117). The CLI's text target is r19's 7.1 default, any width |
| 23 | Conformance | Normative: the frozen contract pages and the support matrix; R1's corpus with `0.2.3`'s results; R1–R13. Independently checked: each landing's comparator output, never the author's; the generated-oracle parser gate |
| 24 | Differential and fuzz | O1 the pure build of the same tree, O2 the `0.2.3` wheel by its SHA-256. Families: the compile corpus's 73,061, `api.compiler`'s 1,348 and the bundle's 674 among them, LSP's 1,099 and 131, the engine's 1,212, the execution class's 2,139 and the 939 cells in process; a held-out parser mutation set of at least 400; two captures in reverse order with another hash seed; on `main` an unregistered difference blocks |
| 25 | Packaging | The second build entry: `[tool.maturin]` beside `uv_build`, `pietto._native`, the marker in RECORD, an abi3 `cp312` wheel with PyO3 `=0.30.1`, Rust 1.100.0 and maturin 1.16.0 by hash, `--locked` everywhere; the pure artifacts change inertly at each landing, so each Gate 2 runs the package checks, and L1 adds the guard that the pure wheel carries no native file; the back end moves to maturin at `90-SW` |
| 26 | Support matrix | Phase82's matrix governs every `0.2.x`; the four platforms are `0.2.4`'s, qualified only on the frozen matrix; abi3 floor 3.12 until L5, 3.13 from `0.2.4`, which drops 3.12 (PL.149 (2)); validation wheels with runner tags are not publishable; L5's breaking list checks free-threaded installs |
| 27 | Release | No `0.2.x` before `0.2.4` carries a native artifact (r19's 4.2 default); `0.2.4` only at L5 with the owner's approval and the `90-SW` decision sheet (PL.152 (1), PL.153 (1)); until `0.2.4`, native-only fragments wait in `docs/release-notes.d/native/`, and `0.2.4`'s release commit assembles them with the others (PL.138 (4), PL.152 (1)); rollback by a child commit or by removing keys until L5, forward fixes only after `0.2.4`, in a later `0.2.x` |
| 28 | Readiness and deferrals | Closed: the freeze, `0.2.3` (PL.137), both recaptures, the Phase82 and Phase83 audits, every question of this Gate 1, the twin of `6e2883f3`, R-W9-52's coverage, L1's test witnesses, the crate-graph tool, the hash pins. Before L1: `landsplit`'s subset rebuilt on `main` and equal; the 18-job candidate rehearsed on `rust-ci/**` (`ci17`); platform candidate v5 green; R-W9-53 landed, so that the native answers after an edited install equal the pure install's (the lead; stop point 16); the sandbox's state rebound; the native toolchain in the host's environment record; the acquisition consolidation reserved; at most 3 open R-LAG rows. Deferred with owners and latest points: r19's 4.2 (the owner, the first `0.2.x` after L1), whose default held, the switch `0.2.4` being that release (PL.152 (1)); the linux-aarch64 SQLite check (the lead, before L3), run in L3's third rehearsal (PL.148 (4)); Stage 2's total (the owner, after the two-week report); r19's 2.7b (Phase86's Gate 1), 2.7c (MC2's opening Gate 1), the process for Phases 84, 87, 88 and 89 (Phase84's Gate 0); the ten-slowest profile owed by Phases 82 and 83 (L5's acquisition consolidation, on the PL.07 reading of PL.149 (4)). Answered on 2026-12-05: r19's 3.1 and 3.5 and the release wheels (PL.141); the `90-SW` sheet's SW-03, SW-04 (iii), SW-07 with the PACKAGE_ROOT `def` and `relationship` items' review, SW-09, SW-10, SW-13, SW-14, SW-16, SW-17 and SW-23 (PL.143); on 2026-12-06: SW-19, CI topology 6 (PL.145); on 2026-12-07: DuckDB's extensions, the shadowing psycopg and Teach's four nodes (PL.147), and SW-27, SW-08, SW-19 again, SW-15 and the forged-input tests (PL.148); on 2026-12-07 and 2026-12-08: RG-D-L3N2-2, SW-28, SW-26 and SW-17's reading (PL.149) and the alpha compatibility rule (PL.150); on 2026-12-08, for L5: SW-11 and the next phase's draft (PL.151), the switch's version (PL.152), SW-01, SW-02, SW-04, SW-05, SW-06, SW-12 and SW-08 again (PL.153) and `AGENTS.md`'s text (PL.154) |
| 29 | Slice route | L1 → L2 → L3 → midpoint (moved after L3, see [Midpoint](#midpoint)) → L4 → the owner's approval → L5, each landing one batch with one commit per slice; L2 and L3 may be rehearsed on `rust-ci/**` while the previous landing waits for its CI. Non-goals: field 2's |
| 30 | Repair and stop | P90 under PL.15 through L4; Stage 2's D300,000 hard and separate; [Stop points](#stop-points); a failed Gate 2 repaired and run again on the new tree; a failed natural CI kept and repaired in a child; a platform-only failure reproduced on `rust-ci/**` first; every failed run kept and counted |

## External-reference records

| # | Field | Google's `migrate-to-rust` skill | PyO3 0.30.1 and maturin 1.16.0 | Bundled engines and drivers (SQLite 3.53.1 through `rusqlite` 0.40.0; DuckDB `1.20000.2` to `1.20001.0`, vendored with one patch; `arrow-rs` 60.1.0; the ADBC C interface with `adbc_core` and `adbc_ffi` 0.25.0) |
| ---: | --- | --- | --- | --- |
| 1 | Snapshot/date | Read 2026-11-29 | Pinned 2026-11-28; in use since 2026-12-02 | The sandbox's lock of 2026-12-04 |
| 2 | Problem/constraints | Numeric kernels, speed first, an ε tolerance | One cdylib in a Python package, abi3 | Python's drivers and engines replaced by Rust, bundled C or C++, or the user's driver library |
| 3 | Semantic/identity model | Parity by seeds within ε | Python's object model at the seam; panics become `PanicException` | An engine's identity is its version, source id and compile options (PL.123, PL.138 (8)); a driver library's, its RECORD bytes |
| 4 | Layering | The Stage 0, 1 and 2 flow | Only `pietto-native` touches PyO3 | Behind `pietto-drivers` and `pietto-adbc`; no ambient lookup |
| 5 | Algorithms/complexity | SoA, SIMD, PGO | — | DuckDB's C++ build 551–599 s cold |
| 6 | Interface/version | The skill's text | Exact pins, abi3-py312 | Exact pins at least 14 days old; DuckDB's pending C API deprecated since v1.0.0 |
| 7 | Testing/lifecycle | A self-heal loop and telemetry | Built by CI on each platform | Requalified under PL.123 and r19's 3.5; the 595 cells after each DuckDB upgrade |
| 8 | Pitfalls | `panic = "abort"` kills the host; `target-cpu=native` | The default panic hook writes to fd 2, so the hook is silent | Two SQLite copies in one process; DuckDB's `python_*` settings; a removed C API |
| 9 | Disposition | Adapted in the sandbox only (PL.112) | Adopted | Adopted, with registered differences |
| 10 | WHAT_NOT_TO_COPY | The ε tolerance, file-size caps, PGO before parity, `abort` | `panic = "abort"`; selecting features by environment variable | System libraries; zig in a release; an emulation of a driver Pietto does not own (PL.138 (3)) |
| 11 | Owner affected | The Stage 2 sandbox | L1's shell; L5's back end | L3's drivers and jobs; L5's release trust |

## Closure and handoff

Phase90 closes with L5's completion audit after `0.2.4`'s publication and
the phase-end acquisition review. It records each landing with its rework,
the three acceptance layers and regression, the register's rows by class,
the corpus comparisons, the ledger's use against P90 and L5's own figure,
the review cost of each landing, the measured CI wall against the
20-minute line, the applicable CI health, the acquisition review with the
bounded ten-slowest profile, Gate 2 durations, lessons and the untaken
items. Its handoff gives Phases 84–89 the Rust core and `0.2.4`, with the
breaking queue for the next breaking release, `0.3.0` (PL.117, PL.152 (2));
gives the extension
the vocabulary export; and gives the lead the register's open rows and the
vendored `duckdb` crate if it is still in place. The
[completion audit](completion-audit.md) records it.
