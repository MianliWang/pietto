### Check duplicate and NULL handling in project rewrites

The [rewrite review](../phases/phase-93/route.md) adds reproducible checks
for removing redundant DISTINCT and filtering with NOT IN. Regression
tests cover reordered composite keys and repeated fields. PostgreSQL
project rewrites remain opt-in with the same SQL and diagnostics.
