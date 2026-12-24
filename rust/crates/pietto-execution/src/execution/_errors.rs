//! Mirror of `pietto.execution._errors` (`src/pietto/execution/_errors.py`, 565 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use pietto_diag::details;
use pietto_exec::_project::project_key_verification::RelationKey;

/// py: `execution/_errors.py:40`
pub const CODES: &[(&str, &[&str])] = &[
    (
        "PIE-R1001",
        &[
            "INPUT_MISSING",
            "a required argument is None; Pietto never substitutes a default for it",
        ],
    ),
    (
        "PIE-R1002",
        &[
            "INPUT_INVALID",
            "an input has the wrong type or an unsupported value",
        ],
    ),
    (
        "PIE-R1003",
        &[
            "ROUTE_REFUSED",
            "the route is not available in this alpha or does not fit the compiled query",
        ],
    ),
    (
        "PIE-R1004",
        &[
            "QUERY_NOT_EXECUTABLE",
            "the verified query cannot be prepared for execution",
        ],
    ),
    (
        "PIE-R1005",
        &[
            "CODE_IDENTITY",
            "the installed Pietto or ANTLR runtime code is not the code the query was compiled or accepted for, or its identity cannot be established",
        ],
    ),
    (
        "PIE-R1006",
        &[
            "VALUE_REFUSED",
            "the values do not fit the query's slots: their number differs, or a value's exact type or range is not its slot's",
        ],
    ),
    (
        "PIE-R1007",
        &[
            "BUNDLE_CONTENT",
            "the bundle bytes are not the bytes the expected pin names",
        ],
    ),
    (
        "PIE-R1008",
        &[
            "BUNDLE_NOT_ACCEPTED",
            "the bundle bytes are not what export_bundle() writes, name other code than the accepted compatibility, hold other inputs than the accepted producer names, or hold inputs that do not compile; or a pin, producer or compatibility given to recover() is not the one of the query's bundle",
        ],
    ),
    (
        "PIE-R1009",
        &[
            "WORKSPACE_REFUSED",
            "the saved-result workspace is absent, invalid, unqualified or not v7",
        ],
    ),
    (
        "PIE-R1010",
        &[
            "OPERATION_REFUSED",
            "the caller operation identity is invalid or conflicts with a recorded step",
        ],
    ),
    (
        "PIE-R1999",
        &[
            "REQUEST_UNCLASSIFIED",
            "the request was refused for a reason this alpha does not classify yet",
        ],
    ),
    (
        "PIE-R2001",
        &[
            "DEPENDENCY_MISSING",
            "a pinned dependency of the route is not installed; install the selected route's documented extra",
        ],
    ),
    (
        "PIE-R2002",
        &[
            "DRIVER_PROFILE",
            "the importable driver or PyArrow is not the route's pinned distribution, version and selected binary implementation, or is a copy from another location; or the driver or PyArrow cannot be loaded",
        ],
    ),
    (
        "PIE-R2003",
        &[
            "AMBIENT_ENVIRONMENT",
            "a refused route environment variable is set; unset it for this process",
        ],
    ),
    (
        "PIE-R2004",
        &[
            "CONNECTION_FAILED",
            "the selected route's connection, TLS profile or authentication failed; PostgreSQL requires TCP SCRAM-SHA-256, a password encrypted with password_encryption='scram-sha-256', a first matching pg_hba.conf scram-sha-256 line and, with a ca_file, a server certificate that this CA verifies for the host; MySQL requires caching_sha2_password, TLS and a caller CA that verifies server identity",
        ],
    ),
    (
        "PIE-R2005",
        &[
            "TARGET_VERSION",
            concat!(
                "the server is not the selected route's pinned version (PostgreSQL ",
                pietto_emit::postgres_release!(),
                " or MySQL ",
                pietto_emit::mysql_release!(),
                ")"
            ),
        ],
    ),
    (
        "PIE-R2006",
        &[
            "SESSION_CONTEXT",
            "the session or its read-only transaction does not have the required settings",
        ],
    ),
    (
        "PIE-R2007",
        &[
            "SOURCE_QUALIFICATION",
            "a source relation does not qualify under the declared deployment premise",
        ],
    ),
    (
        "PIE-R3001",
        &[
            "DEADLINE",
            "the attempt reached its deadline (limits.seconds)",
        ],
    ),
    (
        "PIE-R3002",
        &[
            "STATEMENT_TIMEOUT",
            "the server canceled a statement at the 10 second statement limit",
        ],
    ),
    (
        "PIE-R3003",
        &[
            "SERVER_ERROR",
            "the server or the open connection reported an error",
        ],
    ),
    (
        "PIE-R3004",
        &[
            "RESOURCE_LIMIT",
            "a row or byte limit would be exceeded; the whole batch was refused, not truncated",
        ],
    ),
    (
        "PIE-R3005",
        &[
            "RESULT_CHECK",
            "returned metadata or values do not match the result contract",
        ],
    ),
    (
        "PIE-R3006",
        &[
            "FINALIZATION",
            "the attempt could not commit or clean up at its end",
        ],
    ),
    (
        "PIE-R3007",
        &[
            "CONSUMER_ERROR",
            "the caller's code raised inside the with block",
        ],
    ),
    (
        "PIE-R3008",
        &[
            "INTERRUPTED",
            "a BaseException that is not an Exception, such as KeyboardInterrupt, ended the attempt",
        ],
    ),
    (
        "PIE-R3009",
        &[
            "CANCELLED",
            "the caller cancelled the attempt before it completed",
        ],
    ),
    (
        "PIE-R3999",
        &[
            "ATTEMPT_UNCLASSIFIED",
            "the attempt failed for a reason this alpha does not classify yet",
        ],
    ),
    (
        "PIE-R4001",
        &[
            "HANDLE_REUSED",
            "a result handle runs one attempt once; call execute() again for another",
        ],
    ),
    ("PIE-R4002", &["BATCH_CLOSED", "the batch is closed"]),
    (
        "PIE-R4003",
        &[
            "BATCH_TRANSFER",
            "the batch cannot be exported as requested",
        ],
    ),
    (
        "PIE-R4004",
        &[
            "SCHEMA_EXPORT",
            "the result schema cannot be exported: PyArrow is missing, is not the pinned distribution or cannot be loaded, or the schema cannot be built; the attempt is unchanged",
        ],
    ),
    ("PIE-R5001", &["CLEANUP_FAILED", "a cleanup step failed"]),
    (
        "PIE-R5002",
        &[
            "DROPPED_UNCLOSED",
            "an open result handle was garbage-collected, or was still open at interpreter exit, without close(); use it as a context manager",
        ],
    ),
];

/// py: `execution/_errors.py:215`
pub const _REQUEST: &[(&str, &str)] = &[
    ("POSTGRES_DEPLOYMENT_PREMISE_REQUIRED", "PIE-R1001"),
    ("POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED", "PIE-R1001"),
    ("MYSQL_DEPLOYMENT_PREMISE_REQUIRED", "PIE-R1001"),
    ("EXECUTION_REQUEST", "PIE-R1002"),
    ("EXECUTION_ARTIFACT", "PIE-R1002"),
    ("EXECUTION_ACCESS", "PIE-R1002"),
    ("EXECUTION_ACCESS_PROFILE", "PIE-R1002"),
    ("EXECUTION_LIMITS", "PIE-R1002"),
    ("EXECUTION_ISOLATION", "PIE-R1002"),
    ("POSTGRES_DEPLOYMENT_PREMISE_INVALID", "PIE-R1002"),
    ("POSTGRES_DEPLOYMENT_PREMISE_SCOPE", "PIE-R1002"),
    ("POSTGRES_ADBC_DEPLOYMENT_PREMISE_INVALID", "PIE-R1002"),
    ("POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE", "PIE-R1002"),
    ("MYSQL_DEPLOYMENT_PREMISE_INVALID", "PIE-R1002"),
    ("MYSQL_DEPLOYMENT_PREMISE_SCOPE", "PIE-R1002"),
    ("EXECUTION_AMBIENT_CONNECTION_PROFILE", "PIE-R2003"),
    ("COMPILED_FRESH_PROFILE_REQUIRED", "PIE-R1003"),
    ("COMPILED_EXECUTION_ROUTE", "PIE-R1003"),
    ("MYSQL_ZERO_SOURCE_ROUTE", "PIE-R1003"),
    ("MYSQL_TABLE_FUNCTION_ROUTE", "PIE-R1003"),
    ("COLLECTION_ROUTE", "PIE-R1003"),
    ("EXECUTION_TARGET", "PIE-R1003"),
    ("UNFULFILLED_RUNTIME_OBLIGATION", "PIE-R1004"),
    ("EXECUTION_PRODUCER_NOT_DELIVERED", "PIE-R1004"),
    ("EXECUTION_REALIZATION_NOT_DELIVERED", "PIE-R1004"),
    ("COLLECTION_LEAF", "PIE-R1004"),
    ("COMPILED_COMPATIBILITY", "PIE-R1005"),
    ("COMPILED_CODE_ORIGIN", "PIE-R1005"),
    ("BINDING_SLOTS", "PIE-R1006"),
    ("BINDING_PARAMETERS", "PIE-R1006"),
];

