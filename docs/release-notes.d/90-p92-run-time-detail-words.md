### Run-time detail words follow one scheme

Every `failure.detail` of the execution API, saved results, relay, jobs and R2 is now a word of the
[Detail words](../spec/diagnostics.md#detail-words) table, `<subject>_<problem>` in lowercase, or
`internal_<label>` for a check that has no word of its own, most of them checks of Pietto's own records. A
detail with parameters keeps them after the word, each after a colon: `slot_value_mismatch:3:Int`. The table
gives each word's codes, its meaning, where the value or setting is that it names, and the way past it.

- Codes, reasons, categories, JSON shapes and SQL are unchanged. A program that matches `failure.detail` must
  match the new word; the former words have no alias. Where one former word named two causes, the code or the
  cause now chooses the word.
- The DuckDB Arrow route no longer gives one word to a source of the wrong columns or types, a NULL in a
  `NOT NULL` column, a value outside its domain and a repeated key: each has its own. The SQLite file route
  gives a NULL in such a column its own word as well.
- A query of another database than the route's is `route_dialect_mismatch`, and a server of another version
  `server_version_mismatch` on each server route.
- An attempt that Pietto ends at its deadline is `deadline_limit_exceeded`, on `mysql_rows` also when the reader
  asks for the next batch after it. A statement that the driver or the server ends there has no detail
  (`None`; on `sqlite_file` `engine_call_failed` with SQLite's number), and a failure past the deadline keeps
  the word of its own cause, such as `finalization_failed`.
- `load_bundle` names what is wrong with the bytes of a bundle by the `bundle_*` words
  that the note on query bundles in this release lists.
- `postgres_adbc` now returns a number of more than 256 characters that the column's declaration admits, such as
  `1.00` written with 300 zeros, as `postgres_rows` does. `0.2.7` refused each one with `EXECUTION_CARRIER`.
- Any other former word that the table below does not list is now `internal_` and that word in lowercase, without the
  first of these beginnings that it has: `PUBLIC_`, `POSTGRES_ADBC_`, `POSTGRES_`, `MYSQL_`, `DUCKDB_ARROW_`,
  `DUCKDB_`, `SQLITE_`, `EXECUTION_`. In the rest, `R2` is written `recovery`, `REALIZATION` `lowering` and
  `UNSUPPORTED` `not_admitted`. So `JOB_UNKNOWN` is `internal_job_unknown`, `MYSQL_VIEW_SYNTAX`
  `internal_view_syntax` and `PUBLIC_R2_LIVE_QUERY` `internal_recovery_live_query`.

| `detail` before | `detail` now |
| --- | --- |
| `ACCEPTANCE_BOUND` | `seconds_out_of_range`; `batch_rows_out_of_range` for `batch_rows` |
| `ACCEPTANCE_PURPOSE` | `purpose_not_admitted` |
| `ARROW_DEPENDENCY_MISSING` | `pyarrow_missing` |
| `ARROW_DEPENDENCY_VERSION` | `pyarrow_version_mismatch` |
| `BINDING_INVALID` | `slot_value_out_of_range` |
| `BINDING_PARAMETER:<ordinal>:<tag>` | `parameter_value_mismatch:<ordinal>:<tag>` |
| `BINDING_PARAMETERS` | `parameter_names_mismatch` |
| `BINDING_SLOTS` | `slot_count_mismatch` |
| `BINDING_VALUE:<ordinal>:<tag>` | `slot_value_mismatch:<ordinal>:<tag>` |
| `BINDING_VECTOR` | `saved_binding_mismatch`; `saved_binding_limit_exceeded` for values of more than 4 MiB |
| `COLLECTION_ENTRY` | `relay_collection_not_admitted` |
| `COLLECTION_LEAF` | `collection_child_not_admitted` |
| `COLLECTION_ROUTE` | `collection_route_not_admitted` |
| `COMPILED_CODE_ORIGIN` | `code_origin_unproven` |
| `COMPILED_COMPATIBILITY` | `code_identity_mismatch`; from `load_bundle` `bundle_compatibility_mismatch` or `bundle_producer_mismatch` |
| `COMPILED_CONTENT_PIN` | `bundle_pin_mismatch` |
| `COMPILED_EXECUTION_ROUTE` | `query_route_mismatch` |
| `COMPILED_FRESH_PROFILE_REQUIRED` | `fresh_profile_missing` |
| `DUCKDB_ARROW_CAPTURE_COPY` | `capture_copy_failed` |
| `DUCKDB_ARROW_CAPTURE_LIMIT` | `capture_limit_exceeded` |
| `DUCKDB_ARROW_SCHEMA` | `source_schema_mismatch`; `source_null_found` for a NULL, `source_value_out_of_range` for a value outside its domain, `source_key_duplicate` for a repeated key |
| `DUCKDB_BUNDLE_ENTRY` | `bundle_dialect_not_admitted` |
| `DUCKDB_DRIVER_PROFILE` | `driver_profile_mismatch` |
| `DUCKDB_FLOAT_DIVISION_BY_ZERO` | `float_division_by_zero` |
| `DUCKDB_FLOAT_OVERFLOW` | `float_overflow` |
| `DUCKDB_FLOAT_UNDERFLOW` | `float_underflow` |
| `DUCKDB_RESULT_CHECK` | `result_value_mismatch` |
| `DUCKDB_SESSION_CONTEXT` | `session_setting_mismatch` |
| `EXECUTION_ACCESS` | `access_not_admitted` |
| `EXECUTION_ACCESS_PROFILE` | `access_profile_not_admitted` |
| `EXECUTION_AMBIENT_CONNECTION_PROFILE` | `ambient_connection_profile_conflict` |
| `EXECUTION_ARTIFACT` | `query_artifact_mismatch` |
| `EXECUTION_CANCELED` | `deadline_limit_exceeded` with `PIE-R3001`, else `internal_canceled` |
| `EXECUTION_CARRIER` | `internal_carrier`; `result_value_out_of_range` for NaN, an infinity or a number of more than 256 characters that the column's declaration does not admit, in a numeric column on `postgres_adbc` |
| `EXECUTION_CONNECTION` | `session_connection_mismatch` |
| `EXECUTION_CONTEXT` | `session_context_mismatch` |
| `EXECUTION_DEADLINE` | `deadline_limit_exceeded` |
| `EXECUTION_DEPENDENCY_MISSING` | `dependency_missing` |
| `EXECUTION_FINALIZATION` | `finalization_failed` |
| `EXECUTION_ISOLATION` | `isolation_not_admitted` |
| `EXECUTION_LIMITS` | `limits_not_admitted` |
| `EXECUTION_METADATA` | `result_metadata_mismatch` |
| `EXECUTION_NULL_DEVICE` | `null_device_missing` |
| `EXECUTION_REQUEST` | `request_not_admitted` |
| `EXECUTION_RESOURCE_LIMIT` | `resource_limit_exceeded`; `batch_limit_exceeded` for `batch_bytes` on `duckdb_arrow` and `sqlite_file`, `collection_limit_exceeded` for the child rows of a collection |
| `EXECUTION_REUSE` | `handle_reuse_not_admitted` |
| `EXECUTION_TARGET_VERSION` | `server_version_mismatch` |
| `GUARD_RESOURCE_LIMIT` | `guard_resource_limit_exceeded` |
| `INTEROP_CLOSED` | `closed_batch_not_admitted` |
| `IPC_FRAME` | `ipc_frame_mismatch` |
| `JOB_COMPATIBILITY` | `job_code_mismatch` |
| `LIMIT` | `result_width_limit_exceeded` with `PIE-R1004`, else `batch_limit_exceeded` |
| `MEANING_OUTPUT` | `parameter_output_not_admitted` |
| `MEANING_UNAVAILABLE` | `field_meaning_missing` |
| `MYSQL_AUTHENTICATION_PROFILE` | `account_authentication_not_admitted` |
| `MYSQL_DEPLOYMENT_PREMISE_REQUIRED` | `premise_missing` |
| `MYSQL_DEPLOYMENT_PREMISE_SCOPE` | `premise_scope_mismatch` |
| `MYSQL_NATIVE_CONTEXT` | `session_context_mismatch`; `server_version_mismatch` for the server's version, `session_account_mismatch` for `account` and `roles` |
| `MYSQL_SOURCE_ENGINE` | `source_engine_not_admitted` |
| `MYSQL_SOURCE_METADATA_REQUIRED` | `source_catalog_missing` |
| `MYSQL_SOURCE_READ_TIME_GENERATED` | `source_generated_column_not_admitted` |
| `MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION` | `source_temporal_storage_mismatch` |
| `MYSQL_SOURCE_UNIQUE` | `source_key_duplicate` |
| `MYSQL_TABLE_FUNCTION_ROUTE` | `table_function_not_admitted` |
| `MYSQL_TRANSACTION_LIFETIME` | `deadline_limit_exceeded` when the deadline ended the session, else `internal_transaction_lifetime` |
| `MYSQL_VIEW_COMPUTED_COLUMN` | `view_computed_column_not_admitted` |
| `MYSQL_VIEW_DEFINITION_SIZE` | `view_definition_limit_exceeded` |
| `MYSQL_VIEW_DEPENDENCY_CYCLE` | `view_cycle_found` |
| `MYSQL_VIEW_EDGE_LIMIT` | `view_edge_limit_exceeded` |
| `MYSQL_VIEW_LEXICAL_CONTEXT` | `view_lexical_context_mismatch`; `session_context_mismatch` for a server with `sql_quote_show_create` off |
| `MYSQL_VIEW_NESTING` | `view_nesting_limit_exceeded` |
| `MYSQL_VIEW_OBJECT_LIMIT` | `view_object_limit_exceeded` |
| `MYSQL_VIEW_RESOURCE_LIMIT` | `view_resource_limit_exceeded` |
| `MYSQL_VIEW_SECURITY_LIMIT` | `view_security_limit_exceeded` |
| `MYSQL_VIEW_TOKEN_LIMIT` | `view_token_limit_exceeded` |
| `MYSQL_VIEW_UNQUALIFIED_CALL` | `view_call_not_admitted` |
| `MYSQL_ZERO_SOURCE_ROUTE` | `physical_source_missing` |
| `NULL` | `result_null_found` |
| `PACKAGE_ROOT_ENTRY` | `package_root_query_not_admitted` |
| `POSTGRES_ADBC_CONNECTION_IDENTITY` | `session_connection_mismatch` |
| `POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED` | `premise_missing` |
| `POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE` | `premise_scope_mismatch` |
| `POSTGRES_ADBC_DRIVER_LIBRARY` | `driver_library_mismatch` |
| `POSTGRES_ADBC_DRIVER_PROFILE` | `driver_profile_mismatch` |
| `POSTGRES_ADBC_INITIAL_TRANSACTION` | `transaction_status_mismatch` |
| `POSTGRES_ADBC_NATIVE_CONTEXT` | `session_context_mismatch`; `server_version_mismatch` for the server's version |
| `POSTGRES_ADBC_TRANSACTION_CHANGED` | `transaction_mismatch` |
| `POSTGRES_ADBC_TRANSACTION_STATUS` | `transaction_status_mismatch` |
| `POSTGRES_ADBC_TRANSACTION_UNESTABLISHED` | `transaction_missing` |
| `POSTGRES_DEPLOYMENT_PREMISE_REQUIRED` | `premise_missing` |
| `POSTGRES_DEPLOYMENT_PREMISE_SCOPE` | `premise_scope_mismatch` |
| `POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED` | `view_call_not_admitted` |
| `POSTGRES_SOURCE_CATALOG_REQUIRED` | `source_catalog_missing` |
| `POSTGRES_SOURCE_COLLATION_NOT_QUALIFIED` | `source_collation_not_admitted` |
| `POSTGRES_SOURCE_CONTEXT_REQUIRED` | `source_context_missing` |
| `POSTGRES_SOURCE_CYCLE_OR_DEPTH` | `view_cycle_found` |
| `POSTGRES_SOURCE_ENCODING` | `source_encoding_mismatch` |
| `POSTGRES_SOURCE_NATIVE_CONTEXT` | `session_context_mismatch` |
| `POSTGRES_SOURCE_NODE_NOT_QUALIFIED` | `view_expression_not_admitted` |
| `POSTGRES_SOURCE_NOT_QUALIFIED` | `source_relation_not_admitted` |
| `POSTGRES_SOURCE_PREMISE_REQUIRED` | `source_premise_missing` |
| `POSTGRES_SOURCE_PROFILE_REQUIRED` | `source_profile_missing` |
| `POSTGRES_SOURCE_RESOURCE_LIMIT` | `source_resource_limit_exceeded`; `collection_limit_exceeded` for a bound of a collection |
| `POSTGRES_SOURCE_RLS_NOT_QUALIFIED` | `source_row_security_not_admitted` |
| `POSTGRES_SOURCE_TEMPORAL_UUID_QUALIFICATION` | `source_temporal_storage_mismatch` |
| `POSTGRES_SOURCE_TYPE_IO_NOT_QUALIFIED` | `source_type_io_not_admitted` |
| `POSTGRES_SOURCE_TYPE_NOT_QUALIFIED` | `source_type_not_admitted` |
| `POSTGRES_SOURCE_UNIQUE` | `source_key_duplicate` |
| `POSTGRES_TRANSACTION_CHANGED` | `transaction_mismatch` |
| `POSTGRES_TRANSACTION_NOT_ESTABLISHED` | `transaction_missing` |
| `POSTGRES_TRANSACTION_STATUS` | `transaction_status_mismatch` |
| `PREMISE_VERIFY_KEYS` | `premise_verify_not_admitted` |
| `PUBLIC_ACCESS_REQUIRED` | `access_missing` |
| `PUBLIC_ACCESS_TYPE` | `access_type_mismatch` |
| `PUBLIC_BATCH_CLOSED` | `closed_batch_not_admitted` |
| `PUBLIC_BUNDLE_CODE_IDENTITY` | `accepted_compatibility_mismatch` |
| `PUBLIC_BUNDLE_SIZE` | `bundle_size_out_of_range` |
| `PUBLIC_CHECKPOINT` | `checkpoint_type_mismatch` |
| `PUBLIC_CHECKPOINT_REQUIRED` | `checkpoint_missing` |
| `PUBLIC_CLOSING_REQUIRED` | `closing_missing` |
| `PUBLIC_COMPATIBILITY` | `compatibility_type_mismatch` |
| `PUBLIC_COMPILE_ARGUMENT` | `compile_argument_missing` with `PIE-R1001`, else `compile_argument_mismatch` |
| `PUBLIC_CONSUMER` | `consumer_type_mismatch` |
| `PUBLIC_GENERATION` | `generation_type_mismatch` |
| `PUBLIC_GENERATION_REQUIRED` | `generation_missing` |
| `PUBLIC_GENERATION_TYPE` | `generation_type_mismatch` |
| `PUBLIC_ISOLATION_REQUIRED` | `isolation_missing` |
| `PUBLIC_JOB` | `job_type_mismatch` |
| `PUBLIC_JOB_REQUIRED` | `job_missing` |
| `PUBLIC_JOB_TYPE` | `job_type_mismatch` |
| `PUBLIC_LIMITS_REQUIRED` | `limits_missing` |
| `PUBLIC_LIMITS_TYPE` | `limits_type_mismatch` |
| `PUBLIC_OPERATION` | `operation_type_mismatch` |
| `PUBLIC_OPERATION_DISTINCT` | `operation_duplicate` |
| `PUBLIC_OPERATION_IDENTITY` | `operation_identity_mismatch` |
| `PUBLIC_OPERATION_REQUIRED` | `operation_missing` |
| `PUBLIC_OPERATION_TYPE` | `operation_type_mismatch` |
| `PUBLIC_PARAMETERS_TYPE` | `parameters_type_mismatch` |
| `PUBLIC_PAYLOAD_REQUIRED` | `payload_missing` |
| `PUBLIC_PAYLOAD_TYPE` | `payload_type_mismatch` |
| `PUBLIC_PREMISE_REQUIRED` | `premise_missing` |
| `PUBLIC_PREMISE_TYPE` | `premise_type_mismatch` |
| `PUBLIC_PUBLICATION_ARGUMENT` | `publication_argument_mismatch` |
| `PUBLIC_PURPOSE_REQUIRED` | `purpose_missing` |
| `PUBLIC_QUERY_REQUIRED` | `query_missing` |
| `PUBLIC_QUERY_TYPE` | `query_type_mismatch` |
| `PUBLIC_R2_COLLECTION` | `recovery_collection_not_admitted` |
| `PUBLIC_R2_COMPUTED_GROUP_KEY` | `recovery_group_key_not_admitted` |
| `PUBLIC_R2_PAIRED_FORM` | `recovery_paired_form_not_admitted` |
| `PUBLIC_R2_SOURCE_CLOSURE` | `recovery_source_closure_mismatch` |
| `PUBLIC_R2_SOURCE_ORDER` | `recovery_source_order_mismatch` |
| `PUBLIC_R2_STATEMENT_SNAPSHOT` | `recovery_statement_time_not_admitted` |
| `PUBLIC_R2_TABLE_FUNCTION_COORDINATE_BASIS` | `recovery_table_function_not_admitted` |
| `PUBLIC_R2_TRUST` | `recovery_trust_mismatch` |
| `PUBLIC_R2_UNQUALIFIED_FORM` | `recovery_form_not_admitted`; `recovery_order_key_not_admitted` for a value computed only to order by it |
| `PUBLIC_R2_VALUES_COORDINATE_BASIS` | `recovery_values_not_admitted` |
| `PUBLIC_REGISTER_OPERATION` | `register_operation_mismatch` |
| `PUBLIC_ROUTE_REQUIRED` | `route_missing` |
| `PUBLIC_ROUTE_TYPE` | `route_type_mismatch` |
| `PUBLIC_ROUTE_UNAVAILABLE` | `route_not_admitted`; `route_dialect_mismatch` for a query of another database than the route's |
| `PUBLIC_SAVED_BATCH` | `saved_batch_mismatch` |
| `PUBLIC_SECONDS_REQUIRED` | `seconds_missing` |
| `PUBLIC_TRUST_INPUT_REQUIRED` | `trust_input_missing` |
| `PUBLIC_TRUST_INPUT_TYPE` | `trust_input_type_mismatch` |
| `PUBLIC_VALUES_REQUIRED` | `values_missing` |
| `PUBLIC_VALUES_TYPE` | `values_type_mismatch` |
| `PUBLIC_WORKSPACE_BUDGET` | `workspace_budget_missing` with `PIE-R1001`, else `workspace_budget_mismatch` |
| `PUBLIC_WORKSPACE_IDENTITY` | `workspace_identity_missing` with `PIE-R1001`, else `workspace_identity_mismatch` |
| `PUBLIC_WORKSPACE_REFERENCE` | `workspace_reference_mismatch` |
| `PUBLIC_WORKSPACE_ROOT` | `workspace_root_missing` with `PIE-R1001`, else `workspace_root_mismatch` |
| `REFERENCE_SINK_BUDGET` | `sink_budget_missing` with `PIE-R1001`, else `sink_budget_mismatch` |
| `REFERENCE_SINK_BUSY` | `busy_seconds_type_mismatch` |
| `REFERENCE_SINK_EPOCH` | `sink_epoch_missing` with `PIE-R1001`, else `sink_epoch_mismatch` |
| `REFERENCE_SINK_IDENTITY` | `sink_identity_missing` with `PIE-R1001`, else `sink_identity_mismatch` |
| `REFERENCE_SINK_NAMESPACE` | `sink_namespace_missing` with `PIE-R1001`, else `sink_namespace_mismatch` |
| `REFERENCE_SINK_RETENTION` | `sink_retention_missing` with `PIE-R1001`, else `sink_retention_mismatch` |
| `REFERENCE_SINK_ROOT` | `sink_root_missing` with `PIE-R1001`, else `sink_root_mismatch` |
| `REFINEMENT_COMPARISON_DOMAIN` | `refinement_comparison_not_admitted` |
| `REFINEMENT_EXPRESSION_BLOCK_READ` | `refinement_relation_read_not_admitted` |
| `REFINEMENT_LATERAL_JOIN` | `refinement_lateral_join_not_admitted` |
| `REFINEMENT_NATIVE_SQL` | `refinement_sql_not_admitted` |
| `REFINEMENT_RESOURCE_LIMIT` | `refinement_resource_limit_exceeded` |
| `SINK_BUDGET` | `sink_budget_limit_exceeded` |
| `SINK_CONTRACT` | `sink_contract_mismatch` |
| `SINK_IDENTITY` | `sink_identity_mismatch` |
| `SINK_IN_PROCESS` | `sink_open_conflict` |
| `SINK_SETTINGS` | `sink_settings_mismatch` |
| `SQLITE_BUILD` | `engine_build_mismatch` |
| `SQLITE_BUNDLE_ENTRY` | `bundle_dialect_not_admitted` |
| `SQLITE_ERRORCODE_<n>` | `engine_call_failed:<n>` |
| `SQLITE_FILE_ENCODING` | `file_encoding_mismatch` |
| `SQLITE_FILE_IN_PROCESS` | `file_open_conflict` |
| `SQLITE_FILE_LIMIT` | `file_size_limit_exceeded` |
| `SQLITE_FILE_TYPE` | `file_type_mismatch` |
| `SQLITE_INTEGER_OVERFLOW` | `int_overflow` |
| `SQLITE_RESULT_CHECK` | `result_value_mismatch` |
| `SQLITE_SESSION_CONTEXT` | `session_setting_mismatch` |
| `SQLITE_SOURCE_COLUMNS` | `source_columns_mismatch` |
| `SQLITE_SOURCE_INTEGRITY` | `source_integrity_failed` |
| `SQLITE_SOURCE_LIMIT` | `source_row_limit_exceeded` |
| `SQLITE_SOURCE_OBJECT` | `source_object_mismatch` |
| `SQLITE_SOURCE_UNIQUE` | `source_key_duplicate` |
| `SQLITE_SOURCE_VALUES` | `source_value_out_of_range`; `source_null_found` for a NULL |
| `VALUE_DOMAIN` | `result_value_out_of_range` |
| `WORKSPACE_BUSY_BOUND` | `busy_seconds_out_of_range` |
| `WORKSPACE_IN_PROCESS` | `workspace_open_conflict` |
| `WORKSPACE_PROFILE_PLATFORM` | `workspace_platform_mismatch` |
| `WORKSPACE_PROFILE_SQLITE` | `workspace_engine_mismatch` |
