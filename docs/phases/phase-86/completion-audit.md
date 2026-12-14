# Phase86 completion audit

The [route](route.md) covers sparse output and the DLPack decision under
PL.161 (4). S1 adds `pietto.interop.to_scipy_coo`. S2 describes how to pass
an array on to a consumer. Pietto keeps its existing extras and adds no
device export.

## Evidence and acquisition

COO and CSR share field, type and coordinate checks. Each format applies
its own dimension limit. COO validates first, orders unique coordinates
and applies the same permutation to both indices and the values. A very
large sparse shape must cost space proportional to the records. CSR keeps
its 4,096 bound. The verifier exercised duplicate and unsorted coordinates,
copy semantics and the missing extra. The release consumer now exercises
both sparse conversions on its existing batch.

The independent follow-up ran 13 Rust tests, 196 Python tests and 120
consumer checks across SciPy, Arrow, NumPy, pandas, Matplotlib and Polars.
The consumers reuse the existing sparse batch and interpreter per extra.
A separate interpreter still proves the behavior without SciPy. The
module surface change has its own register entry, RG-P86-1.

On December 13 the four-commit candidate through `b801604c5`, including
the Phase89 study, passed its own 53 min 28 s Gate 2. It had no independent
push. The integrated batch repeated validation on its own wheel.

The [joint validation and profile](../phase-84/completion-audit.md#integration-and-validation)
cover this phase on the same tree, wheel and natural CI run.

S1, V1, S2 and V2 booked D137, D68, D76 and D66. Their reported subtotal
was C0/F26/D347/S0, including F10/D134 for the independent reviews.
The ledger in the route covers the phase. The subtotal excludes the lead,
the later cross-checks and the shared batch work. The handoff left no
complete command ledger for those costs.

## Lessons and handoff

A canonical flag requires a checked order and duplicate policy. A shared
coordinate validator can serve both formats without tying the larger
format to the cost of a row pointer array.

The [deferrals](route.md#deferrals) retain their owners and triggers. Any
future geometry carrier needs explicit CRS, SRID and version evidence.
Threshold and approximate searches cannot replace exact operators.
Phase87 owns key verification. The next domain or device adapter needs a
named use case and the qualification environment for its library.