/// py: `execution/_errors.py:248`
pub const _BUNDLE: &[(&str, &str)] = &[
    ("COMPILED_CODE_ORIGIN", "PIE-R1005"),
    ("accepted_compatibility_mismatch", "PIE-R1005"),
    ("bundle_size_out_of_range", "PIE-R1002"),
    ("bundle_pin_mismatch", "PIE-R1007"),
    ("bundle_format_mismatch", "PIE-R1008"),
    ("bundle_compatibility_mismatch", "PIE-R1008"),
    ("bundle_producer_mismatch", "PIE-R1008"),
    ("bundle_inputs_failed", "PIE-R1008"),
    ("bundle_inputs_unrepresentable", "PIE-R1004"),
    ("internal_bundle_mismatch", "PIE-R1004"),
];

/// py: `execution/_errors.py:255`
pub const _ATTEMPT: &[(&str, &str)] = &[
    ("EXECUTION_DEPENDENCY_MISSING", "PIE-R2001"),
    ("ARROW_DEPENDENCY_MISSING", "PIE-R2001"),
    ("EXECUTION_DRIVER_VERSION", "PIE-R2002"),
    ("ARROW_DEPENDENCY_VERSION", "PIE-R2002"),
    ("POSTGRES_DRIVER_LIBRARY", "PIE-R2002"),
    ("POSTGRES_ADBC_DRIVER_PROFILE", "PIE-R2002"),
    ("POSTGRES_ADBC_DRIVER_LIBRARY", "PIE-R2002"),
    ("DUCKDB_DRIVER_PROFILE", "PIE-R2002"),
    ("SQLITE_FILE_TYPE", "PIE-R2004"),
    ("SQLITE_FILE_IN_PROCESS", "PIE-R2004"),
    ("EXECUTION_AMBIENT_CONNECTION_PROFILE", "PIE-R2003"),
    ("EXECUTION_TARGET_VERSION", "PIE-R2005"),
    ("EXECUTION_CONTEXT", "PIE-R2006"),
    ("EXECUTION_CONNECTION", "PIE-R2006"),
    ("POSTGRES_SOURCE_NATIVE_CONTEXT", "PIE-R2006"),
    ("DUCKDB_SESSION_CONTEXT", "PIE-R2006"),
    ("SQLITE_SESSION_CONTEXT", "PIE-R2006"),
    ("SQLITE_FILE_ENCODING", "PIE-R2007"),
    ("POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE", "PIE-R2007"),
    ("MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION", "PIE-R2007"),
    ("MYSQL_SOURCE_UNIQUE", "PIE-R2007"),
    ("EXECUTION_DEADLINE", "PIE-R3001"),
    ("EXECUTION_RESOURCE_LIMIT", "PIE-R3004"),
    ("POSTGRES_SOURCE_RESOURCE_LIMIT", "PIE-R3004"),
    ("COLLECTION_RESOURCE_LIMIT", "PIE-R3004"),
    ("MYSQL_VIEW_DEFINITION_SIZE", "PIE-R3004"),
    ("MYSQL_VIEW_EDGE_LIMIT", "PIE-R3004"),
    ("MYSQL_VIEW_OBJECT_LIMIT", "PIE-R3004"),
    ("MYSQL_VIEW_RESOURCE_LIMIT", "PIE-R3004"),
    ("MYSQL_VIEW_SECURITY_LIMIT", "PIE-R3004"),
    ("MYSQL_VIEW_TOKEN_LIMIT", "PIE-R3004"),
    ("GUARD_RESOURCE_LIMIT", "PIE-R3004"),
    ("LIMIT", "PIE-R3004"),
    ("SQLITE_FILE_LIMIT", "PIE-R3004"),
    ("SQLITE_SOURCE_LIMIT", "PIE-R3004"),
    ("EXECUTION_FINALIZATION", "PIE-R3006"),
];

/// py: `execution/_errors.py:292`
pub const _ATTEMPT_PREFIXES: &[&[&str]] = &[
    &["POSTGRES_ADBC_CONNECTION_", "PIE-R2006"],
    &["POSTGRES_ADBC_INITIAL_", "PIE-R2006"],
    &["POSTGRES_ADBC_TRANSACTION_", "PIE-R2006"],
    &["POSTGRES_TRANSACTION_", "PIE-R2006"],
    &["POSTGRES_SOURCE_", "PIE-R2007"],
    &["SQLITE_SOURCE_", "PIE-R2007"],
];

/// The public word of a private label, for the labels whose code tells two causes apart: with
/// this code the label has this word, with any other the word of [`_PUBLIC_WORDS`].
pub const _PUBLIC_WORDS_BY_CODE: &[(&str, &str, &str)] = &[
    ("EXECUTION_CANCELED", "PIE-R3001", "deadline_limit_exceeded"),
    ("LIMIT", "PIE-R1004", "result_width_limit_exceeded"),
    (
        "PUBLIC_COMPILE_ARGUMENT",
        "PIE-R1001",
        "compile_argument_missing",
    ),
    (
        "PUBLIC_WORKSPACE_BUDGET",
        "PIE-R1001",
        "workspace_budget_missing",
    ),
    (
        "PUBLIC_WORKSPACE_IDENTITY",
        "PIE-R1001",
        "workspace_identity_missing",
    ),
    (
        "PUBLIC_WORKSPACE_ROOT",
        "PIE-R1001",
        "workspace_root_missing",
    ),
    ("REFERENCE_SINK_BUDGET", "PIE-R1001", "sink_budget_missing"),
    ("REFERENCE_SINK_EPOCH", "PIE-R1001", "sink_epoch_missing"),
    (
        "REFERENCE_SINK_IDENTITY",
        "PIE-R1001",
        "sink_identity_missing",
    ),
    (
        "REFERENCE_SINK_NAMESPACE",
        "PIE-R1001",
        "sink_namespace_missing",
    ),
    (
        "REFERENCE_SINK_RETENTION",
        "PIE-R1001",
        "sink_retention_missing",
    ),
    ("REFERENCE_SINK_ROOT", "PIE-R1001", "sink_root_missing"),
];

