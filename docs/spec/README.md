# Reference index

[Documentation](../README.md) · [Release notes](../release-notes.md) ·
[Earlier design and validation records](../history.md)

## Check support first

Use the [support matrix](support-matrix-v1.md) for tested combinations of
platform, interpreter, database version and execution route. For a quick
comparison, consult the [feature overview](../capabilities.md). With a
specific project contract, run a
[query capability report](capability-report-v1.md). A report can confirm
emission while execution and reading remain unknown.

The [compatibility policy](compatibility-policy-v1.md#scope) defines which
parts of these references carry commitments. Check the [alpha list](compatibility-policy-v1.md#alpha-surfaces)
and the [rules before the first stable release](compatibility-policy-v1.md#before-the-first-stable-release)
when upgrading.

## Look up a contract

| Topic | References |
| --- | --- |
| Source and project structure | [Language](../language.md) · [Modules, packages and emission](../project-package.md) · [Configuration](pietto-config-v1.md) · [Offline contracts](contract-snapshot-v1.md) |
| Automation | [CLI JSON](cli-json-v1.md) · [Project CLI JSON](project-cli-json-v2.md) · [Diagnostic codes](diagnostics.md) |
| Metadata | [Semantic artifact](semantic-metadata-artifact-v1.md) · [Relation columns](project-relation-columns-v1.md) · [Column lineage](lineage-v1.md) · [Semantic catalog](semantic-catalog-v1.md) · [Request](request-v1.md) |
| Python | [Compilation](python-compile-api-v1.md) · [Execution, results and jobs](../execution.md) · [Data exchange](../interop.md) |
| Offline compilation | [Snowflake, BigQuery, Trino and Redshift](warehouse-sql-v1.md) |
| Local analysis | [DuckDB over Arrow](duckdb-arrow-route-v1.md) · [SQLite files](sqlite-project-v1.md) |
| Query planning | [Offline index advice and MySQL statistics](index-advice-v1.md) |
| Editors | [LSP guide](../editor-lsp.md) · [Diagnostics protocol](lsp-diagnostics-v1.md) · [Editor facts](lsp-editor-facts-v1.md) |
| Export formats | [dbt](dbt-export-v1.md) · [Cube](cube-export-v1.md) |
| Expected outputs | [Golden fixture policy](golden-fixture-policy-v1.md) · [Conformance cases](../../tests/conformance/README.md) |

## Interpret older specifications

Use the [freeze ledger](../roadmap.md#phase82-freeze-ledger) and
[incorporated sections](compatibility-policy-v1.md#scope) to identify
the exact historical text that still applies. The other design documents
in this directory record implementation decisions and earlier experiments.
The [history index](../history.md) groups them by subject and phase so
existing citations and heading anchors continue to resolve.
