# Status

Start with the [documentation guide](README.md). See the [0.2.10 release
notes](release-notes.md) and [upgrade checklist](upgrading.md#moving-from-029-to-0210).
The [0.2.9 publication record](releases/0.2.9.md) lists the published files,
checksums and verification results.

Live `main` and its natural exact-head CI determine publication status.
See the [support matrix](spec/support-matrix-v1.md) for current coverage.

| Item | State |
| --- | --- |
| Repository package and CLI | `0.2.10` public alpha candidate. Publication of the four native wheels is pending. |
| Latest published package | `0.2.9` public alpha. The same four wheels are available on [GitHub](https://github.com/MianliWang/pietto/releases/tag/v0.2.9) and [PyPI](https://pypi.org/project/pietto/0.2.9/). |
| VS Code extension | [Extension `0.5.0` at `e8fc0b5`](https://github.com/MianliWang/pietto-vscode-extension/commit/e8fc0b53edf386dffe37087a49ac68ebf96ababa) supports model navigation and request previews with Pietto `0.2.9`. Index advice and the [optional editor features](editor-lsp.md#optional-editor-features) need a newer compiler. See [editor setup](editor-lsp.md#the-pietto-extension-for-vs-code) and the [tested versions](spec/support-matrix-v1.md#features-by-target). |

## Recent milestones

A completed experiment can leave a feature disabled or available only in
the source tree. The [roadmap](roadmap.md) and phase handoffs identify
the conditions for further work.

| Work | Scope and evidence |
| --- | --- |
| Phases 84–87 | `COMPLETED / PUBLISHED` on `main`. See the audits for [package fetch and exports](phases/phase-84/completion-audit.md), [shared dependencies](phases/phase-85/completion-audit.md), [sparse COO](phases/phase-86/completion-audit.md) and [declared-key verification](phases/phase-87/completion-audit.md). |
| Phase88 | [88A](phases/phase-88/completion-audit.md) is `COMPLETED / PUBLISHED` with opt-in PostgreSQL rewrites. Version 0.2.9 enables [v2 rewrites](language.md#rewrite-rules) by default on PostgreSQL and MySQL. The 0.2.10 candidate adds [offline index advice and statistics-based MySQL choices](spec/index-advice-v1.md). Join ordering remains open. The owner closed the automatic flattening proposal (88F). Use explicit `unnest` and JOIN. |
| Phase89 | [Design and measurements](phases/phase-89/route.md) are on `main`. Each physical strategy needs a separate Gate 1 addendum. |
| Phase90 | The [native implementation](phases/phase-90/completion-audit.md) became the sole compiler in `0.2.4`. |
| Phases 91 and 93 | [Batch emission](phases/phase-91/completion-audit.md) reduces copying and repeated parsing. [Optional local reuse](../tools/pietto-review/CACHE.md) is separate from installed commands. [Two rewrite laws](phases/phase-93/completion-audit.md) have independent proofs under stated premises. |
| Phases 92 and 97 | [Recursive lets](language.md#recursive-relation-lets) for integer walks, plus local [graph](phases/phase-92/completion-audit.md) and [event-time](phases/phase-97/completion-audit.md) replays over finite inputs. No continuous service. |
| Phases 94 and 96 | Compare [transport](phases/phase-94/completion-audit.md) and [reader](phases/phase-96/completion-audit.md) evidence offline. No shipment or policy enforcement. |
| Phase95 | [Change blocks](language.md#change-blocks) and `emit-change` for SQL review. [Legacy script inspection](phases/phase-95/completion-audit.md) in the separate tool workspace. No database writes. |
| Phases 98–99 | [Local read-only MCP](../tools/pietto-review/MCP.md) and the [review skill](../skills/pietto-review/SKILL.md) support project checking, query capabilities, SQL compilation and selection of authorized model fields with per-request additivity. The skill also works with the CLI alone. |
| Phase100 | [Local human approval](phases/phase-100/completion-audit.md) of individual plain SQL conversions. New directories only. |

## Additions in the 0.2.10 candidate

The candidate also repairs queries that
[could give wrong rows](upgrading.md#find-the-queries-that-could-give-wrong-rows)
in 0.2.9 and closes [security faults](upgrading.md#act-on-the-security-repairs)
of earlier releases.
See the [scope and evidence](spec/support-matrix-v1.md#changes-in-0210).
The [review tools](../tools/pietto-review/README.md), including the MCP
server, still require a separate Linux build.

| Work | Scope and limits |
| --- | --- |
| Read-only SQL | [Snowflake, BigQuery, Trino and Redshift](spec/warehouse-sql-v1.md) compile bounded expressions, selected window frames and filters, keyed date ASOF joins and explicit project parameters. [Separate smoke tests](spec/support-matrix-v1.md#offline-warehouse-compilation) ran SQL from an earlier candidate on BigQuery, Snowflake and local Trino. All four targets remain compile-only. No live service has been qualified. |
| Model requests | [MCP](../tools/pietto-review/MCP.md#filter-sort-and-page-a-model) supports structured filters, grouping, sorting, limits and cursors over authorized fields. A model can report the inputs of a ratio and why a total needs to be recomputed. SQL stays hidden by default. |
| Explain and lineage | Single-file `explain` covers explicit joins and mixed ordinary and recursive lets. The [MCP server](../tools/pietto-review/MCP.md) can trace an output column when the launcher enables query details. |
| Recursive queries | [Graph walks](language.md#recursive-relation-lets) accept integer and text keys with up to four components. [Paths and distances](language.md#paths-and-distances) distinguish a walk bounded at 0–12 steps from complete shortest distances over literal or table edges. Engine recursion limits still apply. |
| Cross-database reports | [Review plans](../tools/pietto-review/FEDERATION.md) offline. The standalone tool can also test joins, filters, groups and ordering over two to four approved synthetic SQLite inputs in memory. The caller attests snapshot consistency. No live provider access. |
| Export one report | [dbt or Cube](models.md#export-one-report-at-its-original-grain) can receive a fixed PostgreSQL request or one model member at its original grain. Cube can also take [selected SQLite reports](spec/cube-export-v1.md). |
| Incremental compilation | [Project sessions](references/incremental-compilation.md) can reuse plans across independent declaration edits and alternating model requests. The language server accepts opt-in UTF-16 range edits. The Linux review cache can explain a miss. |
| SQL migration | [Grouped reports](import.md) can sort on an aggregate outside the projection. Review precision changes and supply the intended tie order before limiting a report. The scan can list the batches of [T-SQL scripts](import.md#convert-a-sql-server-report), and `import convert` turns one read-only SQL Server report into a new project to review. SQL Server is an input only. No SQL Server has run an original in Pietto's tests. |

## Alpha features in `0.2.9`

The wheel includes the compiler, CLI and language server. An explicit
Python session can reuse syntax from unchanged local modules.

| Work | Scope and limits |
| --- | --- |
| Models and measures | [Model orders and their lines](models.md) at different grains. Inspect the [catalog](spec/semantic-catalog-v1.md) with `pietto describe` or [request measures](spec/request-v1.md) with `emit-sql --request`. |
| Offline comparison | [Compare contracts](import.md#compare-two-contracts) from supplied snapshots or [compare result files](import.md#compare-two-results) with duplicate counts. Check live schema changes, ordering and downstream readers separately. |
| SQL migration | [`pietto import`](import.md) scans SQL files and converts [supported statements](import.md#see-what-converts) or [built dbt projects](import.md#convert-a-dbt-project). Conversion runs no SQL. The separate [Linux review tool](../tools/pietto-review/IMPORT.md) checks a converted directory for edits. |

## Publication history

[Earlier releases](status-history.md#earlier-releases) ·
[Phase reports](history.md#phase-reports) ·
[Editor and compiler batches](status-history.md#editor-and-compiler-batches)

<a id="phase67-当前路线"></a>
<a id="phase68-当前路线"></a>
<a id="ci-remaining-tail-maintenance-r1"></a>
<a id="interlude-v-current-route"></a>
<a id="phase-66"></a>
<a id="phase66-g8-native-window-membership-evidence"></a>

Earlier records cover [Phase 66](status-history.md#phase-66) and its
[window evidence](status-history.md#phase66-g8-native-window-membership-evidence),
[Phase 67](status-history.md#phase67-当前路线),
[Phase 68](status-history.md#phase68-当前路线),
[CI scheduling](status-history.md#ci-remaining-tail-maintenance-r1) and
[Interlude V](status-history.md#interlude-v-current-route).
