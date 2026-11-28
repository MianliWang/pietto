### Native SQLite, storage and R2 cells in natural CI

Natural CI gains one Linux job, `Qualified 3.13`, which needs no other job
and which no job needs. It runs on the CPython 3.13.13 that uv installs,
which links the measured SQLite `3.53.1` build, in one locked environment
with the `arrow` extra. There it runs every test file that applies the
storage class or the SQLite class with both classes declared `qualified`,
so a drifted interpreter, SQLite build or filesystem fails the job instead
of taking the refusal, and it admits only the skips it lists. Its temporary
roots are on an ext4 filesystem of its own, a sparse image loop-mounted
read-write, because the hosted runner mounts its root filesystem
`nobarrier`, which the job store's storage profile refuses. It then runs
the `param_r2` shape of the joint acceptance on `postgres_rows` and
`postgres_adbc` against the pinned PostgreSQL 18.6 image. This is CI
evidence only: no capability, platform or support claim changes
([CI workload governance](../architecture/ci-workload-governance-v1.md)).