/// The public word (`pietto_diag::details`) of a private label. The owners keep their labels; a
/// label that is not here names an internal check ([`project`]).
pub const _PUBLIC_WORDS: &[(&str, &str)] = &[
    ("ACCEPTANCE_BATCH_ROWS", "batch_rows_out_of_range"),
    ("ACCEPTANCE_BOUND", "seconds_out_of_range"),
    ("ACCEPTANCE_PURPOSE", "purpose_not_admitted"),
    ("ARROW_DEPENDENCY_MISSING", "pyarrow_missing"),
    ("ARROW_DEPENDENCY_VERSION", "pyarrow_version_mismatch"),
    ("BINDING_INVALID", "slot_value_out_of_range"),
    ("BINDING_PARAMETER", "parameter_value_mismatch"),
    ("BINDING_PARAMETERS", "parameter_names_mismatch"),
    ("BINDING_SLOTS", "slot_count_mismatch"),
    ("BINDING_VALUE", "slot_value_mismatch"),
    ("BINDING_VECTOR", "saved_binding_mismatch"),
    ("BINDING_VECTOR_SIZE", "saved_binding_limit_exceeded"),
    ("COLLECTION_ENTRY", "relay_collection_not_admitted"),
    ("COLLECTION_LEAF", "collection_child_not_admitted"),
    ("COLLECTION_RESOURCE_LIMIT", "collection_limit_exceeded"),
    ("COLLECTION_ROUTE", "collection_route_not_admitted"),
    ("COMPILED_CODE_ORIGIN", "code_origin_unproven"),
    ("COMPILED_COMPATIBILITY", "code_identity_mismatch"),
    ("COMPILED_EXECUTION_ROUTE", "query_route_mismatch"),
    ("COMPILED_FRESH_PROFILE_REQUIRED", "fresh_profile_missing"),
    ("DUCKDB_ARROW_CAPTURE_COPY", "capture_copy_failed"),
    ("DUCKDB_ARROW_CAPTURE_LIMIT", "capture_limit_exceeded"),
    ("DUCKDB_ARROW_NULL", "source_null_found"),
    ("DUCKDB_ARROW_SCHEMA", "source_schema_mismatch"),
    ("DUCKDB_ARROW_UNIQUE", "source_key_duplicate"),
    ("DUCKDB_ARROW_VALUES", "source_value_out_of_range"),
    ("DUCKDB_BUNDLE_ENTRY", "bundle_dialect_not_admitted"),
    ("DUCKDB_DRIVER_PROFILE", "driver_profile_mismatch"),
    ("DUCKDB_RESULT_CHECK", "result_value_mismatch"),
    ("DUCKDB_SESSION_CONTEXT", "session_setting_mismatch"),
    ("EXECUTION_ACCESS", "access_not_admitted"),
    ("EXECUTION_ACCESS_PROFILE", "access_profile_not_admitted"),
    (
        "EXECUTION_AMBIENT_CONNECTION_PROFILE",
        "ambient_connection_profile_conflict",
    ),
    ("EXECUTION_ARTIFACT", "query_artifact_mismatch"),
    ("EXECUTION_CONNECTION", "session_connection_mismatch"),
    ("EXECUTION_CONTEXT", "session_context_mismatch"),
    ("EXECUTION_DEADLINE", "deadline_limit_exceeded"),
    ("EXECUTION_DEPENDENCY_MISSING", "dependency_missing"),
    ("EXECUTION_FINALIZATION", "finalization_failed"),
    ("EXECUTION_ISOLATION", "isolation_not_admitted"),
    ("EXECUTION_LIMITS", "limits_not_admitted"),
    ("EXECUTION_METADATA", "result_metadata_mismatch"),
    ("EXECUTION_NULL_DEVICE", "null_device_missing"),
    ("EXECUTION_REQUEST", "request_not_admitted"),
    ("EXECUTION_RESOURCE_LIMIT", "resource_limit_exceeded"),
    ("EXECUTION_REUSE", "handle_reuse_not_admitted"),
    ("EXECUTION_TARGET", "route_dialect_mismatch"),
    ("EXECUTION_TARGET_VERSION", "server_version_mismatch"),
    ("GUARD_RESOURCE_LIMIT", "guard_resource_limit_exceeded"),
    ("INTEROP_CLOSED", "closed_batch_not_admitted"),
    ("IPC_FRAME", "ipc_frame_mismatch"),
    ("JOB_COMPATIBILITY", "job_code_mismatch"),
    ("LIMIT", "batch_limit_exceeded"),
    ("MEANING_OUTPUT", "parameter_output_not_admitted"),
    ("MEANING_UNAVAILABLE", "field_meaning_missing"),
    (
        "MYSQL_AUTHENTICATION_PROFILE",
        "account_authentication_not_admitted",
    ),
    ("MYSQL_DEPLOYMENT_PREMISE_REQUIRED", "premise_missing"),
    ("MYSQL_DEPLOYMENT_PREMISE_SCOPE", "premise_scope_mismatch"),
    ("MYSQL_NATIVE_CONTEXT", "session_context_mismatch"),
    ("MYSQL_SERVER_VERSION", "server_version_mismatch"),
    ("MYSQL_SESSION_ACCOUNT", "session_account_mismatch"),
    ("MYSQL_SOURCE_ENGINE", "source_engine_not_admitted"),
    ("MYSQL_SOURCE_METADATA_REQUIRED", "source_catalog_missing"),
    (
        "MYSQL_SOURCE_READ_TIME_GENERATED",
        "source_generated_column_not_admitted",
    ),
    (
        "MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION",
        "source_temporal_storage_mismatch",
    ),
    ("MYSQL_SOURCE_UNIQUE", "source_key_duplicate"),
    ("MYSQL_TABLE_FUNCTION_ROUTE", "table_function_not_admitted"),
    (
        "MYSQL_VIEW_COMPUTED_COLUMN",
        "view_computed_column_not_admitted",
    ),
    (
        "MYSQL_VIEW_DEFINITION_SIZE",
        "view_definition_limit_exceeded",
    ),
    ("MYSQL_VIEW_DEPENDENCY_CYCLE", "view_cycle_found"),
    ("MYSQL_VIEW_EDGE_LIMIT", "view_edge_limit_exceeded"),
    (
        "MYSQL_VIEW_LEXICAL_CONTEXT",
        "view_lexical_context_mismatch",
    ),
    ("MYSQL_VIEW_NESTING", "view_nesting_limit_exceeded"),
    ("MYSQL_VIEW_OBJECT_LIMIT", "view_object_limit_exceeded"),
    ("MYSQL_VIEW_RESOURCE_LIMIT", "view_resource_limit_exceeded"),
    ("MYSQL_VIEW_SECURITY_LIMIT", "view_security_limit_exceeded"),
    ("MYSQL_VIEW_TOKEN_LIMIT", "view_token_limit_exceeded"),
    ("MYSQL_VIEW_UNQUALIFIED_CALL", "view_call_not_admitted"),
    ("MYSQL_ZERO_SOURCE_ROUTE", "physical_source_missing"),
    ("NULL", "result_null_found"),
    ("PACKAGE_ROOT_ENTRY", "package_root_query_not_admitted"),
    (
        "POSTGRES_ADBC_CONNECTION_IDENTITY",
        "session_connection_mismatch",
    ),
    (
        "POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED",
        "premise_missing",
    ),
    (
        "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE",
        "premise_scope_mismatch",
    ),
    ("POSTGRES_ADBC_DRIVER_LIBRARY", "driver_library_mismatch"),
    ("POSTGRES_ADBC_DRIVER_PROFILE", "driver_profile_mismatch"),
    (
        "POSTGRES_ADBC_INITIAL_TRANSACTION",
        "transaction_status_mismatch",
    ),
    ("POSTGRES_ADBC_NATIVE_CONTEXT", "session_context_mismatch"),
    ("POSTGRES_ADBC_SERVER_VERSION", "server_version_mismatch"),
    ("POSTGRES_ADBC_TRANSACTION_CHANGED", "transaction_mismatch"),
    (
        "POSTGRES_ADBC_TRANSACTION_STATUS",
        "transaction_status_mismatch",
    ),
    (
        "POSTGRES_ADBC_TRANSACTION_UNESTABLISHED",
        "transaction_missing",
    ),
    ("POSTGRES_DEPLOYMENT_PREMISE_REQUIRED", "premise_missing"),
    (
        "POSTGRES_DEPLOYMENT_PREMISE_SCOPE",
        "premise_scope_mismatch",
    ),
    (
        "POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED",
        "view_call_not_admitted",
    ),
    ("POSTGRES_SOURCE_CATALOG_REQUIRED", "source_catalog_missing"),
    (
        "POSTGRES_SOURCE_COLLATION_NOT_QUALIFIED",
        "source_collation_not_admitted",
    ),
    ("POSTGRES_SOURCE_COLUMN_TYPE", "source_column_type_mismatch"),
    ("POSTGRES_SOURCE_CONTEXT_REQUIRED", "source_context_missing"),
    ("POSTGRES_SOURCE_CYCLE_OR_DEPTH", "view_cycle_found"),
    ("POSTGRES_SOURCE_ENCODING", "source_encoding_mismatch"),
    ("POSTGRES_SOURCE_NATIVE_CONTEXT", "session_context_mismatch"),
    (
        "POSTGRES_SOURCE_NODE_NOT_QUALIFIED",
        "view_expression_not_admitted",
    ),
    (
        "POSTGRES_SOURCE_NOT_QUALIFIED",
        "source_relation_not_admitted",
    ),
    ("POSTGRES_SOURCE_PREMISE_REQUIRED", "source_premise_missing"),
    ("POSTGRES_SOURCE_PROFILE_REQUIRED", "source_profile_missing"),
    (
        "POSTGRES_SOURCE_RESOURCE_LIMIT",
        "source_resource_limit_exceeded",
    ),
    (
        "POSTGRES_SOURCE_RLS_NOT_QUALIFIED",
        "source_row_security_not_admitted",
    ),
    (
        "POSTGRES_SOURCE_TEMPORAL_UUID_QUALIFICATION",
        "source_temporal_storage_mismatch",
    ),
    (
        "POSTGRES_SOURCE_TYPE_IO_NOT_QUALIFIED",
        "source_type_io_not_admitted",
    ),
    (
        "POSTGRES_SOURCE_TYPE_NOT_QUALIFIED",
        "source_type_not_admitted",
    ),
    ("POSTGRES_SOURCE_UNIQUE", "source_key_duplicate"),
    ("POSTGRES_TRANSACTION_CHANGED", "transaction_mismatch"),
    (
        "POSTGRES_TRANSACTION_NOT_ESTABLISHED",
        "transaction_missing",
    ),
    ("POSTGRES_TRANSACTION_STATUS", "transaction_status_mismatch"),
    ("PREMISE_VERIFY_KEYS", "premise_verify_not_admitted"),
    ("PUBLIC_ACCESS_REQUIRED", "access_missing"),
    ("PUBLIC_ACCESS_TYPE", "access_type_mismatch"),
    ("PUBLIC_BATCH_CLOSED", "closed_batch_not_admitted"),
    ("PUBLIC_CHECKPOINT", "checkpoint_type_mismatch"),
    ("PUBLIC_CHECKPOINT_REQUIRED", "checkpoint_missing"),
    ("PUBLIC_CLOSING_REQUIRED", "closing_missing"),
    ("PUBLIC_COMPATIBILITY", "compatibility_type_mismatch"),
    ("PUBLIC_COMPILE_ARGUMENT", "compile_argument_mismatch"),
    ("PUBLIC_CONSUMER", "consumer_type_mismatch"),
    ("PUBLIC_GENERATION", "generation_type_mismatch"),
    ("PUBLIC_GENERATION_REQUIRED", "generation_missing"),
    ("PUBLIC_GENERATION_TYPE", "generation_type_mismatch"),
    ("PUBLIC_ISOLATION_REQUIRED", "isolation_missing"),
    ("PUBLIC_JOB", "job_type_mismatch"),
    ("PUBLIC_JOB_REQUIRED", "job_missing"),
    ("PUBLIC_JOB_TYPE", "job_type_mismatch"),
    ("PUBLIC_LIMITS_REQUIRED", "limits_missing"),
    ("PUBLIC_LIMITS_TYPE", "limits_type_mismatch"),
    ("PUBLIC_OPERATION", "operation_type_mismatch"),
    ("PUBLIC_OPERATION_DISTINCT", "operation_duplicate"),
    ("PUBLIC_OPERATION_IDENTITY", "operation_identity_mismatch"),
    ("PUBLIC_OPERATION_REQUIRED", "operation_missing"),
    ("PUBLIC_OPERATION_TYPE", "operation_type_mismatch"),
    ("PUBLIC_PARAMETERS_TYPE", "parameters_type_mismatch"),
    ("PUBLIC_PAYLOAD_REQUIRED", "payload_missing"),
    ("PUBLIC_PAYLOAD_TYPE", "payload_type_mismatch"),
    ("PUBLIC_PREMISE_REQUIRED", "premise_missing"),
    ("PUBLIC_PREMISE_TYPE", "premise_type_mismatch"),
    (
        "PUBLIC_PUBLICATION_ARGUMENT",
        "publication_argument_mismatch",
    ),
    ("PUBLIC_PURPOSE_REQUIRED", "purpose_missing"),
    ("PUBLIC_QUERY_REQUIRED", "query_missing"),
    ("PUBLIC_QUERY_TYPE", "query_type_mismatch"),
    ("PUBLIC_R2_COLLECTION", "recovery_collection_not_admitted"),
    (
        "PUBLIC_R2_COMPUTED_GROUP_KEY",
        "recovery_group_key_not_admitted",
    ),
    ("PUBLIC_R2_ORDER_KEY", "recovery_order_key_not_admitted"),
    ("PUBLIC_R2_PAIRED_FORM", "recovery_paired_form_not_admitted"),
    (
        "PUBLIC_R2_SOURCE_CLOSURE",
        "recovery_source_closure_mismatch",
    ),
    ("PUBLIC_R2_SOURCE_ORDER", "recovery_source_order_mismatch"),
    (
        "PUBLIC_R2_STATEMENT_SNAPSHOT",
        "recovery_statement_time_not_admitted",
    ),
    (
        "PUBLIC_R2_TABLE_FUNCTION_COORDINATE_BASIS",
        "recovery_table_function_not_admitted",
    ),
    ("PUBLIC_R2_TRUST", "recovery_trust_mismatch"),
    ("PUBLIC_R2_UNQUALIFIED_FORM", "recovery_form_not_admitted"),
    (
        "PUBLIC_R2_VALUES_COORDINATE_BASIS",
        "recovery_values_not_admitted",
    ),
    ("PUBLIC_REGISTER_OPERATION", "register_operation_mismatch"),
    ("PUBLIC_ROUTE_REQUIRED", "route_missing"),
    ("PUBLIC_ROUTE_TYPE", "route_type_mismatch"),
    ("PUBLIC_ROUTE_UNAVAILABLE", "route_not_admitted"),
    ("PUBLIC_SAVED_BATCH", "saved_batch_mismatch"),
    ("PUBLIC_SECONDS_REQUIRED", "seconds_missing"),
    ("PUBLIC_TRUST_INPUT_REQUIRED", "trust_input_missing"),
    ("PUBLIC_TRUST_INPUT_TYPE", "trust_input_type_mismatch"),
    ("PUBLIC_VALUES_REQUIRED", "values_missing"),
    ("PUBLIC_VALUES_TYPE", "values_type_mismatch"),
    ("PUBLIC_WORKSPACE_BUDGET", "workspace_budget_mismatch"),
    ("PUBLIC_WORKSPACE_IDENTITY", "workspace_identity_mismatch"),
    ("PUBLIC_WORKSPACE_REFERENCE", "workspace_reference_mismatch"),
    ("PUBLIC_WORKSPACE_ROOT", "workspace_root_mismatch"),
    ("REFERENCE_SINK_BUDGET", "sink_budget_mismatch"),
    ("REFERENCE_SINK_BUSY", "busy_seconds_type_mismatch"),
    ("REFERENCE_SINK_EPOCH", "sink_epoch_mismatch"),
    ("REFERENCE_SINK_IDENTITY", "sink_identity_mismatch"),
    ("REFERENCE_SINK_NAMESPACE", "sink_namespace_mismatch"),
    ("REFERENCE_SINK_RETENTION", "sink_retention_mismatch"),
    ("REFERENCE_SINK_ROOT", "sink_root_mismatch"),
    (
        "REFINEMENT_COMPARISON_DOMAIN",
        "refinement_comparison_not_admitted",
    ),
    (
        "REFINEMENT_EXPRESSION_BLOCK_READ",
        "refinement_relation_read_not_admitted",
    ),
    (
        "REFINEMENT_LATERAL_JOIN",
        "refinement_lateral_join_not_admitted",
    ),
    ("REFINEMENT_NATIVE_SQL", "refinement_sql_not_admitted"),
    (
        "REFINEMENT_RESOURCE_LIMIT",
        "refinement_resource_limit_exceeded",
    ),
    ("SINK_BUDGET", "sink_budget_limit_exceeded"),
    ("SINK_CONTRACT", "sink_contract_mismatch"),
    ("SINK_IDENTITY", "sink_identity_mismatch"),
    ("SINK_IN_PROCESS", "sink_open_conflict"),
    ("SINK_SETTINGS", "sink_settings_mismatch"),
    ("SQLITE_BUILD", "engine_build_mismatch"),
    ("SQLITE_BUNDLE_ENTRY", "bundle_dialect_not_admitted"),
    ("SQLITE_FILE_ENCODING", "file_encoding_mismatch"),
    ("SQLITE_FILE_IN_PROCESS", "file_open_conflict"),
    ("SQLITE_FILE_LIMIT", "file_size_limit_exceeded"),
    ("SQLITE_FILE_TYPE", "file_type_mismatch"),
    ("SQLITE_INTEGER_OVERFLOW", "int_overflow"),
    ("SQLITE_RESULT_CHECK", "result_value_mismatch"),
    ("SQLITE_SESSION_CONTEXT", "session_setting_mismatch"),
    ("SQLITE_SOURCE_COLUMNS", "source_columns_mismatch"),
    ("SQLITE_SOURCE_INTEGRITY", "source_integrity_failed"),
    ("SQLITE_SOURCE_LIMIT", "source_row_limit_exceeded"),
    ("SQLITE_SOURCE_NULL", "source_null_found"),
    ("SQLITE_SOURCE_OBJECT", "source_object_mismatch"),
    ("SQLITE_SOURCE_UNIQUE", "source_key_duplicate"),
    ("SQLITE_SOURCE_VALUES", "source_value_out_of_range"),
    ("VALUE_DOMAIN", "result_value_out_of_range"),
    ("WORKSPACE_BUSY_BOUND", "busy_seconds_out_of_range"),
    ("WORKSPACE_IN_PROCESS", "workspace_open_conflict"),
    ("WORKSPACE_PROFILE_PLATFORM", "workspace_platform_mismatch"),
    ("WORKSPACE_PROFILE_SQLITE", "workspace_engine_mismatch"),
];

