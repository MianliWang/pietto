# Phase85 route — shared dependencies by exact identity

Phase85 owns the roadmap's row 85, "Dependency solver/canonical
lockfile/reproducible resolution", and PC's row that sends diamonds and
version solving here. Under PL.161 (the owner's answers of 2026-12-12,
sheet section P85: 1 A, 2 A, 3 A) it opens exact shared dependencies,
rules on the solver and the lock file, and states and witnesses
reproducible resolution. It adds no manifest or configuration key, file,
command, JSON member, diagnostic kind, PIE code, crate, dependency edge or
`Cargo.lock` change. The Gate 1 draft, its sheet and the spikes' records
are working records outside Git; this route binds what they decide.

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

Phase85 consumes Phase84's verified package reader and fetcher. The
shared-dependency checks run on top of the fetch slices in the same batch.

## Gate 1 record

| Id | Rule in this route |
| --- | --- |
| PL.161, P85-1 A | Exact sharing only. Entries share one package when they name the same namespace, name, version and `sha256` and their paths resolve to the same project-relative directory; every edge is kept and every pin checked; any other convergence stays a `project_path` conflict naming every entry that reached the package. No solver (deferred, root overrides first), no lock file (the pin chain is the lock), reproducible resolution documented and tested. Fetch's two trust rules: a mount the root declares is fetched only by the root's entry, and a differing third-party version or pin is refused before any write; a shared mount that only third parties declare is fetched by the first entry that reaches it in the walk, every entry's pin checked against the bytes |
| PL.161, P85-2 A | Ledger P85 `C12/F70/D1,300/S2` under PL.15 ([Budget](#budget)) |
| PL.161, P84-N1 A, N2 A | Bound the host a transitive shared mount's `source` may name; no redirects |
| PL.150 | The longer conflict evidence, the retired diamond text and the corpus cells below are recorded differences |
| Lead (report lines) | D5 alias guard (one directory at two project paths is a conflict); D7 complete evidence list; D8 `Diamond` deleted; D10 the `plan.vectors` `diamond` line moved to a native case; D11 no new test owner |

Not in Phase85: version selection, ranges, overrides, a lock file, a pin
or graph command, a package-qualified module path, a shared store, two
versions of one identity, and any network or runtime change beyond
Phase84's.

## The rule

The load planner judges an occurrence that reaches an already loaded
package against that package's accepted occurrences:

| Case, in order | Verdict |
| --- | --- |
| The directory is still on the walk's stack | cycle |
| Coordinate or pin differs from the loaded package | conflict |
| The declarer already has an accepted occurrence for it, and this one differs (path spelling or `source`) | conflict, `incompatible_occurrences` |
| The declarer already has an identical accepted occurrence | extra edge |
| The declarer has none, and the resolved path is the package's mount | **shared: an edge to the one package** |
| The declarer has none, and the resolved path differs | conflict, `incompatible_occurrences` |

One identity in two directories stays a conflict, so a tree holds one
package per `package:` target. Every condition is a property of the set
of occurrences, not of their order: the verdict is the same under every
declaration order, while a refused tree's first refusal may follow it.

## Slices

| Slice | Lane | Content | Owner crates |
| --- | --- | --- | --- |
| S0 | lead | Gate 0; rows P85.01 onward; the spikes' corpus finding recorded | — |
| S1 | p85-s1, verified by p85-v1 | The planner rule, the alias conflict, the complete evidence list, `Diamond` deleted; J1, J2's Python cases; the package page's and JSON v2's sentences; fragment `85-s01` | `pietto-package` |
| S2 | p85-s2, verified by p85-v2 | Fetch's two trust rules and per-mount placement; J3; the reproducibility paragraph and its witness; the roadmap's rulings and deferral rows; J4; fragment `85-s02` | `pietto-fetch`; docs |
| Midpoint | lead | When S2 is verified: S/H/L/K/Q; CI health | — |
| S3 | lead | Acquisition consolidation; completion audit with CI health; handoff | — |
| Close | lead | Batch audit; Gate 2 (joint with the fetch batch's when joined); Gate 3; natural CI. This batch excludes a release. | — |

S1 precedes S2; both edit `docs/project-package.md`. S2 builds on the
fetch series once Phase84's S3, which brings `source` fetching, is
verified. Each slice is one commit.

## Acceptance

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| J1 planner | Equal coordinate, pin and resolved path share one plan entry with every edge, for two and three declarers; each refusal variant (another version, pin, directory, project path for one directory, a declarer's differing repeat or `source`) refused with its exact text under both root orders; every acyclic shape over a root and three packages, under every per-manifest order, matches a reference model with one verdict | `pietto-package/tests/package_compilation.rs`; `pietto-project/tests/package_resolution.rs` | `docs/project-package.md`'s rule, refusal list and planner paragraphs; JSON v2's sentences |
| J2 end to end | The three-package tree passes `check --project`; `emit-sql --project` equals the same modules in a `schema_version = 2` project; `fmt`, `explain`, `compile_query` and `pietto lsp` read it; relocation and swapped declarers give identical bytes; a stale pin in either entry is refused naming the stale declarer | `tests/test_project_package_compilation.py`; `tests/test_cli_project_check.py` | Fragments; roadmap rows |
| J3 fetch | A shared dependency is placed once and accepted; a root-declared mount reached first through a third party is taken by the root's entry under both orders, and a third party's `source` gets no request; a differing third-party entry is refused before any write under both orders; a placement refused on one branch is refused under every order, leaving nothing created | `tests/test_project_package_fetch.py`; `pietto-fetch` tests | "Fetching dependencies" |
| J4 example | The package page's three-package example compiles; a stale `model` pin in `queries` is refused naming `queries` | Run by J2's owner | The package page |

Regression: one corpus run in the Gate 2 against `0.2.3`'s outcomes moves
0 register rows. The 0.2.3 corpus holds two package-diamond trees; the
five cells of `harvest-project/120f92471068713e` (check JSON and text,
`fmt --check`, explain JSON and text) change bytes, from the diamond
refusal (exit 2) to the root module's own PIE-P1000 diagnostics (exit 1),
and stay matched under RG-PC-1, RG-PC2-1 and RG-PC2-3; the five of
`harvest-project/0259059d1e17d632` (schema 3) do not change. Any other
moved cell is a stop.

## Stop points

- A corpus or compile-output cell moves outside the diamond trees and the
  longer conflict texts.
- A verdict differs under a declaration order, or an accepted tree's
  output differs under an order or a relocation. With the same streams
  available and both placements supported on the host, fetch must admit
  the same graph and place the same bytes in either order. The [source
  rules](../../project-package.md#fetching-dependencies) determine which
  location is tried and whether the placement is available.
- Version selection, overrides, a lock file, a new key or a new kind is
  needed.
- Phase84 changes its duplicate rule, `_occurrence_text`, or fetch's walk
  or placement rule.
- A ledger figure reaches its ceiling after PL.15.

## Budget

P85 `C12/F70/D1,300/S2` under PL.15 (PL.161). Shares, planning figures:

| Position | C | F | D | S |
| --- | ---: | ---: | ---: | ---: |
| S0 (lead; the spikes' D53 included) | 1 | 3 | 120 | 0 |
| S1 (p85-s1) | 5 | 24 | 400 | 1 |
| S1 verification (p85-v1) | 0 | 10 | 80 | 0 |
| S2 (p85-s2) | 2 | 10 | 200 | 0 |
| S2 verification (p85-v2) | 0 | 8 | 60 | 0 |
| S3 (lead) | 1 | 5 | 120 | 1 |
| Batch audit share | 0 | 2 | 50 | 0 |
| Gate 2 repairs | 2 | 3 | 120 | 0 |
| Own batch's release (freed if Phase85 joins the fetch batch) | 1 | 5 | 150 | 0 |
| **Total** | **12** | **70** | **1,300** | **2** |

## Deferrals

| Item | Owner | Trigger | Latest point |
| --- | --- | --- | --- |
| Version selection: root overrides first, then minimal version selection | the owner | a named tree blocked by version or layout skew between two independent publishers that re-pinning cannot fix | `0.3.0`'s Gate 1 |
| Ranges, a version index, PubGrub-class solving | the owner | an index exists | the Gate 1 that opens an index |
| A lock file (derived and checked, never trusted input); whether it records locations; whether fetch reads it | the owner | version selection opens, or a named consumer needs a whole-graph record across a boundary | the Gate 1 that opens version selection, else `0.3.0`'s Gate 1 |
| Two versions of one identity in one tree | the owner | a versioned or aliased `package:` spelling | `0.3.0`'s Gate 1 |
| A shared store outside the root; loosening fetch's placement rule | the owner, with the package-qualified path row | a package-qualified module path | `0.3.0`'s Gate 1 |
| Catalog and capability-profile pinning | the phase that restores `[capability_environment]` evaluation | that phase | its Gate 1 |

## Closure and handoff

The completion audit records the ledger's use per lane, CI health at the
start, midpoint and closeout, and the lessons. It hands the deferral rows
to the owner's `0.3.0` Gate 1, nothing to Phases 86 to 89, and the
package cache row unchanged to the tentative Phase91.
