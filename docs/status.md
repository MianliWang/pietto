# Status

Start with the [documentation guide](README.md). See the [0.2.9 release
notes](release-notes.md) and [upgrade checklist](upgrading.md#moving-from-028-to-029).
The [0.2.9 publication record](releases/0.2.9.md) lists the published files,
checksums and verification results.

Live `main` and its natural exact-head CI determine publication status.
See the [support matrix](spec/support-matrix-v1.md) for current coverage.

| Item | State |
| --- | --- |
| Repository package and CLI | `0.2.9` public alpha. The same four wheels are available on [GitHub](https://github.com/MianliWang/pietto/releases/tag/v0.2.9) and [PyPI](https://pypi.org/project/pietto/0.2.9/). |
| VS Code extension | [Extension `0.5.0` at `e8fc0b5`](https://github.com/MianliWang/pietto-vscode-extension/commit/e8fc0b53edf386dffe37087a49ac68ebf96ababa) supports model navigation and request previews with Pietto `0.2.9`. Index advice and the [optional editor features](editor-lsp.md#optional-editor-features) need a newer compiler. See [editor setup](editor-lsp.md#the-pietto-extension-for-vs-code) and the [tested versions](spec/support-matrix-v1.md#features-by-target). |

## Recent milestones

A completed experiment can leave a feature disabled or available only in
the source tree. The [roadmap](roadmap.md) and phase handoffs identify
the conditions for further work.

| Work | Scope and evidence |
| --- | --- |
| Phases 84–87 | `COMPLETED / PUBLISHED` on `main`. See the audits for [package fetch and exports](phases/phase-84/completion-audit.md), [shared dependencies](phases/phase-85/completion-audit.md), [sparse COO](phases/phase-86/completion-audit.md) and [declared-key verification](phases/phase-87/completion-audit.md). |
| Phase88 | [88A](phases/phase-88/completion-audit.md) is `COMPLETED / PUBLISHED` with opt-in PostgreSQL rewrites. Version 0.2.9 enables [v2 rewrites](language.md#rewrite-rules) by default on PostgreSQL and MySQL. The checkout adds [offline index advice and one statistics-based MySQL choice](spec/index-advice-v1.md). Join ordering remains open. The owner closed the automatic flattening proposal (88F). Use explicit `unnest` and JOIN. |
| Phase89 | [Design and measurements](phases/phase-89/route.md) are on `main`. Each physical strategy needs a separate Gate 1 addendum. |
| Phase90 | The [native implementation](phases/phase-90/completion-audit.md) became the sole compiler in `0.2.4`. |
| Phases 91 and 93 | [Batch emission](phases/phase-91/completion-audit.md) reduces copying and repeated parsing. [Optional local reuse](../tools/pietto-review/CACHE.md) is separate from installed commands. [Two rewrite laws](phases/phase-93/completion-audit.md) have independent proofs under stated premises. |
| Phases 92 and 97 | [Recursive lets](language.md#recursive-relation-lets) for integer walks, plus local [graph](phases/phase-92/completion-audit.md) and [event-time](phases/phase-97/completion-audit.md) replays over finite inputs. No continuous service. |
| Phases 94 and 96 | Compare [transport](phases/phase-94/completion-audit.md) and [reader](phases/phase-96/completion-audit.md) evidence offline. No shipment or policy enforcement. |
| Phase95 | [Change blocks](language.md#change-blocks) and `emit-change` for SQL review. [Legacy script inspection](phases/phase-95/completion-audit.md) in the separate tool workspace. No database writes. |
| Phases 98–99 | [Local read-only MCP](../tools/pietto-review/MCP.md) and the [review skill](../skills/pietto-review/SKILL.md) support project checking, query capabilities, SQL compilation and selection of authorized model fields with per-request additivity. The skill also works with the CLI alone. |
| Phase100 | [Local human approval](phases/phase-100/completion-audit.md) of individual plain SQL conversions. New directories only. |

## Additions in the source tree after `0.2.9`

Use a [local build](development.md#install-from-a-checkout) for these
features. The [review tools](../tools/pietto-review/README.md) build
separately on Linux.

| Work | Scope and limits |
| --- | --- |
| Read-only SQL | [Snowflake, BigQuery, Trino and Redshift](spec/warehouse-sql-v1.md) compile a subset that includes bounded integer expressions and ranking windows. The checks run offline. No live service has been qualified. |
| Model requests | An [MCP server](../tools/pietto-review/MCP.md#filter-sort-and-page-a-model) can accept structured filters, grouping, sorting, limits and cursors over authorized fields. It reports selected types, nullability and the scope of each contribution. SQL stays hidden by default. |
| Recursive queries | [Graph walks](language.md#recursive-relation-lets) accept integer and text keys with up to four components. See [paths and distances](language.md#paths-and-distances) for the difference between a depth bound and shortest distances on a complete literal graph. Files can use bounded table walks and [`explain`](language.md#checking-and-inspecting-a-walk). |
| Cross-database reports | [Review plans](../tools/pietto-review/FEDERATION.md) offline. The standalone tool can also [test one join](../tools/pietto-review/FEDERATION.md#run-a-synthetic-join) over two separately approved synthetic SQLite snapshots in memory. No coordinated snapshot or live provider access. |
| Export one report | [dbt or Cube](models.md#export-one-report-at-its-original-grain) can receive a fixed PostgreSQL request or one model member at its original grain, including measures that cannot be regrouped safely. |
| Incremental compilation | Explicit [Python](spec/python-compile-api-v1.md#incremental-parsing), [CLI](spec/project-cli-json-v2.md#project-emission-sessions) and [batch tool](../tools/pietto-review/CACHE.md) sessions can reuse syntax, project analysis and verified plans after rechecking inputs. A named query can keep its plan after some edits to unrelated private projections. The language server reuses unchanged local syntax. |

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