/// The classes of `_OWNER_ERRORS` (py 179), as `(type.__module__, type.__name__)`: the private owner
/// refusals that carry exactly one upper-case category word. Membership is exact type identity.
pub const _OWNER_ERRORS: &[(&str, &str)] = &[
    ("pietto._project.project_execution", "ExecutionError"),
    ("pietto._project.project_execution_template", "BindingError"),
    ("pietto._project.project_compiled_schema", "CompiledError"),
    (
        "pietto._project.project_guard_preparation",
        "GuardPreparationError",
    ),
    ("pietto._project.project_result_contract", "ResultError"),
    (
        "pietto._project.project_scalar_meaning",
        "ScalarMeaningError",
    ),
    (
        "pietto._project.project_execution_source",
        "SourceAdmissionError",
    ),
    (
        "pietto._project.project_mysql_view_source",
        "ViewSourceError",
    ),
    ("builtins", "ValueError"),
    ("builtins", "TimeoutError"),
];

/// `_QUERY_ERRORS` (py 192): refusals of the compiled query itself while an attempt is prepared.
pub const _QUERY_ERRORS: &[(&str, &str)] = &[
    ("pietto._project.project_execution_template", "BindingError"),
    ("pietto._project.project_compiled_schema", "CompiledError"),
    (
        "pietto._project.project_guard_preparation",
        "GuardPreparationError",
    ),
    ("pietto._project.project_result_contract", "ResultError"),
    (
        "pietto._project.project_scalar_meaning",
        "ScalarMeaningError",
    ),
    (
        "pietto._project.project_execution_source",
        "SourceAdmissionError",
    ),
    ("builtins", "ValueError"),
];

