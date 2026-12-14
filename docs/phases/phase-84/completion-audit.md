# Phase84 completion audit

The [route](route.md) starts at `b00496feb` on the published `0.2.6` line.
The December 13 instruction permits a fast-forward after the joint Gate 2
and excludes a release. The results below are development checks and
receipts for the named configurations.

## Integration and validation

Phases 84–87 and 88A shared one integration with the Phase89 study,
language changes and compiler repairs. The baseline was `b00496feb`,
whose [natural CI](https://github.com/MianliWang/pietto/actions/runs/49067823080)
passed. There was no separate midpoint push. The same baseline report
was the last eligible health evidence at that point.

The first candidate `aa9885f6e` failed Gate 2. Seven CLI vectors still
expected a refusal for numeric arithmetic in `min` and `max`. Two depth
tests still expected computed window keys to fail before reaching the
normal recursion boundary. The original vector capture reproduced all
131 historical records. Review verified both CLI calls for each of the
seven changed sources, including the full SQL. The depth checks retain
the historical inputs and check the full diagnostic at the new limits.
The two repair commits changed only tests and a release note.

The integration head `ceac5fee1198e10bfcb9725ce94496db9848445f`,
tree `eead02a3b605044b91067716555a72c01e500913`, passed Gate 2 in
53 minutes 13 seconds. Its Linux x86-64 wheel had SHA-256
`025e573c4c6bc5ee780b242514c77dddc5c5ed63a98a6604ebfc0a6319b1b659`.
The CPython 3.13.13 validation passed 13,164 tests with 205 skips.
All 69,533 parser trees matched. The compiler and editor corpus had
1,545 registered differences in 74,291 cells. The execution corpus had
seven in 942 cells. Neither had an unregistered difference.

The engine checks passed 1,200 byte comparisons and 12 timing cases.
All 298 execution integration tests passed. The probes accepted the two
known DuckDB differences under RD-PL150-5 and RD-R-W9-51. The 14 server
sets and the two additional declared-key checks passed. The batch review
covered the writer, package identity, export targets, actual key scans
and rewrite proofs. No third-party crate or unsafe block was added.
The new fetch crate owns its transport. Compilation does no package
acquisition. The feature graph, privacy scan, wheel contents and native
identity checks passed.

The ordinary fast-forward published 58 commits together. The
[push run](https://github.com/MianliWang/pietto/actions/runs/49196976909)
passed all 43 jobs on the batch head. Of 13,369 tests per interpreter,
CPython 3.13.15 passed 13,158 and skipped 211. CPython 3.14.10 passed
13,190 and skipped 179. The commits inside it take that result.
There was no package publication.

### CI health and slow tests

The baseline and final health reports both read WATCH. The final
signals concerned an indivisible test, shard imbalance, startup
fragmentation and worker finish spread. The test sets differ, and the
cost record is incomplete. No wall-time saving or scheduling change is
inferred. All ten tests below passed alone under cProfile on the quiet
integration host with the Gate 2 wheel. This supplies the current
measurement requested by the Phase90 handoff. It cannot reconstruct
timings for a historical checkout.

The ranking takes the slower runtime per test in the final report's
`general-runtime` partitions. Times are seconds. The first test is in
`test_harness_execution_api.py`. The other nine are in
`test_harness_validation_runner_receiver.py`. The table omits `test_`
from function names.

| Test | CI Python | CI time | Profile time | Child starts | Highest self time |
| --- | --- | ---: | ---: | ---: | --- |
| `the_duckdb_native_checker_accepts_honest_units_and_refuses_each_fabricated_shape` | 3.13 | 124.116 | 92.51 | 1 | `deepcopy` (23.13) |
| `acceptance_uses_only_explicit_core_and_requires_bootstrap` | 3.13 | 61.690 | 31.59 | 126 | `waitpid` (19.72) |
| `static_producer_and_environment_remain_asserted_not_qualified` | 3.13 | 48.450 | 22.45 | 70 | `waitpid` (13.92) |
| `local_producer_rejects_hosted_refusal_and_tree_drift` | 3.13 | 46.219 | 18.96 | 55 | `waitpid` (10.72) |
| `full_collection_derives_remote_subset_and_rejects_false_closure` | 3.14 | 43.138 | 20.30 | 57 | `waitpid` (11.25) |
| `teach_producer_records_actual_pytest_roots` | 3.14 | 39.451 | 17.88 | 52 | `waitpid` (10.01) |
| `candidate_transport_refuses_tampered_tree_or_remote_baseline` | 3.13 | 38.743 | 14.48 | 39 | `waitpid` (5.16) |
| `teach_producer_rejects_unmarked_remote_plan_before_pytest` | 3.13 | 31.548 | 14.20 | 39 | `waitpid` (6.58) |
| `teach_producer_refuses_an_unmeasured_cache_or_a_foreign_wheel_first` | 3.13 | 29.404 | 13.39 | 39 | `waitpid` (5.93) |
| `create_binds_candidate_repository_script_and_rebuilds_tree[False]` | 3.13 | 25.685 | 11.35 | 36 | `waitpid` (3.59) |

The first test made 225 calls to the DuckDB report checker. Its 40,302,070
`deepcopy` calls include recursion through lists in fresh reports.
Each mutation must see a clean example and an independent expected
result. Keep this isolation. The DuckDB qualification owner should
remeasure the copying cost before extending the fabrication matrix.
Only consider sharing data if mutation tests prove the expected facts
and every other example remain intact.

The other nine nodes spent more than half their time waiting on children.
Keep the separate Git and process contexts. These tests vary repository
identity, runner claims, working roots and rejected transfers.
The profiles observed no top-level calls from these tests to the
product. There is no verifier-per-call ratio to report. The profiles
do not expose native verifier counts inside children.

## Fetch

- **S0–S1, J1.** The package reader checks the pin over the entire stream
  before decoding. Framing, truncation, limits and malformed names had
  independent vectors alongside the [documented packer](../../project-package.md#fetching-dependencies).
  The manifest normalizer was made linear after the S1 review.
- **S2, J2 and J4.** The local walker creates entries relative to held
  directories, checks names and identity, and cleans up only its own
  entries. Review added manifest clashes, changed-directory and interrupt
  cases. The shell owns fetch. With an absent dependency and a manifest
  source, project check, emission and both compile APIs still fail with
  `project_resource` without contacting a host. Dependency and socket
  guard tests exercise the compile boundary. One older mutation comparing
  inode alone survived on a single filesystem. The implementation checks
  both device and inode. Cross-device substitution remains untested.
- **S3, J3.** The transport checks the explicit CA and hostname, refuses
  redirects and disables session resumption. An elapsed handshake could
  report a TLS failure instead of a timeout. The fix charges each read
  and write to the same deadline and checks time before DNS. A late
  valid reply exposed a weak timeout test. After repair, ten transport
  mutations failed their witnesses, including ambient trust and body
  overread. Only an absent local file, HTTP 404 or 410 advances to another
  location. Following a manifest source requires `--sources --ca-file`.
  The host must be a DNS name with at least two labels and the port is
  always 443. Resolved addresses are unfiltered.
- **S4, J5.** The Linux example ran the guide's packer over two real
  directories, checked both streams against independent pins, fetched
  locally and over loopback HTTPS, and compared files and check and
  emission JSON. A substituted child failed its pin under valid TLS.
  Python used `--from` for loopback. A separate Rust test supplied a
  resolver for the manifest DNS name on port 443 and checked CLI
  precedence. The development wheel passed 171 package and fetch tests,
  with one Windows-only case skipped.

## PostgreSQL exports

**X01–X03, XA1–XA4 and XA6–XA7.** The census, shared directory writer
and [dbt command](../../spec/dbt-export-v1.md) preserve verified SQL
between the dependency lines and final newline. The writer places
`dbt_project.yml` last. Goldens and refusal tests cover collisions,
unsafe YAML and Jinja text, the output limit, temporary relation names
and hidden order keys. A visible order key is recorded in metadata.
The writer targets Linux and Windows and refuses macOS.
The dbt receipt covers Linux x86-64 only. The macOS branch of
`the_golden_project_writes_the_golden_tree_twice_alike` in
`pietto-emit` expects exit 2 and no output directory. The daily
`windows.yml` workflow owns that native test. A Linux push does not
establish a macOS result. Review covered directory placement, YAML and
Jinja escaping, alphabet and identifier collisions, and the destructive
effect of handing a generated name to dbt in a shared schema.

**X05a–b, XA5.** On PostgreSQL 18.6 with dbt Core 1.12.8 and
dbt-postgres 1.11.0, the four-model, two-source golden tree matched.
Offline parsing checked the manifest. Views and tables built in both
default and warning-as-error modes, with equal row bags and the expected
catalog types. A false bigint declaration failed the build. A false
integer declaration over smallint passed dbt but failed the view catalog
check. The R10 control demonstrated loss of pre-existing relations.
Consumers must apply the recorded sort with the intended collation.

**C01–C03.** [Cube export](../../spec/cube-export-v1.md) shares selection
and emission with dbt. Both keep optional SQL rewrites off. Cube 1.8.40
on Node 22.24.0 compiled 331 distinct documents with 336 cubes and 943
dimensions. Separate files supplied the count measures. PostgreSQL checks
matched 30 dimensions and six counts. Duplicate names, interpolation and
alias length supplied negative controls. Compiler probes also exposed
three reserved names and the backslash restriction.

Review restored source declaration order and complete collision lists.
The integrated tests cover two further fixes. An unmapped selected
root source, even if unused, and a constraint-only shape with no fields
must give `cube_input`, exit 2 and empty stdout. An absent declaration
remains a selector error. Empty, partial or reordered source mappings
are refused before output. The exporter rejects a cube named `constructor`
and dimensions named `sql` or `sql_table` without changing spelling.
The 100-case replay and the header, mapping and empty-shape controls
found no remaining mismatch. See the [receipts](../../spec/support-matrix-v1.md)
for the limits of both exports.

## Acquisition, regression and budget

The fetch example reused the HTTPS fixture and independent pin builder.
Each placement, race, interrupt and rollback needs fresh state. The file
descriptor limit stays in a child process. Export tests reuse project
builders and golden inputs. Separate materializations, compiler controls
and destructive-name controls need isolated outputs. The three commands
share RG-P84-1's 20 CLI listing cells. No compile-output change is
attributed to Phase84.

The [budgets](route.md#budget) under PL.15 were C42/F250/D4,300/S6 for
fetch, C22/F135/D3,350/S3 for dbt and C13/F80/D1,800/S1 for Cube.
Returned rows in the earlier lane ledger total D1,083 for fetch and
D656 for dbt. V5 was still claimed, V6 held and S4, V7 and audit
preparation open. The Cube rows and dbt requalification were held.
Those subtotals exclude unreturned work and subsequent Codex repairs and
verification. No ceiling increase is recorded. No complete charge can
be inferred from the allocation.

## Lessons and handoff

Test deadlines across internal retries and verify data against the
consumer's catalog as well as its parser. Phase85 inherits exact pins
and location hints. The owner takes back dbt data tests under EQ4 A.
Phase87's declared keys or a named user can reopen them, starting with
one-field keys and non-null fields. The export lead requalifies at
dbt Core 1.13 and Cube Core 1.9 GA. The owner retains [fetch](route.md#deferrals),
[dbt](route.md#dbt-deferrals) and [Cube](route.md#cube-export) decisions
for the `0.3.0` Gate 1, with earlier triggers in the route. Windows fetch
remains refused.
