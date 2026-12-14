# Phase85 completion audit

The [route](route.md) starts at `b00496feb` and consumes Phase84's
verified reader and fetcher in the same batch. PL.161 permits exact
sharing. The December 13 instruction permits a fast-forward after
validation and excludes a release.

The [joint validation and profile](../phase-84/completion-audit.md#integration-and-validation)
cover this phase on the same tree, wheel and natural CI run.

## Acceptance and rework

**S0–S1, J1.** The planner accepts one package when namespace, name,
version, pin and resolved project path agree. It keeps each edge and
checks every pin. A cycle takes precedence. One physical directory at
two project paths still conflicts. A conflict lists the accepted
occurrences followed by the conflicting entry in walk order. The native
model compared 64 acyclic edge sets over a root and three packages
under all declaration orders, 160 trees in all.

Review replaced repeated scans with a per-declarer index by physical
identity. A mutation requiring different declarers to use the same
source initially survived. The new witness varies sources across
declarers while repeating one declarer's entry exactly, under both root
orders. The mutation now fails. A differing repeat by the same declarer
still conflicts.

**J2 and J4.** The [shared model example](../../project-package.md#sharing-the-model-between-two-packages)
passed project checking. Root SQL matched the schema-2 equivalent and
`compile_query`. Formatting, explanation and the language server read
the shared graph. Relocation and entry reversal preserved outputs.
A stale pin in either manifest names its declarer. The first stale
entry can fail as `project_resource`, while a later disagreement is a
`project_path` conflict under [project JSON v2](../../spec/project-cli-json-v2.md).

**S2, J3.** A root-declared mount uses the root's entry even when first
reached transitively. A differing version or pin fails before any write
for that entry. Other shared mounts use the first arriving source hint.
Changing the order can change availability. Every fetched byte must
still satisfy the same pin. Each mount is placed once and every incoming
branch must allow placement. Five
mutations of precedence, checks and ordering were detected.

A child-first walk once mistook a new parent directory for an installed
package. The first repair missed replacement before the initial open.
On Linux the final path watches creation, reopens from the held root
and rechecks identity and contents. Both orders and swaps before opening
and during input were tested. Existing directories never qualify for
completion. Child-first completion needs inotify and `/proc/self/fd`.
Conflicting parent assets still fail. Declare parents first for
portability.

## Acquisition and regression

S3 retained the existing builders, distinct stale-pin, relocation,
branch and replacement trees, and the LSP owner's server fixture.
The joint Teach package, project and fetch run passed 250 tests. The
low-descriptor child runs through its parent. A later local fetch run
passed 51 tests with the strengthened timeout case.

The [regression boundary](route.md#acceptance) uses existing RG-PC-1,
RG-PC2-1 and RG-PC2-3. Five cells for `harvest-project/120f92471068713e`
now reach the root's PIE-P1000 errors at exit 1 after the old diamond
refusal at exit 2 was removed. The five schema-3 cells for
`harvest-project/0259059d1e17d632` stay unchanged. Phase85 needs no
new register row or public field.

## Ledger and handoff

The PL.15 allocation was C12/F70/D1,300/S2. The returned S0 spike
recorded D53 and S1 recorded C0/F7/D156/S0, giving a D209 subtotal.
V1 was still claimed. S2 and V2 were open, as were the two cleanup
rows filed under P84. Their allocations do not measure actual use.
The later Codex verification, planner and fetch repairs and S3 review
have no comparable booked total. No ceiling increase is recorded.

Keep authority separate from arrival order and test the interval between
creating and opening a directory. The pin chain remains the reproducible
record. The owner takes the [deferrals](route.md#deferrals) to the
`0.3.0` Gate 1, subject to their earlier triggers. A blocked publisher
tree can reopen root overrides first. Version selection or a named
consumer can reopen a derived lock file. Capability pinning stays with
the phase restoring capability evaluation. No work passes to Phases
86–89. The package cache remains with tentative Phase91.