const COMPILED_ERROR: (&str, &str) = ("pietto._project.project_compiled_schema", "CompiledError");
pub(crate) const RESULT_ERROR: (&str, &str) =
    ("pietto._project.project_result_contract", "ResultError");
const SOURCE_ADMISSION_ERROR: (&str, &str) = (
    "pietto._project.project_execution_source",
    "SourceAdmissionError",
);
const VIEW_SOURCE_ERROR: (&str, &str) = (
    "pietto._project.project_mysql_view_source",
    "ViewSourceError",
);

/// `_DUCKDB_GUARDS` (py 204): the detail word of a checked DuckDB `Float` operation's error, or of
/// DuckDB's own error for a `Decimal` past its type, keyed by its exception class name and `args`
/// (a batch read raises it as `OSError`).
fn _duckdb_guard(name: &str, args: &[Option<String>]) -> Option<&'static str> {
    use pietto_emit::_project::project_duckdb_sql::{
        FLOAT_OVERFLOW, FLOAT_QUOTIENT_UNDERFLOW, FLOAT_UNDERFLOW, FLOAT_ZERO_DIVISOR,
    };
    use pietto_sql::sql::failures::DATE_OUT_OF_RANGE;
    let raised = |class: &str| name == class || name == "OSError";
    let [Some(text)] = args else { return None };
    let out_of_range =
        |text: &str| text.starts_with("Overflow in ") && text.contains(" of DECIMAL(");
    let conversion = |text: &str| {
        text.starts_with("Casting value \"")
            && text.contains(" to type DECIMAL(")
            && text.contains(") failed: value is out of range!")
            || text.starts_with("Could not cast value ") && text.contains(" to DECIMAL(")
    };
    if raised("OutOfRangeException")
        && text
            .strip_prefix("Out of Range Error: ")
            .is_some_and(out_of_range)
        || raised("ConversionException")
            && text
                .strip_prefix("Conversion Error: ")
                .is_some_and(conversion)
    {
        return Some("decimal_overflow");
    }
    if !raised("InvalidInputException") {
        return None;
    }
    let text = text.strip_prefix("Invalid Input Error: ")?;
    if text == FLOAT_OVERFLOW {
        Some("float_overflow")
    } else if text == FLOAT_UNDERFLOW || text == FLOAT_QUOTIENT_UNDERFLOW {
        Some("float_underflow")
    } else if text == FLOAT_ZERO_DIVISOR {
        Some("float_division_by_zero")
    } else if text == DATE_OUT_OF_RANGE {
        Some("date_out_of_range")
    } else if text.starts_with("Division by zero in expression (") {
        // DuckDB's own error, which only the `//` and `%` of an `Int` raise.
        Some("int_division_by_zero")
    } else {
        None
    }
}

/// Whether an owner's text is a private label, `[A-Z][A-Z0-9_]*`, a registered public word or an
/// `internal_*` word, alone or with the parameters `:[0-9]+:[A-Za-z]+`.
fn _word(text: &str) -> bool {
    let (head, params) = match text.split_once(':') {
        Some((head, params)) => (head, Some(params)),
        None => (text, None),
    };
    let label = head.starts_with(|c: char| c.is_ascii_uppercase())
        && (head.bytes()).all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    if !label && !head.starts_with("internal_") && details::lookup(head).is_none() {
        return false;
    }
    let Some(rest) = params else {
        return true;
    };
    let Some((digits, letters)) = rest.split_once(':') else {
        return false;
    };
    !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && !letters.is_empty()
        && letters.bytes().all(|b| b.is_ascii_alphabetic())
}

