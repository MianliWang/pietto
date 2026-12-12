### The PostgreSQL routes refuse on Windows before connecting

Windows has no null device to name in libpq's file options, so both
PostgreSQL routes refuse an attempt there before it connects, after the
refused environment variables and the pins: `postgres_rows` with
`AttemptFailed` PIE-R3999 `EXECUTION_NULL_DEVICE`, as `0.2.3` did, and
`postgres_adbc` with PIE-R2003 `EXECUTION_AMBIENT_CONNECTION_PROFILE`, where
`0.2.3` gave PIE-R3999 with the cause `FileNotFoundError`, a difference from
`0.2.3` since `0.2.4` that its notes did not list. The pages that said these
routes are not refused on Windows now state the refusals, the
[support matrix](../spec/support-matrix-v1.md#interpreters-and-platforms) marks
both routes unsupported there, where it said not verified, and the PIE-R2003
row of [diagnostics](../spec/diagnostics.md) also covers a connection profile
that the route cannot isolate. `mysql_rows` and `duckdb_arrow` are still not
refused there, and nothing is claimed for them.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R2003 | `postgres_adbc` on Windows, with no refused variable and the pinned driver | `0.2.3`: PIE-R3999, cause `FileNotFoundError`; `0.2.4` and `0.2.5`: PIE-R2003, documented as not refused | PIE-R2003, documented |
| PIE-R3999 | `postgres_rows` on Windows, with no refused variable and pinned PyArrow | `EXECUTION_NULL_DEVICE`, documented as not refused | `EXECUTION_NULL_DEVICE`, documented |

### `pietto lsp` writes no traceback after an internal error

From `0.2.4`, after an error inside Pietto, the native server writes only
`pietto lsp: internal error; continuing` to standard error, where `0.2.3`
also wrote the Python traceback; the session, its replies and its
diagnostics are unchanged.
[LSP diagnostics v1](../spec/lsp-diagnostics-v1.md#transport-and-lifecycle)
now says so.

### Documentation corrections

- PIE-S2701 suggests no target for a dependency of a dependency, the
  importing package's own `package:` spelling, a project-relative path in a
  package module or a `..` target that leaves the package: it suggests only
  paths that the importing module can write, in another spelling of the
  target. `0.2.5`'s notes said that such a target got such suggestions.
- `0.2.5` retired more refusals with the evaluation of
  `[capability_environment]` than the three that its notes name.
  `explain --project`, the only command that read a `schema_version = 4`
  root through `0.2.4`, also refused with `config_schema` a profile
  availability blocker, such as an ambiguous profile reference; a target
  whose base profile is unresolved, is not a `base` profile or names
  another database family or release; a target overlay listed twice,
  unresolved, not an `overlay` profile, naming another family or release,
  or repeating another overlay's extension identity; a blocked profile
  composition, such as a cycle or a base chain with no root; and a target
  selected twice. Every command now checks only the table's structure, and
  restoring any of these refusals stays with the phase that restores the
  evaluation ([roadmap](../roadmap.md#package-compilation-pc)).
- An error in any selected module of a project, one that no other module
  imports included, blocks the emission of every table and query, unchanged;
  [project SQL emission](../project-package.md#project-sql-emission) now states
  this and the `[sources].exclude` way around it.
