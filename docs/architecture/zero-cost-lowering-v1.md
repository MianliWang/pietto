# Zero-cost SQL lowering

Authors choose what a query means and which promises it may rely on. The
compiler chooses how to implement that meaning within those promises. Aim
to remove work introduced by an abstraction when a hand-written query
with the same obligations could safely omit it.

## Keep the choice visible

Keep the Python-style source readable. A choice that can change a result,
a failure or the authority to act belongs in the language or an explicit
input. A dialect's way of spelling that choice belongs in lowering.
Compile-time reasoning must be bounded, offline and traceable back to
source locations and column lineage. Text substitution, arbitrary user
code and implicit database probes lie outside that boundary.

For example, a [quotient of measures](../language.md#quotients-of-measures)
gives `None` for a zero denominator. An ordinary [integer division](../language.md#int-division)
of a non-null value by zero fails when evaluated. A shared implementation
must preserve the distinction, including through inlining.

## Prove what can be removed

Follow the [compilation authority flow](product-architecture-v1.md#compilation-authority-flow).
Attach a fact to the value it describes, the operator at which it holds and
the evidence that justifies it. Derive facts through operators. Let each
target consume the established facts and represent the decision once.
For example, a MySQL auxiliary sort key has a direction. SQL rendering
and [index advice](../spec/index-advice-v1.md) can both read that direction
without interpreting rendered SQL.

Keep distinct sources of evidence separate.

* A group key can identify one row per group by construction. Project
  relational properties distinguish such keys (`EveryState`) from keys
  resting on a declaration (`Declared`) and those with untraced evidence
  (`Unknown`). Use a declaration only where the operation may rely on it.
* A physical contract can establish a target property such as collation
  within its verified scope. Check the comparison actually performed,
  including any coercion.
* Statistics may rank equivalent forms. Even a snapshot showing no nulls
  or duplicates cannot prove non-nullness or uniqueness.

When [reusing work](../spec/python-compile-api-v1.md#incremental-parsing),
revalidate every premise a decision consumes. Equality of visible facts
can hide a change in provenance. Recompute if that distinction was lost.

| Candidate removal | What the proof must cover |
| --- | --- |
| A null placement term | The target's native placement or the key's nullability at this sort, including any null extension. Check ties, pagination and observable failures. |
| A cast or collation | The same comparison, output type, precision, range and failure behavior in the consuming expression. |
| A projection, subquery or `DISTINCT` | The same row multiplicities, evaluation obligations, grouping, order, parameter slots and output identity. |
| Separate measure branches | A common grain, the same groups including missing groups, and the same contribution of each input row to each measure. |

For example, filtering out nulls before ranking can refine the ranking
input. Filtering after ranking cannot justify that inference. A left
join can reintroduce nulls on the right even after a filter there.
`coalesce(x, 0)` can establish a non-null result while evaluating `x`
can still fail. A change of access path can expose such a failure before
a limit stops evaluation.

If proof is missing, keep the protective form. If the target cannot
represent the required semantics, retain the deterministic refusal.
These are review criteria. They grant no new rewrite or target support.

## Account for four costs

* **Rules to remember.** Explain a distinction at the source construct
  that causes it. Keep target workarounds out of the author's vocabulary.
* **Unused features.** Check what an absent feature adds to ordinary
  compilation, dependencies and generated SQL. An [unread column](../language.md#columns-that-nothing-reads)
  can still carry a required parameter slot under `bind-safe`.
* **Compilation.** Measure work, peak storage and emitted SQL bytes
  separately. Rendering an expression twice can spend work twice while
  emitting it once. Preserve existing limit checks and refusals when
  changing how work is shared.
* **Database execution.** Identify remaining sorts, scans, guards and
  materialization in the target plan. Compare with hand-written SQL under
  the same contract, including indexes, distribution and parameter values.
  A shorter statement alone establishes no speedup.

## Check both sides of the proof

Pair each removal with a case that withdraws one required premise. Check
that the protection returns or identify the independent proof that still
allows removal. Derive the expected rows, order and failures independently.
Check bindings, diagnostics and lineage at the affected interfaces. For
a representation-only change, compare the emitted bytes as well. Report
semantic evidence separately from timing and plan observations.