/// `_SQLSTATE.fullmatch(text)` (py 213): `[0-9A-Z]{5}`.
fn _sqlstate(text: &str) -> bool {
    text.len() == 5
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

fn lookup(table: &[(&str, &'static str)], word: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(key, _)| *key == word)
        .map(|(_, code)| *code)
}

/// The public detail word of an owner's `label` under `code`: the label's word of the two tables,
/// `internal_<label>` for any other label, and a public word as it is. Parameters after the first
/// colon stay. A debug build stops at a word without a row in the registry.
pub fn project(code: &str, label: &str) -> String {
    let word = _word_of(code, label);
    debug_assert!(
        _registered(&word, None),
        "{word} is not registered in pietto_diag::details"
    );
    word
}

/// Whether the registry holds `word` as a run-time word, with `code` when one is given. The
/// `internal_*` words have no rows of their own.
fn _registered(word: &str, code: Option<&str>) -> bool {
    let name = word.split(':').next().unwrap_or_default();
    name.starts_with("internal_")
        || details::lookup(name).is_some_and(|entry| {
            code.map_or(!entry.run.is_empty(), |code| entry.run.contains(&code))
        })
}

fn _word_of(code: &str, label: &str) -> String {
    let (head, params) = label.split_at(label.find(':').unwrap_or(label.len()));
    if head.starts_with(|c: char| c.is_ascii_lowercase()) {
        return label.to_owned();
    }
    if let Some(number) = head.strip_prefix("SQLITE_ERRORCODE_") {
        return format!("engine_call_failed:{number}");
    }
    let word = (_PUBLIC_WORDS_BY_CODE.iter())
        .find(|(key, of, _)| *key == head && *of == code)
        .map(|(_, _, word)| *word)
        .or_else(|| lookup(_PUBLIC_WORDS, head));
    match word {
        Some(word) => format!("{word}{params}"),
        None => format!("{}{params}", _internal(head)),
    }
}

/// `internal_<label>` in lower case, without the prefix that names a target, a route or a layer
/// and with the scheme's words for the tokens it forbids.
fn _internal(label: &str) -> String {
    const PREFIXES: &[&str] = &[
        "PUBLIC_",
        "POSTGRES_ADBC_",
        "POSTGRES_",
        "MYSQL_",
        "DUCKDB_ARROW_",
        "DUCKDB_",
        "SQLITE_",
        "EXECUTION_",
    ];
    let label = (PREFIXES.iter())
        .find_map(|prefix| label.strip_prefix(prefix))
        .unwrap_or(label);
    let mut word = "internal".to_owned();
    for token in label.split('_').filter(|token| !token.is_empty()) {
        word.push('_');
        match token {
            "R2" => word.push_str("recovery"),
            "REALIZATION" => word.push_str("lowering"),
            "UNSUPPORTED" => word.push_str("not_admitted"),
            _ => word.push_str(&token.to_ascii_lowercase()),
        }
    }
    word
}

/// A caught Python exception, as the classifiers read it. Every field is what the interpreter
/// reports for the exception object; the classifiers never read its message except where
/// `_errors.py` does (`str(error)` of a `JobStoreError`, the args of a DuckDB or SQLite error).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raised {
    /// `type(error).__module__`.
    pub module: String,
    /// `type(error).__name__`.
    pub name: String,
    /// `error.args` when it is a `tuple`: an item is `Some(text)` when its type is `str`.
    pub args: Option<Vec<Option<String>>>,
    /// `error.sqlstate` when its type is `str`.
    pub sqlstate: Option<String>,
    /// `error.sqlite_errorcode` when its type is `int`.
    pub sqlite_errorcode: Option<i64>,
    /// `str(error)`.
    pub text: String,
    /// `isinstance(error, ImportError)`.
    pub import_error: bool,
}

impl Raised {
    /// `class(word)` of a class `(module, name)`, such as a private owner's refusal.
    #[must_use]
    pub fn new(class: (&str, &str), word: &str) -> Self {
        Self {
            module: class.0.to_owned(),
            name: class.1.to_owned(),
            args: Some(vec![Some(word.to_owned())]),
            sqlstate: None,
            sqlite_errorcode: None,
            text: word.to_owned(),
            import_error: false,
        }
    }

    fn is(&self, class: (&str, &str)) -> bool {
        self.module == class.0 && self.name == class.1
    }

    fn is_in(&self, classes: &[(&str, &str)]) -> bool {
        classes.iter().any(|class| self.is(*class))
    }
}

impl From<&pietto_plan::_project::project_sql_plan::Raised> for Raised {
    /// What a compiler or execution owner raises: a private owner refusal by its class name (the
    /// owners raise no builtin of the same name), PyArrow's `ArrowInvalid`, anything else a
    /// builtin.
    fn from(error: &pietto_plan::_project::project_sql_plan::Raised) -> Self {
        let module = (_OWNER_ERRORS
            .iter()
            .chain([&("pyarrow.lib", "ArrowInvalid")]))
        .find(|(_, name)| *name == error.class)
        .map_or("builtins", |(module, _)| module);
        let mut raised = Self::new((module, error.class), &error.message);
        // shortcut: the builtin ImportError classes only (a driver's own ImportError subclass is
        // propagated by `pinned_modules` under its class name). Upgrade if a cell raises one.
        raised.import_error = matches!(error.class, "ImportError" | "ModuleNotFoundError");
        raised
    }
}

impl From<pietto_results::_project::project_result_contract::Raise> for Box<Raised> {
    /// What a result owner raises: `ResultError`, `ScalarMeaningError`, PyArrow's `ArrowInvalid`,
    /// or a builtin.
    fn from(error: pietto_results::_project::project_result_contract::Raise) -> Self {
        use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
        use pietto_results::_project::project_result_contract::Raise;
        let plan = match error {
            Raise::Result(error) => PlanRaised::new("ResultError", &error.category),
            Raise::Meaning(error) => PlanRaised::new("ScalarMeaningError", &error.category),
            Raise::Other(error) => error,
        };
        Box::new(Raised::from(&plan))
    }
}

impl From<pietto_jobs::_project::project_job_workspace::JobError> for Box<Raised> {
    fn from(error: pietto_jobs::_project::project_job_workspace::JobError) -> Self {
        Box::new(Raised::from(&error))
    }
}

impl From<&pietto_jobs::_project::project_job_workspace::JobError> for Raised {
    /// The Python exception a job store call raises.
    fn from(error: &pietto_jobs::_project::project_job_workspace::JobError) -> Self {
        use pietto_jobs::_project::project_job_workspace::JobError;
        match error {
            JobError::Store(error) => Self::new(
                ("pietto._project.project_job_workspace", "JobStoreError"),
                &error.0,
            ),
            JobError::Compiled(error) => Self::new(
                ("pietto._project.project_compiled_schema", "CompiledError"),
                &error.0,
            ),
            JobError::Py(error) => Self::new(("builtins", error.kind.name()), &error.message),
            JobError::Raised(error) => Self::from(error),
            JobError::Os(error) => {
                let mut raised = Self::new(("builtins", os_error_class(error)), &error.to_string());
                // shortcut: `str(e)` has no file name and `args` no errno item; only the class is
                // read today (upgrade when a classifier reads either).
                raised.args = Some(vec![Some(error.to_string())]);
                raised
            }
            JobError::Sqlite(error) => {
                let (class, code) = sqlite_error_class(error);
                let mut raised = Self::new(("sqlite3", class), &error.to_string());
                raised.sqlite_errorcode = code;
                if class == "MemoryError" {
                    raised.module = "builtins".to_owned();
                }
                raised
            }
        }
    }
}

/// The `OSError` subclass CPython raises for an error number.
#[cfg(unix)]
fn os_error_class(error: &std::io::Error) -> &'static str {
    use rustix::io::Errno;
    let Some(number) = error.raw_os_error() else {
        return "OSError";
    };
    match Errno::from_raw_os_error(number) {
        Errno::AGAIN | Errno::ALREADY | Errno::INPROGRESS => "BlockingIOError",
        Errno::CHILD => "ChildProcessError",
        Errno::PIPE | Errno::SHUTDOWN => "BrokenPipeError",
        Errno::CONNABORTED => "ConnectionAbortedError",
        Errno::CONNREFUSED => "ConnectionRefusedError",
        Errno::CONNRESET => "ConnectionResetError",
        Errno::EXIST => "FileExistsError",
        Errno::NOENT => "FileNotFoundError",
        Errno::ISDIR => "IsADirectoryError",
        Errno::NOTDIR => "NotADirectoryError",
        Errno::INTR => "InterruptedError",
        Errno::ACCESS | Errno::PERM => "PermissionError",
        Errno::SRCH => "ProcessLookupError",
        Errno::TIMEDOUT => "TimeoutError",
        _ => "OSError",
    }
}

/// The `OSError` subclass Windows CPython raises for `winerror_to_errno` of the error, with
/// the socket errnos (`ECONNREFUSED`, ...) at their `WSAE*` values.
#[cfg(windows)]
fn os_error_class(error: &std::io::Error) -> &'static str {
    use pyvalue::oserror::codes::windows as e;
    match pyvalue::oserror::errno(error) {
        Some(e::EAGAIN | e::EALREADY | e::EINPROGRESS | e::EWOULDBLOCK) => "BlockingIOError",
        Some(e::ECHILD) => "ChildProcessError",
        Some(e::EPIPE | e::ESHUTDOWN) => "BrokenPipeError",
        Some(e::ECONNABORTED) => "ConnectionAbortedError",
        Some(e::ECONNREFUSED) => "ConnectionRefusedError",
        Some(e::ECONNRESET) => "ConnectionResetError",
        Some(e::EEXIST) => "FileExistsError",
        Some(e::ENOENT) => "FileNotFoundError",
        Some(e::EISDIR) => "IsADirectoryError",
        Some(e::ENOTDIR) => "NotADirectoryError",
        Some(e::EINTR) => "InterruptedError",
        Some(e::EACCES | e::EPERM) => "PermissionError",
        Some(e::ESRCH) => "ProcessLookupError",
        Some(e::ETIMEDOUT) => "TimeoutError",
        _ => "OSError",
    }
}

/// The `sqlite3` exception class CPython's `_pysqlite_seterror` picks for a result code, and the
/// extended code (`sqlite_errorcode`).
fn sqlite_error_class(error: &rusqlite::Error) -> (&'static str, Option<i64>) {
    use rusqlite::ffi;
    let rusqlite::Error::SqliteFailure(failure, _) = error else {
        // shortcut: a rusqlite-side error has no SQLite result code; it reads as the base class.
        return ("DatabaseError", None);
    };
    let class = match failure.extended_code & 0xff {
        ffi::SQLITE_INTERNAL | ffi::SQLITE_NOTFOUND => "InternalError",
        ffi::SQLITE_NOMEM => "MemoryError",
        ffi::SQLITE_ERROR
        | ffi::SQLITE_PERM
        | ffi::SQLITE_ABORT
        | ffi::SQLITE_BUSY
        | ffi::SQLITE_LOCKED
        | ffi::SQLITE_READONLY
        | ffi::SQLITE_INTERRUPT
        | ffi::SQLITE_IOERR
        | ffi::SQLITE_FULL
        | ffi::SQLITE_CANTOPEN
        | ffi::SQLITE_PROTOCOL
        | ffi::SQLITE_EMPTY
        | ffi::SQLITE_SCHEMA => "OperationalError",
        ffi::SQLITE_CORRUPT => "DatabaseError",
        ffi::SQLITE_TOOBIG => "DataError",
        ffi::SQLITE_CONSTRAINT | ffi::SQLITE_MISMATCH => "IntegrityError",
        ffi::SQLITE_MISUSE | ffi::SQLITE_RANGE => "InterfaceError",
        _ => "DatabaseError",
    };
    (class, Some(i64::from(failure.extended_code)))
}

/// py: `execution/_errors.py:303`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Failure {
    pub code: String,
    pub category: String,
    pub detail: Option<String>,
    pub phase: Option<String>,
    pub sqlstate: Option<String>,
    pub cause: Option<String>,
    /// Verified identifiers only. Never interpolate them into the error text.
    pub duplicate_key: Option<std::sync::Arc<RelationKey>>,
}
impl Failure {
    /// The failure that a public call raises. A debug build stops at a word that its row in the
    /// registry does not hold with the code; a failure past the deadline keeps the word of its own
    /// cause under PIE-R3001.
    pub fn raised(self) -> Box<Self> {
        debug_assert!(
            self.code == "PIE-R3001"
                || (self.detail.as_deref()).is_none_or(|word| _registered(word, Some(&self.code))),
            "{self:?} is not registered with its code in pietto_diag::details"
        );
        Box::new(self)
    }

    /// py: line 316. `None` where Python raises `KeyError(code)`: a code that is not in `CODES`
    /// (only a caller-built `Failure` can hold one).
    pub fn __str__(&self) -> Option<String> {
        let explanation = code_entry(&self.code)?[1];
        let sqlite_build;
        let explanation = if self.code == "PIE-R2002"
            && self.detail.as_deref() == Some("engine_build_mismatch")
        {
            sqlite_build = sqlite_build_explanation();
            sqlite_build.as_str()
        } else {
            explanation
        };
        let context: Vec<String> = [
            ("detail", &self.detail),
            ("phase", &self.phase),
            ("sqlstate", &self.sqlstate),
            ("cause", &self.cause),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.as_ref().map(|value| format!("{name}={value}")))
        .collect();
        let text = format!("{} {}: {explanation}", self.code, self.category);
        Some(if context.is_empty() {
            text
        } else {
            format!("{text} ({})", context.join(", "))
        })
    }
}

