# Phase86 route — sparse beyond 4,096 and the domain-adapter rulings

Phase86 owns row 86 of the [roadmap](../../roadmap.md#future-roadmap-v6),
RDKit, geospatial, sparse, DLPack and device-framework adapters. Under
[PL.161 (4)](../../decisions.md#phases-84-to-89-and-the-external-review--owner-answers-2026-12-12)
it delivers one function, `pietto.interop.to_scipy_coo`, gives DLPack a
ruling and one paragraph of Pietto facts, and turns the other subjects
into deferral rows. It adds no dependency, extra, pin, crate, `unsafe`,
PIE code, platform claim, `Cargo.lock` or `uv.lock` change, and changes
no Pietto syntax, CLI, JSON, SQL or compile output. The six functions of
[`pietto.interop`](../../interop.md) keep their behaviour, texts and order.

The Gate 1 draft, the owner's sheet, SP1's record and the lead's rulings
of 2026-12-12 are working records outside Git; this route binds what they
decide for Phase86.

## Gate 0

Gate 0 binds `main` at `b00496feb`, the CI repair after the `0.2.6`
release commit and its post-release documentation, equal to origin, clean,
with no Git operation, whose natural exact-head CI `49067823080`, push/main
attempt 1, passed all 43 jobs; native validation and the validation runner
rows are rebound. CI health: NOT_OBSERVED, since PL.07's read-only token
is not on the host and no lane reads health artifacts (lead ruling G9).
The Gate 1 draft's external records are not re-fetched, since no landed
page cites them (the lead's ruling P86-1). It consumes the
[Phase90 completion audit](../phase-90/completion-audit.md) (2.7b), the
[Phase80 completion audit](../phase-80/completion-audit.md) (DLPack and
devices) and the [PC and PC2 audit](../../package-compilation/completion-audit.md)
(the dead extension-catalog code stays with its follow-up). SP1, a spike on
`scipy==1.18.1` and `numpy==2.5.5` run on 2026-12-12 outside every
repository, binds the shape bound below; it reruns only if either pin
moves. Phase-end acquisition consolidation is reserved for S2.

## Gate 1 record

| Id | Rule in this route | Where |
| --- | --- | --- |
| PL.161 (4), P86-1 = A | `to_scipy_coo(batch, row, column, value, shape)`, frozen beside `to_scipy_csr` and not alpha: each dimension `0` to `2**31 - 1`, since SciPy 1.18.1 still uses int32 indices as measured; int32 coordinates in strict row-major order; the value field's dtype kept; one entry per record, zeros and `-0.0` as given; a repeated coordinate refused, never summed; copied, writable arrays sharing no memory with the batch; `has_canonical_format` set only after Pietto's own order check. It revises D80.03's "each shape dimension at most 4096" for `to_scipy_coo` only: D80.03 keeps its text, `to_scipy_csr` keeps 4,096 and PL.47's choices stand. DLPack: a ruling and one paragraph, no capsule export and no zero-copy promise. Geospatial, RDKit and devices: deferral rows. One corpus cell moves, registered R-OPEN | S1, S2 |
| PL.161 (4), P86-2 = A | Ledger P86 `C12/F60/D1,250/S2` under PL.15 | [Budget](#budget) |
| PL.161 (8), P86-3 = A | A sandbox lane beside Phase84's, as a batch of its own or within a batch ready at the same time; pushed once it passes Gate 2, its completion audit's documentation commit included; released with the first `0.2.x` that carries it, under `0.2.5`'s conditions; a change of version line, scope, bytes or channel returns to the owner | [Batch](#batch-and-push) |
| PL.161 (4), the lead's readings | Each deferral row has the owner, a named use case as its precondition, and the next breaking release's Gate 1 as its latest point, `0.3.0`'s Gate 1 in today's tree; PL.109 (2)'s choice between waiting for Rust and thin glue (r19's 2.7b) is overtaken: an adapter follows PL.138 (2)'s split, checks and refusals in `pietto-interop` and the library calls in the PyO3 shell, data through PyArrow | S2 |
| D80.02; D80.04; D80.05; AD80.01 | No zero-copy, whole-result or thread-safety promise; standard exceptions only; no combined extra; placement in `pietto.interop` | S1, S2 |
| PL.47; PL.40 D5 A | The Phase80 refusals the owner kept stay; no Windows or macOS claim for the `interop-*` extras | S1 |
| PL.150 (2) | `0.2.3` is the regression oracle; the moved cell's row is the lead's, with PL.161 (4) as authority | S1 |
| The lead's rulings G1, G2, P86-1 | The route lands as commit 00 of Phase86's first batch; the release that adds `to_scipy_coo` is written `0.2.7`, and the carrying release commit corrects it; Phase86 is its own series `landings/P86`, joining whatever batch is ready with it; no decision rows beyond PL.161 (4), the lead's readings in this route; estimates go to the owner in Toronto time | S0, S1 |
| Lead (report lines the owner took) | DLPack states Pietto facts only, with no witness; PL.138 (2)'s PyCapsule data path gets an owner and a latest point; the new function inherits the interop support cells | S1, S2 |

Not in Phase86: domain semantics (molecule, geometry, CRS, tensor),
SQL-side extensions (D76.11), GPU or device memory, a DLPack export, new
dependencies or platforms, whole-result helpers and any change to the six
functions.

## Acceptance

Each item is checked as true (what a user observes), present (the
material) and connected (the path end to end).

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| 86-J1 | A batch becomes a canonical `coo_array` of the given shape: int32 coordinates in strict row-major order, the value dtype kept, `nnz` equal to the row count, zeros and `-0.0` kept, no memory shared with the batch, writable, `has_canonical_format` true; shapes `(0, 0)`, `(4097, 4097)` and `(2**31 - 1, 2**31 - 1)` accepted, `2**31` refused; permuted records give identical arrays; up to 4,096, `.tocsr()` equals `to_scipy_csr`; every refusal in [Errors](../../interop.md#errors)' order with its exact text, never summed; zero rows; the batch stays open and the array outlives `close()` | `pietto-interop`'s tests with a forged host; `tests/test_results_interop.py`; the installed `interop-scipy` consumer in `tests/_pietto_results_interop.py` | [Interop](../../interop.md), `README.md`, the policy's names, `__all__` and the docstring, the capabilities and support-matrix wording, RG-P86-1, fragment `86-s01` |
| 86-J2 | Each sentence of the DLPack paragraph is a Pietto fact that code or an existing test shows; nothing describes NumPy's or a consumer's DLPack behaviour | `to_numpy`'s installed `interop-numpy` cells | [NumPy](../../interop.md#numpy); the device deferral row |
| 86-J3 | Each of row 86's five subjects has one ruling (delivered, answered by the paragraph, or a deferral row), and so do 2.7b, PL.138 (2)'s PyCapsule path and Phase80's devices | [Deferred subjects](../../roadmap.md#deferred-subjects); [status](../../status.md) | The completion audit's handoff |

Regression: Gate 2's one corpus run against `0.2.3`'s outcomes moves only
`exec.session::surface::surface/module/pietto.interop::E0`, through
RG-P86-1; no compile output changes; the six functions' tests pass
unchanged but for the signatures test's seventh name; one Gate 2 with
native validation, since `rust/` and the hashed glue change; the
independent collection count with its expected delta.

## Slices and order

| Slice | Content | Owner | C/F/D/S |
| --- | --- | --- | --- |
| S0 | Gate 0; this route (commit 00) and `docs/status.md`'s "Next" sentence; the lane briefs | lead | 1/5/150/0 |
| S1 | `to_scipy_coo`: `pietto-interop`, one shell arm and `#[pyfunction]`, one glue wrapper; tests in three owners; the interop page, `README.md`, the policy's names, wording rows; RG-P86-1; fragment `86-s01` | lane p86-s1 | 4/25/400/1 |
| V1 | Independent verification of S1 with mutants of its safety checks | lane p86-v1 | 0/6/120/0 |
| Midpoint | S1 verified: S, H, L, K and the stop list re-read | lead | in S0 |
| S2 | The DLPack paragraph; row 86's ruling and the deferral rows; the acquisition review over S1's tests; no fragment (docs only) | lane p86-s2 | 1/4/80/1 |
| V2 | Independent verification of S2 and of any S1 amend's delta | lane p86-v2 | 0/4/60/0 |
| Close | One batch-audit round, Gate 2, Gate 3, natural CI | lead | 2/10/250/0 |
| Audit | After natural CI: the completion audit with the Gate 2 duration, CI result, CI health at closeout or NOT_OBSERVED, lessons and handoff; one docs commit riding the next docs batch, or its own docs-only Gate 2 and natural CI | lead | 1/4/100/0 |

S1 runs at once; S2 drafts on paper meanwhile and commits after V1's
PASS (the midpoint), keeping S1's anchors (lesson 82-2). Each slice is
one commit; a verifier never verifies its own slice.

## Batch and push

One series, `landings/P86`: S0's route commit, S1, S2, composed on the
`main` of the day. It lands alone, or inside another batch that is ready
at the same time, with one Gate 2 and one natural CI; a failed head is
kept and repaired in a child, never rerun. The release is the first
`0.2.x` cut after that natural CI is green.

## Budget

P86's ledger is `C12/F60/D1,250/S2` under PL.15 (±50%), in the units of
lead ruling G8: a figure whose booked use reaches 80% of its ceiling
gains half of itself, the lead reports the raise to the owner afterwards,
and reaching a ceiling stops the work for the owner. The slices' shares
above sum to `C9/F58/D1,160/S2`; the reserve `C3/F2/D90/S0` takes a
second audit round or a Gate 2 repair. Lanes book C, F, D and S per
iteration; the lead books its own use at each batch close (lead ruling
G3). The release is booked on the ledger of the phase whose batch it
carries, or on none if it carries only out-of-phase batches (lead ruling
G10).

## Deferrals

Latest points read "the next breaking release's Gate 1", `0.3.0`'s Gate 1
in today's tree, which has no date until the owner names the switch
(PL.158 (3)).

| Item | Owner | Precondition (trigger) | Latest point |
| --- | --- | --- | --- |
| Geospatial adapters (points, GeoArrow or WKB, GeoPandas, CRS) | the owner | A named use case; a Bytes or geometry carrier for WKB or GeoArrow; a CRS stated as a declared fact, never inferred from values | The next breaking release's Gate 1 |
| RDKit adapters (molecules from SMILES and the rest) | the owner | A named use case, and the owner's acceptance of an in-process C++ parse whose crash is neither fail-closed nor deterministic and which may echo input on stderr | The next breaking release's Gate 1 |
| Device frameworks: GPU arrays, a DLPack or Arrow C Device export | the owner | A named use case; a GPU qualification host the owner names; a device lifecycle contract; a reviewed FFI site | The next breaking release's Gate 1 |
| Interop's data through the Arrow PyCapsule interface without PyArrow (PL.138 (2)'s "later") | the owner | A named library that wants the data without PyArrow | The next breaking release's Gate 1 |
| pydata/sparse, Binsparse, n-D sparse | the lead | A named consumer | The first Gate 1 that names one |
| SQL-side extension functions (pg_trgm, pgvector) | as D76.11's row | A Gate 1 with a named use case | As D76.11's row states |

Inputs handed on: to Phases 87–89, a threshold operator or an
approximate-index form is never equivalent to an exact form, and an
approximate index's existence never makes it so; CRS, SRID and extension
versions are declared facts if a domain type ever enters the compile
chain. Whether a unique index or key proves uniqueness is Phase87's
subject, not Phase86's.

## Stop points

Phase86 stops for the lead, and the lead asks the owner where the item is
the owner's, when:

1. a corpus cell other than the `pietto.interop` surface cell moves;
2. a crate, dependency edge, Python dependency, extra, pin, lock change,
   `unsafe` or PIE code becomes necessary;
3. an installed cell, or a rerun of SP1 after a pin move, contradicts the
   contract above, above all its shape bound;
4. a sentence needs a new promise (zero-copy, device, mutability,
   framework support);
5. a domain or device adapter is asked for without an owner's answer;
6. a figure reaches its ceiling after PL.15;
7. another landing moves a seam: `pietto-interop`,
   `pietto-native/src/interop.rs`, `api.interop`, the interop page's
   headings or RG-P86-1.
