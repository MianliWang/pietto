# Phase93 first rewrite review

The [review](route.md) starts from `07d02bbd8042794b06bbc578e8e38b6887ac2173`.
It covers the algebraic steps of R3 and R1 on valid inputs. The compiler,
its dependencies, the `off` default and the PostgreSQL 18.6 support
boundary stay unchanged.

## Evidence

* Z3 4.13.3 returned `sat unsat sat sat` for each rule. These results
  depend on the stated assumptions and the solver. They give no bound on
  speed or on the correctness of the implementation.
* The [bag oracle](../../../tests/test_repo_relational_algebra.py)
  checks grouping and projection on bags drawn from pairs over NULL,
  1 and 2 with up to three distinct rows and selected repetitions.
  The [emission tests](../../../tests/test_sql_rewrite_rules.py)
  exercise the same four composite projections with a non-null `id`.
  Two retain the full key and change only SQL and ranges. Two lose a
  key part and keep the whole default document.
* The [R1](../../../rust/crates/pietto-plan/tests/rewrites.rs) and
  [R3](../../../rust/crates/pietto-plan/tests/rewrites_distinct.rs)
  plan tests exercise rejected evidence, including references from a
  different plan and the removed DISTINCT's own output key.
* A local wheel and one disposable PostgreSQL 18.6 instance ran the
  [differential](../../../tests/_pietto_harness_rewrite_differential.py)
  with seeds 0 through 99 per rule. The two modes returned equal bags in
  all 200 cases. Four further comparisons used `(1, NULL), (1, 2), (2, NULL)`.
  The two alias forms gave three rows for `v, id, id` and two for `id, id`.
  The projection `v, count` gave two. All three counts tied, so either
  mode could choose any two different groups for the ordered LIMIT.
  These runs test examples only.

The extra projections reuse the existing bag construction. Each distinct
project body and literal policy needs its own emission. The database
campaign reused one slot and one container and removed its container and
network. Ordinary tests need neither a database nor a solver.

## Handoff

Keep 88A on structural evidence. Neither rule requires a new compiler
solver, catalog constraint, inclusion dependency or trust in declarations.
A future rule needing one must settle that evidence at its own Gate 1.
The seven Phase89 arguments are conditional paper results. Phase89
retains the lowering and cost checks, including fixed source reads and
the full constraint graph. Phase88B still needs independent evidence
for choosing a faster plan. No TRANSFER or new rewrite version opens.