/// PIE-R2002's explanation for `engine_build_mismatch`: the SQLite built into the wheel, which no driver
/// or PyArrow version changes.
fn sqlite_build_explanation() -> String {
    let build = pietto_sql::sql::sqlite::QUALIFIED_SQLITE_BUILD;
    let compiler = build
        .compile_options
        .iter()
        .find_map(|option| option.strip_prefix("COMPILER="))
        .unwrap_or("the measured compiler");
    format!(
        "the SQLite built into this Pietto wheel is not the measured build, SQLite {} compiled by {compiler} \
         for Linux x86-64, which a wheel of the release recipe carries; the driver and PyArrow are not involved",
        build.release
    )
}

fn code_entry(code: &str) -> Option<&'static [&'static str]> {
    CODES
        .iter()
        .find(|(key, _)| *key == code)
        .map(|(_, entry)| *entry)
}

/// py: `execution/_errors.py:331`. `code` is one of `CODES` (Python raises `KeyError` otherwise;
/// every caller passes a literal code). `detail` is an owner's label or a public word; the failure
/// carries the public word ([`project`]).
pub fn failure(
    code: &str,
    detail: Option<&str>,
    phase: Option<&str>,
    sqlstate: Option<&str>,
    cause: Option<&str>,
) -> Failure {
    let entry = code_entry(code).unwrap_or_else(|| panic!("KeyError: {code:?}"));
    Failure {
        code: code.to_owned(),
        category: entry[0].to_owned(),
        detail: detail.map(|label| project(code, label)),
        phase: phase.map(str::to_owned),
        sqlstate: sqlstate.map(str::to_owned),
        cause: cause.map(str::to_owned),
        duplicate_key: None,
    }
}

/// py: `execution/_errors.py:342`
#[derive(Debug, Clone)]
pub enum ExecutionError {
    RequestRejected(std::sync::Arc<crate::execution::_errors::RequestRejected>),
    AttemptFailed(std::sync::Arc<crate::execution::_errors::AttemptFailed>),
    HandleMisuse(std::sync::Arc<crate::execution::_errors::HandleMisuse>),
    ExecutionErrorBase(std::sync::Arc<ExecutionErrorBase>),
}
impl ExecutionError {
    /// py: line 346
    pub fn new(
        failure: Failure,
        attempt: Option<&str>,
        outcome: Option<&std::sync::Arc<crate::execution::_handle::Outcome>>,
    ) -> Self {
        Self::ExecutionErrorBase(std::sync::Arc::new(ExecutionErrorBase {
            failure: Box::new(failure),
            attempt: attempt.map(str::to_owned),
            outcome: outcome.cloned(),
        }))
    }
    /// `self.failure`.
    pub fn failure(&self) -> &Failure {
        match self {
            Self::RequestRejected(e) => &e.failure,
            Self::AttemptFailed(e) => &e.failure,
            Self::HandleMisuse(e) => &e.failure,
            Self::ExecutionErrorBase(e) => &e.failure,
        }
    }
    /// `str(self)`: `str(failure)`, fixed when the error was built.
    pub fn __str__(&self) -> Option<String> {
        self.failure().__str__()
    }
    /// py: line 359
    pub fn code(&self) -> String {
        self.failure().code.clone()
    }
    /// py: line 363
    pub fn category(&self) -> String {
        self.failure().category.clone()
    }
    /// py: line 367
    pub fn detail(&self) -> Option<String> {
        self.failure().detail.clone()
    }
}
/// The base class's own instances.
#[derive(Debug, Clone)]
pub struct ExecutionErrorBase {
    pub failure: Box<Failure>,
    pub attempt: Option<String>,
    pub outcome: Option<std::sync::Arc<crate::execution::_handle::Outcome>>,
}

/// py: `execution/_errors.py:371`
#[derive(Debug, Clone)]
pub struct RequestRejected {
    pub failure: Box<Failure>,
    pub attempt: Option<String>,
    pub outcome: Option<std::sync::Arc<crate::execution::_handle::Outcome>>,
}
impl RequestRejected {
    /// `RequestRejected(failure)`: refused before any attempt.
    pub fn new(failure: Failure) -> Self {
        Self {
            failure: failure.raised(),
            attempt: None,
            outcome: None,
        }
    }
}

/// py: `execution/_errors.py:379`
#[derive(Debug, Clone)]
pub struct AttemptFailed {
    pub failure: Box<Failure>,
    pub attempt: Option<String>,
    pub outcome: Option<std::sync::Arc<crate::execution::_handle::Outcome>>,
}

/// py: `execution/_errors.py:384`
#[derive(Debug, Clone)]
pub struct HandleMisuse {
    pub failure: Box<Failure>,
    pub attempt: Option<String>,
    pub outcome: Option<std::sync::Arc<crate::execution::_handle::Outcome>>,
}

/// py: `execution/_errors.py:389`
#[derive(Debug, Clone)]
pub struct CompileRejected {
    pub status: String,
    pub emission: Vec<u8>,
    /// `str(error)` and its one arg: the `--format text` report.
    pub text: String,
}
impl CompileRejected {
    /// py: line 396
    pub fn new(status: &str, emission: &[u8], text: &str) -> Self {
        Self {
            status: status.to_owned(),
            emission: emission.to_vec(),
            text: text.to_owned(),
        }
    }
}

/// py: `execution/_errors.py:402`
pub fn category_word(error: &Raised) -> Option<String> {
    match error.args.as_deref() {
        Some([Some(word)]) if error.is_in(_OWNER_ERRORS) && _word(word) => Some(word.clone()),
        _ => None,
    }
}

/// py: `execution/_errors.py:417`: `getattr(x, "sqlstate", None)` when it is a `str` (`state`)
/// and a well-formed SQLSTATE.
pub fn sqlstate(state: Option<&str>) -> Option<String> {
    state.filter(|state| _sqlstate(state)).map(str::to_owned)
}

/// py: `execution/_errors.py:422`
pub fn request_failure(error: &Raised, preparing: bool) -> Failure {
    let word = category_word(error);
    let code = match word.as_deref() {
        Some(word) if lookup(_REQUEST, word).is_some() => {
            lookup(_REQUEST, word).unwrap_or_default()
        }
        Some(word)
            if word.starts_with("BINDING_VALUE:") || word.starts_with("BINDING_PARAMETER:") =>
        {
            "PIE-R1006"
        }
        Some(_) if error.is_in(_QUERY_ERRORS) => "PIE-R1004",
        // Preparing walks the verified query again, from a deeper stack than its emission did:
        // a query that nests too deeply for that.
        _ if preparing && error.is(("builtins", "RecursionError")) => "PIE-R1004",
        _ => "PIE-R1999",
    };
    failure(code, word.as_deref(), None, None, Some(&error.name))
}

/// `str.isupper()`. shortcut: cased letters by general category only (Lu cased; Ll, Lt not upper),
/// without the Other_Uppercase/Other_Lowercase extras; the texts read here are ASCII category words.
fn isupper(text: &str) -> bool {
    let mut cased = false;
    for c in text.chars() {
        match pyvalue::unicode::category(u32::from(c)) {
            "Ll" | "Lt" => return false,
            "Lu" => cased = true,
            _ => {}
        }
    }
    cased
}

/// `str(error)` of a class named `JobStoreError`, else `""`.
fn store_text(error: &Raised) -> &str {
    if error.name == "JobStoreError" {
        &error.text
    } else {
        ""
    }
}

/// `word or (text if text.isupper() else None)`, or a public word that a job store raises.
fn word_or_text(word: Option<String>, text: &str) -> Option<String> {
    word.or_else(|| (isupper(text) || details::lookup(text).is_some()).then(|| text.to_owned()))
}

/// py: `execution/_errors.py:443`
pub fn workspace_failure(error: &Raised) -> Failure {
    let word = category_word(error);
    let text = store_text(error);
    let code = if text.starts_with("OPERATION_") {
        "PIE-R1010"
    } else {
        "PIE-R1009"
    };
    failure(
        code,
        word_or_text(word, text).as_deref(),
        None,
        None,
        Some(&error.name),
    )
}

/// py: `execution/_errors.py:453`
pub fn sink_failure(error: &Raised) -> Failure {
    let word = category_word(error);
    let text = store_text(error);
    let code = if matches!(
        text,
        "SINK_BUDGET"
            | "SINK_BUSY"
            | "SINK_CONTRACT"
            | "SINK_IDENTITY"
            | "SINK_NAMESPACE"
            | "SINK_RETENTION"
            | "SINK_SETTINGS"
            | "WORKSPACE_BUSY_BOUND"
    ) {
        "PIE-R1002"
    } else {
        "PIE-R1009"
    };
    failure(
        code,
        word_or_text(word, text).as_deref(),
        None,
        None,
        Some(&error.name),
    )
}

/// py: `execution/_errors.py:477`
pub fn bundle_failure(error: &Raised) -> Failure {
    let word = category_word(error);
    let code = match word.as_deref() {
        Some(word) if lookup(_BUNDLE, word).is_some() => lookup(_BUNDLE, word).unwrap_or_default(),
        Some(_) if error.is(COMPILED_ERROR) => "PIE-R1008",
        _ => "PIE-R1999",
    };
    failure(code, word.as_deref(), None, None, Some(&error.name))
}

