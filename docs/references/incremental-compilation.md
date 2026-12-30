# Incremental compilation and its limits

If an editor changes one file, the client can send just the changed ranges.
If a program compiles several reports, it can keep a project session. If a
command runs again in a new process, the separate Linux review tool can
reuse a complete checked result. These solve different problems.

## What to use

| Workload | Pietto can reuse | When new work is required |
| --- | --- | --- |
| Edit in an [LSP client](../editor-lsp.md) | Opt in to UTF-16 range synchronization. Unchanged modules in a schema-2 root can keep their parses. | A changed module is parsed again. Project diagnostics and editor facts are checked together. |
| Compile named reports in one [Python session](../spec/python-compile-api-v1.md#incremental-parsing) | Unchanged module parses and project analysis, including IR. Several requested plans can share the same upstream analysis. | Calls reopen inputs and check contracts. Changed dependencies or incomplete evidence force reanalysis. |
| Edit an unrelated private query in the same project | A named plan can survive even when the edit is in the same module or a transitive import. | Only the [documented projection edits](../spec/python-compile-api-v1.md#incremental-parsing) qualify. A new error anywhere in the project can still block SQL. |
| Alternate between two model reports | Two bounded request analyses and their plans in a session. | The generated module, source identity and budgets matter. A third request can evict an analysis. |
| Review the same batch across processes | [pietto-cache](../../tools/pietto-review/CACHE.md) can reuse a complete result in a private directory. | All selected inputs must match. A module filter narrows the output, while checking still covers the project. |

For example, start with a valid project and compile one query. Rename a
field in its source. The compiler must find any invalid uses, even if only
another query reads the field. A cache keyed just by the text of the chosen
query would miss the error. Restoring the old spelling does not restore a
previous grant to read a file or use a package. Use a fresh compile as the
reference for diagnostics, source spans, lineage, SQL and refusal status.

## How related tools divide the work

The links identify the specific mechanism being compared. They do not
establish a common performance benchmark or general feature parity.

| System | What the cited mechanism retains or selects | Relevant boundary in Pietto |
| --- | --- | --- |
| Malloy | The [model cache](https://github.com/malloydata/malloy/blob/main/packages/malloy/src/api/foundation/cache.ts) checks invalidation keys for the model URL and its dependencies before returning a model. | A project session reopens its selected local inputs. There is no user-supplied URL reader or shared model-cache provider. |
| dbt | [Partial parsing](https://docs.getdbt.com/reference/parsing) retains a manifest between invocations and reparses affected files. [State selection](https://docs.getdbt.com/reference/node-selection/methods) and [deferral](https://docs.getdbt.com/reference/node-selection/defer) let a job select modified resources or resolve references against another environment. | A fresh CLI invocation does not restore a partial semantic graph. The compiler cannot substitute a production relation for an unbuilt one. |
| Cube | The [server](https://github.com/cube-js/cube/blob/master/packages/cubejs-server-core/src/core/server.ts) keeps compiler instances by application identity. [Refreshing pre-aggregations](https://docs.cube.dev/docs/pre-aggregations/refreshing-pre-aggregations) addresses stored data. | Session reuse belongs to the caller. An exported Cube report does not give Pietto a shared compiler service or a refresh job. |
| LookML | [LookML validation](https://docs.cloud.google.com/looker/docs/lookml-validation) checks the model. [Content validation](https://docs.cloud.google.com/looker/docs/content-validation) checks its use in saved content. [Incremental PDTs](https://docs.cloud.google.com/looker/docs/incremental-pdts) update stored data. | Project checks and lineage cover the sources and requests supplied for review. External saved dashboards are outside this graph. |
| SQLMesh | [Plans](https://sqlmesh.readthedocs.io/en/stable/concepts/plans/) use model snapshots and fingerprints to classify changes and determine backfill. [Environments](https://sqlmesh.readthedocs.io/en/latest/concepts/environments/) can share physical data. | Compiled plans carry evidence for their inputs. Pietto does not deploy virtual environments, write data or schedule backfills. |
| PRQL | The [module specification](https://prql-lang.org/book/reference/spec/modules.html) describes resolving a project and identifying the pipeline to lower. | Choosing a compilation target and reusing a prior analysis are separate decisions. Selecting a query does not exempt its project from validation. |

## Remaining compiler work

The main opportunity is to retain checked declarations after a change to
a **used** definition. That requires evidence about each reader's inputs,
including nullable types, keys, name resolution, error order and source
locations. Reusing a downstream query merely because its column names
match can give the wrong answer. An edit that changes a source key can
invalidate a relationship even if it changes no field type.

A second opportunity is to retain a validated partial graph across
processes. It would need a versioned format, a bound on retained work,
a way to refresh source locations and a cold path for every missing or
inconsistent fact. The current whole-result cache cannot supply this.
Reporting which declarations would be affected by a change is also
distinct from selecting the checks a user may safely skip.
