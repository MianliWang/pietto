# Pietto documentation

Pietto checks typed queries and emits SQL for a chosen target. Start with
[one report](../README.md), then [change a join](../examples/README.md#which-customers-should-stay)
to see how a filter can drop a customer.

From a checkout, [build a searchable offline copy](../tools/docs-site/README.md)
to read the guides, examples and reference in a browser without a server.

## Choose a task

| I want to… | Start here | Check before relying on the result |
| --- | --- | --- |
| Install or upgrade | [Install](../README.md#install) · [Upgrade](upgrading.md) | [Interpreter, platform and wheel availability](spec/support-matrix-v1.md#interpreters-and-platforms) |
| Write and format a query | [Style](style.md) · [Worked example](worked-example.md) · [Language](language.md) | [Diagnostics](spec/diagnostics.md) · [Editor and VS Code](editor-lsp.md) |
| Move from one file to modules | [Projects and packages](project-package.md) · [Configuration](spec/pietto-config-v1.md) | [Bind a database contract](project-package.md#writing-a-contract-for-an-existing-database) |
| Recompile after edits | [Incremental compilation and its limits](references/incremental-compilation.md) | Choose among editor synchronization, a project session and the Linux review cache. |
| Select a database | [One payment report on four targets](payments/README.md) · [Feature overview](capabilities.md) | [Numbers and precision](numeric-types.md) · [Target versions and evidence](spec/support-matrix-v1.md#targets-and-accepted-releases) |
| Compile warehouse SQL | [BigQuery example](spec/warehouse-sql-v1.md#try-it) · [Snowflake, BigQuery, Trino and Redshift](spec/warehouse-sql-v1.md#choose-the-target) | [Offline limits](spec/warehouse-sql-v1.md#limits-and-artifacts) · No live service has been verified. |
| Investigate a refusal | [Check and emission by mode](capabilities.md) | [Check a project query against its target](spec/capability-report-v1.md) |
| Review an expensive query | [Read candidate index keys](spec/index-advice-v1.md) | [When a MySQL lookup helps](spec/index-advice-v1.md#measurements) |
| See what a column reads | [Column lineage](spec/lineage-v1.md) · [Readers of a field](project-package.md#column-lineage) | Lineage reports what the check resolved; it reads no database, and an emission contract only for physical names. |
| Count each order once alongside its lines | [Try models in 15 minutes](models.md#try-models-in-15-minutes) · [Run five reports](models.md#run-the-five-reports) | [When groups overlap](models.md#can-i-add-the-groups) · [Model rules](language.md#models-paths-and-measures) |
| Restrict an agent to selected model fields | [Launch the local MCP server](../tools/pietto-review/MCP.md) · [Filter, sort and page](../tools/pietto-review/MCP.md#filter-sort-and-page-a-model) | Choose the field grants at startup. SQL is hidden by default. |
| Follow edges through a graph | [Recursive relations](language.md#recursive-relation-lets) | Choose between reachable vertices and paths with a depth limit. |
| Check a cross-database report | [Review the plan and snapshot evidence](../tools/pietto-review/FEDERATION.md) | The Linux tool works offline. The caller supplies the coordinated snapshot. |
| See the models of a project | [Semantic catalog](spec/semantic-catalog-v1.md) | `describe` reports what the check proved; it reads no database. |
| Ask a model for its measures without writing a query | [Request](spec/request-v1.md) | `emit-sql --request` writes the SQL of a JSON document; it runs nothing. |
| Find rows that break a rule | [Declare a check](language.md#data-rules) · [Its SQL](language.md#the-sql-of-data-rules) | `emit-sql FILE --kind check`, or `--project ROOT --all --kind check`, writes one count and one row query for each rule; you run them. `--name QUERY` selects [the rules that a query relies on](language.md#the-rules-that-a-query-relies-on). |
| Inspect a proposed database change | [Write a change block](language.md#change-blocks) | `emit-change` emits a review artifact. Check the actual catalog, permissions, effects and rollback plan separately. |
| Use Python | [Compile SQL](spec/python-compile-api-v1.md) · [Run read-only queries](execution.md) · [Exchange data](interop.md) | [Route requirements](spec/support-matrix-v1.md#execution-routes) |
| Integrate with other tools | [Export a dbt project](spec/dbt-export-v1.md) · [Export Cube models](spec/cube-export-v1.md) | Confirm the supported target, tool version and generated files. |
| Assess an old report | [Draft a contract](spec/contract-snapshot-v1.md) · [Import selected SQL](import.md) · [Convert a SQL Server report](import.md#convert-a-sql-server-report) · [Import a dbt project](import.md#convert-a-dbt-project) · [Compare the original and candidate](references/legacy-query-review.md) | Confirm the draft against the original schema. |

A successful `check` establishes facts about the source. SQL emission can
still fail for a particular dialect or contract. Execution and result
decoding require separate evidence. For example, a query may group valid
integers while its sum exceeds the result type.

## Which version am I reading?

- **Installed package.** Use `pietto --version`. Match it to the
  [release notes](release-notes.md) and [upgrade guide](upgrading.md).
  The [support matrix](spec/support-matrix-v1.md) distinguishes a published
  file from a tested combination. The [0.2.9 record](releases/0.2.9.md)
  lists the four published wheels, their checksums and the checks they passed.
- **0.2.10 candidate.** [Status](status.md) distinguishes this candidate
  from the published package. Start with the [upgrade checklist](upgrading.md#moving-from-029-to-0210).
  The Linux [review workspace](../tools/pietto-review/README.md) and
  [review skill](../skills/pietto-review/SKILL.md) are source-only.
- **Contracts.** Use the [reference index](spec/README.md) and
  [compatibility policy](spec/compatibility-policy-v1.md). A phase report
  records the decision and evidence at that time. Later releases can change
  behavior under the policy.
- **Future work.** The [roadmap](roadmap.md) and [decisions](decisions.md)
  explain open questions. See [historical records](history.md) for earlier
  experiments and their limits.

## Develop and verify

[Build and test](development.md) · [Product architecture](architecture/product-architecture-v1.md)
· [Zero-cost SQL lowering](architecture/zero-cost-lowering-v1.md)
· [Identity](architecture/identity-and-authority-laws-v1.md)
· [Layering](architecture/layering-and-coupling-laws-v1.md)
· [Workload governance](architecture/ci-workload-governance-v1.md)
· [Conformance corpus](../tests/conformance/README.md)
· [Dependency inventories](supply-chain.md)
· [Wheel size experiment](../tools/distribution/README.md)
· [Release rehearsal](../tools/publishing/README.md)
· [Third-party material](../THIRD_PARTY_NOTICES.md)
· [Logo files](assets/brand/README.md)

Compiler contributors can also consult the [value layer](../rust/crates/pyvalue/README.md)
and its [call sites](../rust/crates/pyvalue/inventory/value-layer-sites.md).

For design work, start with the [phase initiation review](architecture/phase-initiation-gate-v1.md),
[engineering lessons](references/engineering-lessons.md) and
[product lessons](references/product-design-lessons-v1.md).