/// The word of a failure that Pietto's SQLite SQL raises by name: `json_extract('{}', '<text>')`
/// fails with `bad JSON path: '<text>'`, where the text is `Pietto <Family> <failure>` before any
/// colon, as `Pietto Float overflow` for `float_overflow`.
fn _raised_word(text: &str) -> Option<String> {
    let name = text.strip_prefix("bad JSON path: 'Pietto ")?;
    let name = name.split([':', '\'']).next()?;
    let word = name.to_ascii_lowercase().replace(' ', "_");
    details::lookup(&word).map(|_| word)
}

/// py: `execution/_errors.py:489`
pub fn native_word(error: &Raised) -> Option<String> {
    let root = error.module.split('.').next().unwrap_or_default();
    // MySQL names a temporary table of its own by its file, `Table './tmp/#sql1_d_1fc3'`, and a
    // table that a query reads by its database, `Table 'app.orders'`.
    if root == "mysql"
        && let Some(missing) = error.text.strip_prefix("1146 (42S02): ")
        && ["/#sql", "\\#sql"]
            .iter()
            .any(|file| missing.contains(file))
    {
        return Some("temporary_table_memory_limit_exceeded".to_owned());
    }
    if error.is(("builtins", "OSError")) || matches!(root, "duckdb" | "_duckdb") {
        let args = error.args.as_deref()?;
        if args.iter().any(Option::is_none) {
            return None;
        }
        return _duckdb_guard(&error.name, args).map(str::to_owned);
    }
    let code = error.sqlite_errorcode.filter(|code| *code >= 0);
    let code = code.filter(|_| error.module == "sqlite3")?;
    if code == 1 && error.args.as_deref() == Some(&[Some("integer overflow".to_owned())]) {
        return Some("SQLITE_INTEGER_OVERFLOW".to_owned());
    }
    if let (1, Some([Some(text)])) = (code, error.args.as_deref())
        && let Some(word) = _raised_word(text)
    {
        return Some(word);
    }
    Some(format!("SQLITE_ERRORCODE_{code}"))
}

/// The detail word of a server's numeric error: the only kind of failure that can raise it, among
/// those that the evidence of the statement's requirements records, else `None`. PostgreSQL gives
/// one SQLSTATE and a translated message to several kinds, and `computing` says that a source of
/// the statement can raise them too. MySQL's error 1690 quotes what failed: one of Pietto's
/// guards, the first shared by an `Int` sum and an underflow, or a DOUBLE or DECIMAL value; any
/// other `Int` operation quotes itself. A Date outside its range fails by a guard on both servers,
/// and an `lpad` past the server's limit by another; PostgreSQL's error quotes its text.
pub fn numeric_word(
    error: &Raised,
    evidence: &[(&str, &str)],
    computing: bool,
) -> Option<&'static str> {
    use pietto_emit::_project::project_sql_emission_rows::{
        TARGET_CHECKED_BINARY64 as OVERFLOW, TARGET_CHECKED_BINARY64_DIVISION as DIVISION,
        TARGET_CHECKED_BINARY64_UNDERFLOW as UNDERFLOW, TARGET_CHECKED_DECIMAL as DECIMAL,
        TARGET_CHECKED_SIGNED64 as INT, TARGET_CHECKED_SIGNED64_DIVISION as INT_DIVISION,
        TARGET_CHECKED_TEXT_PACKET as PACKET,
    };
    use pietto_sql::sql::failures::{
        DATE_OUT_OF_RANGE, LPAD_RESULT_LIMIT, MYSQL_FLOAT_DIVISION_BY_ZERO, MYSQL_FLOAT_UNDERFLOW,
        MYSQL_INT_DIVISION_BY_ZERO, MYSQL_LPAD_RESULT_LIMIT, mysql_date_raised, mysql_raised,
    };
    let mysql = error.module == "mysql.connector.errors";
    let kinds: &[&str] = if mysql {
        let failed = error.text.strip_prefix("1690 (22003): ")?;
        if mysql_date_raised(failed) {
            return Some("date_out_of_range");
        } else if failed == mysql_raised(MYSQL_INT_DIVISION_BY_ZERO) {
            &[INT_DIVISION]
        } else if failed == mysql_raised(MYSQL_FLOAT_DIVISION_BY_ZERO) {
            &[DIVISION]
        } else if failed == mysql_raised(MYSQL_LPAD_RESULT_LIMIT) {
            &[PACKET]
        } else if failed.starts_with("DECIMAL value is out of range in '") {
            &[DECIMAL]
        } else if failed == mysql_raised(MYSQL_FLOAT_UNDERFLOW) {
            &[INT, UNDERFLOW]
        } else if failed.starts_with("DOUBLE value is out of range in '") {
            &[OVERFLOW]
        } else {
            return None;
        }
    } else {
        match error.sqlstate.as_deref() {
            Some("22007") if error.text.contains(DATE_OUT_OF_RANGE) => {
                return Some("date_out_of_range");
            }
            Some("22P02") if error.text.contains(LPAD_RESULT_LIMIT) => {
                return Some("lpad_result_limit_exceeded");
            }
            _ if computing => return None,
            Some("22003") => &[INT, INT_DIVISION, DECIMAL, OVERFLOW, UNDERFLOW],
            Some("22012") => &[INT_DIVISION, DIVISION],
            _ => return None,
        }
    };
    let mut raising = (evidence.iter())
        .filter(|(operation, kind)| {
            !(mysql && *kind == INT && matches!(*operation, "arithmetic" | "scalar_call"))
        })
        .map(|(_, kind)| *kind)
        .filter(|kind| kinds.contains(kind));
    let kind = raising.next()?;
    if raising.any(|other| other != kind) {
        return None;
    }
    match kind {
        OVERFLOW => Some("float_overflow"),
        UNDERFLOW => Some("float_underflow"),
        DIVISION => Some("float_division_by_zero"),
        // The kind that shares 22003 with an `Int` overflow is the smallest `Int` by -1.
        INT_DIVISION if !kinds.contains(&INT) => Some("int_division_by_zero"),
        PACKET => Some("lpad_result_limit_exceeded"),
        DECIMAL => Some("decimal_overflow"),
        _ => None,
    }
}

/// py: `execution/_errors.py:511`. `bound`: the owner's own statement bound ended the failing
/// statement (a `mysql_rows` key scan's error 3024), which is PIE-R3002 as PostgreSQL's 57014 is.
pub fn attempt_failure(
    error: &Raised,
    phase: Option<&str>,
    deadline: bool,
    connected: bool,
    driver: bool,
    bound: bool,
) -> Failure {
    let word = category_word(error);
    let state = sqlstate(error.sqlstate.as_deref());
    let code = match word.as_deref() {
        Some("EXECUTION_REUSE") => "PIE-R4001",
        _ if deadline => "PIE-R3001",
        Some(word) => lookup(_ATTEMPT, word)
            .or_else(|| {
                _ATTEMPT_PREFIXES
                    .iter()
                    .find(|pair| word.starts_with(pair[0]))
                    .map(|pair| pair[1])
            })
            .unwrap_or(if error.is(RESULT_ERROR) {
                "PIE-R3005"
            } else if error.is(SOURCE_ADMISSION_ERROR) || error.is(VIEW_SOURCE_ERROR) {
                "PIE-R2007"
            } else {
                "PIE-R3999"
            }),
        None if error.import_error => "PIE-R2002",
        None if !connected => {
            if driver {
                "PIE-R2004"
            } else {
                "PIE-R3999"
            }
        }
        None if bound || state.as_deref() == Some("57014") => "PIE-R3002",
        None => "PIE-R3003",
    };
    let detail = word.or_else(|| native_word(error));
    failure(
        code,
        detail.as_deref(),
        phase,
        state.as_deref(),
        Some(&error.name),
    )
}

/// py: `execution/_errors.py:550`: a failure the owner recorded (`record.phase`,
/// `record.sqlstate` when it is a `str`, `record.kind`) without raising it through the public layer.
pub fn record_failure(
    phase: Option<&str>,
    record_sqlstate: Option<&str>,
    kind: Option<&str>,
    code: &str,
) -> Failure {
    failure(
        code,
        None,
        phase,
        sqlstate(record_sqlstate).as_deref(),
        kind,
    )
}

/// py: `execution/_errors.py:557`
pub fn batch_failure(error: &Raised) -> Failure {
    let word = category_word(error);
    let code = if word.as_deref() == Some("INTEROP_CLOSED") {
        "PIE-R4002"
    } else {
        "PIE-R4003"
    };
    failure(code, word.as_deref(), None, None, Some(&error.name))
}

/// py: `execution/_errors.py:563`
pub fn schema_failure(error: &Raised) -> Failure {
    failure(
        "PIE-R4004",
        category_word(error).as_deref(),
        None,
        None,
        Some(&error.name),
    )
}
