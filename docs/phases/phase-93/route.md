# Phase93 rewrite certification

The first review covers the two [v1 laws](../../language.md#rewrite-rules)
of [88A](../phase-88/route.md) on PostgreSQL 18.6 project emission. It
also checks the scope of the [seven TRANSFER laws](../phase-89/route.md#laws).
The approved compiler inputs, option, refusal paths and SQL stay fixed.

## What the checker proves

Run `z3 -smt2 tools/proofs/rewrite.smt2` from the repository root. The
[SMT-LIB file](../../../tools/proofs/rewrite.smt2) checks R3 then R1.
For each rule expect `sat unsat sat sat` on four lines. The first result
exhibits consistent premises. The second rules out a counterexample.
The last two exhibit failures when a premise is lost. An error, timeout,
`unknown` or different result leaves the check open.

This manual check trusts the encoding and the solver. It uses uninterpreted
sorts with no fixed row count, column count or data sample. Equality of
non-NULL values represents the corresponding SQL comparison, including
its type and comparison domain. The compiler remains responsible for
establishing that correspondence, plan identity and evaluation safety.
It never calls a solver.

### R3 and duplicate occurrences

Fix any allowed database state and pick any two distinct occurrences at
the **input** of the DISTINCT, including two copies of an identical row.
On a field they agree if both are NULL or both have equal non-NULL values.
A strict key distinguishes the occurrences on at least one determinant.
Choose one compared representative of each determinant class. All members
of a class must agree under that comparison in each row. If DISTINCT could
merge the pair then every compared representative would agree across the
pair, contradicting the distinguishing determinant. Thus each comparison
class has at most one occurrence and every multiplicity is unchanged.
For an empty key no pair exists in the first place.

GROUP BY and a lower DISTINCT each produce one occurrence per comparison
class. LIMIT 0 or 1 gives the empty key. A projection must retain a
representative of **every** key class. For example, grouping by `id, v`
allows `v, id, id`. Two copies of `id` alone can merge `(1, NULL)` and
`(1, 2)`. Two NULLs also defeat a uniqueness rule that permits repeated
NULLs. A source declaration can be false and the removed DISTINCT's own
output key would make the argument circular.

The unchanged ORDER BY and LIMIT see the same bag and admit the same tie
choices. A separate evaluation check is necessary. For example ordering
by `v` and limiting to one row over `v = -1, 0` may skip a projected
`1 % v` on the second row when DISTINCT is absent. The proof assumes
no such change of errors.

### R1 and three-valued equality

A top-level WHERE conjunct `x NOT IN r` passes exactly when **every**
equality comparison is FALSE. The empty right input vacuously passes,
including for NULL `x`. Otherwise both operands of every comparison
must be present and unequal. The guarded form checks that `x` is present
or `r` empty, no right operand is NULL, and no match exists. Dropping
the first guard can keep NULL against `[1]`. Dropping the second can
keep 1 against `[NULL]`. FALSE and UNKNOWN both discard the outer
occurrence. This proves the WHERE decision only. Each read must see
the same right input and be safe even when evaluated early.

### From a law to an emission

The [plan checker](../../../rust/crates/pietto-plan/src/_project/project_sql_plan_rewrites.rs)
re-reads each cited occurrence and its evidence in the same plan. For R3
it checks the exact input key at the cited position, its `EveryState`
provenance, strictness and coverage. The matcher and checker share
`distinct_key`. R1 requires a qualifying uncorrelated producer and
operands in the effect catalog. Both rules require `evaluation_safe`
across the statement. The emission verifier checks the corresponding
sites. These Rust checks and the upstream derivation of facts are outside
the symbolic proofs. The [audit](completion-audit.md) records the separate
tests. Changing any comparison, effect or producer requires reviewing the
mapping again.

## TRANSFER proof obligations

These are paper arguments under [P1–P10](../phase-89/route.md#laws).
Treat each row occurrence separately. A semijoin keeps an occurrence
once if it has any TRUE match. UNKNOWN gives no match. A filter never
multiplies an occurrence. The resource and error conditions still need
checking for any concrete lowering.

**L89-1.** In an inner region every contributing tuple supplies its own
witness for each mandatory ON equality and copied WHERE conjunct. Start
at the last hop and use that witness at each preceding hop. No contributing
tuple can be deleted. Restricting inputs cannot add an inner tuple, and
the original WHERE remains. An equality under OR can lack a witness.
Across outer joins a removal can create a NULL-extended row. Keep the
region boundary and the null-rejection condition on copied filters.

**L89-2 and L89-3.** For a fixed left occurrence `r`, every matching
right occurrence survives the right-side semijoin because `r` itself
witnesses it. The matching bag can only shrink, so it stays equal.
LEFT therefore preserves every match and the single extension for an
empty match bag. SEMI and ANTI preserve the nonempty and empty tests
respectively. Reducing the left input would lose unmatched rows.

**L89-4.** With one unequal key on each side, FULL returns two extended
rows. Reducing either side loses one. For 1 against `[NULL]`, removing
the right occurrence changes NOT IN from UNKNOWN to TRUE and IN from
UNKNOWN to FALSE. The negative policy excludes both kinds of read.

**L89-5.** A producer choosing one row from `(rank=0, key=1)` and
`(rank=0, key=2)` by rank may return key 1 to the join and key 2 to
the reducer. A left key 1 then disappears.
Keep all listed barriers. Each movement across a window, QUALIFY,
aggregate, DISTINCT, set, first/last or collection boundary would need
its own proof.

**L89-6.** With fixed reads of the original plain sources, two reducers
keep a given occurrence exactly when both predicates pass. Conjunction
commutes and is idempotent. Recomputing against reduced sources breaks
this reasoning. For `R = S = [1]` and empty `T`, reducing R against S
before reducing S against T keeps the 1 in R. The reverse order drops it.

**L89-7.** Combine all mandatory conditions between each pair into one
edge test. For a connected tree with only these binary constraints, root
the tree and reduce each parent by its children bottom up. By induction
each retained occurrence extends to its entire subtree. Child witnesses
combine independently since no edge crosses subtrees. Then reduce each
child by its surviving parent top down. A child supporting a retained
parent survives, so no parent loses that support. Each surviving child
now extends through a surviving parent to the rest of the tree. A forest
requires every component to admit a tuple for a global guarantee.

This last argument fails for an omitted residual predicate or a missing
pass. On a triangle of bits, the relations `a = b`, `b = c` and
`c != a` each offer support for both values of each shared bit. All
rows survive pairwise reduction and the full join is empty. A forest
check on selected equalities alone cannot establish the claim for an
arbitrary query.
