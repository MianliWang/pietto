# Status

Start with the [documentation guide](README.md). For `0.2.8`, the
[publication record](releases/0.2.8.md) identifies the final tree,
test counts, artifacts and CI runs. For later changes see the
[roadmap](roadmap.md#tentative-later-ownership) and [pending notes](release-notes.d/).

Live `main` and its natural exact-head CI determine publication status.
See the [support matrix](spec/support-matrix-v1.md) for current coverage.

| Item | State |
| --- | --- |
| Repository package and CLI | `0.2.8` public alpha, published on 2026-12-24 from [`231462a9a`](https://github.com/MianliWang/pietto/commit/231462a9a1ec571f546f64cd6069382a050f9572). The [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.8) and [PyPI](https://pypi.org/project/pietto/0.2.8/) carry the same four wheels. See the [release notes](release-notes.md), [upgrade checklist](upgrading.md) and [platform receipts](spec/support-matrix-v1.md). |
| VS Code extension | [Extension commit `15404eac`](https://github.com/MianliWang/pietto-vscode-extension/commit/15404eac982ddf322accf3d34acde1469e43fdd7) synchronizes the vocabulary, highlighting and snippets with Pietto `0.2.7`. [CI](https://github.com/MianliWang/pietto-vscode-extension/actions/runs/49889649582) covers Pietto `0.1.10` through `0.1.12` and `0.2.0` through `0.2.7`, with Windows host tests on `0.2.7`. The extension version stays at `0.4.0`. No new VSIX or Marketplace release accompanied this update. |

## Recent milestones

A completed experiment can leave a feature disabled or available only in
the source tree. The [roadmap](roadmap.md) and phase handoffs identify
the conditions for further work.

| Work | Scope and evidence |
| --- | --- |
| Phases 84–87 | `COMPLETED / PUBLISHED` on `main`. See the audits for [package fetch and exports](phases/phase-84/completion-audit.md), [shared dependencies](phases/phase-85/completion-audit.md), [sparse COO](phases/phase-86/completion-audit.md) and [declared-key verification](phases/phase-87/completion-audit.md). |
| Phase88 | [88A](phases/phase-88/completion-audit.md) is `COMPLETED / PUBLISHED` with opt-in PostgreSQL rewrites. The default remains off. Statistics and join ordering (88B) need further evidence and approval. The owner closed the automatic flattening proposal (88F). Use explicit `unnest` and JOIN. |
| Phase89 | [Design and measurements](phases/phase-89/route.md) are on `main`. Each physical strategy needs a separate Gate 1 addendum. |
| Phase90 | The [native implementation](phases/phase-90/completion-audit.md) became the sole compiler in `0.2.4`. |
| Phases 91 and 93 | [Batch emission](phases/phase-91/completion-audit.md) reduces copying and repeated parsing. [Optional local reuse](../tools/pietto-review/CACHE.md) is separate from installed commands. [Two rewrite laws](phases/phase-93/completion-audit.md) have independent proofs under stated premises. |
| Phases 92 and 97 | [Recursive lets](language.md#recursive-relation-lets) for integer walks, plus local [graph](phases/phase-92/completion-audit.md) and [event-time](phases/phase-97/completion-audit.md) replays over finite inputs. No continuous service. |
| Phases 94 and 96 | Compare [transport](phases/phase-94/completion-audit.md) and [reader](phases/phase-96/completion-audit.md) evidence offline. No shipment or policy enforcement. |
| Phase95 | [Change blocks](language.md#change-blocks) and `emit-change` for SQL review. [Legacy script inspection](phases/phase-95/completion-audit.md) in the separate tool workspace. No database writes. |
| Phases 98–99 | [Local read-only MCP](../tools/pietto-review/MCP.md) and the [review skill](../skills/pietto-review/SKILL.md) support project checking, query capabilities and SQL compilation. The skill also works with the CLI alone. |
| Phase100 | [Local human approval](phases/phase-100/completion-audit.md) of individual plain SQL conversions. New directories only. |

## In the checkout since `0.2.8`

These alpha features are available in a wheel built from the current source.
The published `0.2.8` wheels predate them.

| Work | Scope and limits |
| --- | --- |
| Incremental parsing | [Python project sessions](spec/python-compile-api-v1.md#incremental-parsing), the language server and the standalone [batch tool](../tools/pietto-review/CACHE.md) reuse unchanged local modules. Each call checks the whole project. |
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
