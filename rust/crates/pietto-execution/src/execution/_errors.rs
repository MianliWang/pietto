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
use pietto_exec::_project::project_execution_mysql_native::own_temporary_table;
use pietto_exec::_project::project_premise_verification::{FailedPremise, PremiseSubject};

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
            "the installed Pietto code is not the code the query was compiled or accepted for, or its identity cannot be established",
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
            "the saved-result workspace is absent, invalid, unqualified or not v7 or v8, or the system did not open, read or write a file of the workspace or of the reference sink, as without permission or with too many open files, or did not start a thread",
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
            "the importable driver or PyArrow is not the route's pinned distribution, version and selected binary implementation, or is a copy from another location; or the driver or PyArrow cannot be loaded; or this process loaded another PyArrow or ADBC driver before the pinned one was installed: restart it",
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
            "the server canceled a statement at the 10 second statement limit, or another session canceled it",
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
            "the result schema cannot be exported: PyArrow is missing, is not the pinned distribution or cannot be loaded, or this process loaded another PyArrow before the pinned one was installed and must be restarted, or the schema cannot be built; the attempt is unchanged",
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
    ("EXECUTION_TIME_ZONE", "PIE-R2006"),
    ("EXECUTION_CONNECTION", "PIE-R2006"),
    ("POSTGRES_SOURCE_NATIVE_CONTEXT", "PIE-R2006"),
    ("DUCKDB_SESSION_CONTEXT", "PIE-R2006"),
    ("SQLITE_SESSION_CONTEXT", "PIE-R2006"),
    ("SQLITE_FILE_ENCODING", "PIE-R2007"),
    ("POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE", "PIE-R2007"),
    ("MYSQL_SOURCE_COLLATION_MISMATCH", "PIE-R2007"),
    ("GUARD_SOURCE_COLLATION", "PIE-R2007"),
    ("MYSQL_SOURCE_COLUMN_MISSING", "PIE-R2007"),
    ("MYSQL_SOURCE_COLUMN_TYPE", "PIE-R2007"),
    ("MYSQL_SOURCE_ENUM_LABELS", "PIE-R2007"),
    ("MYSQL_SOURCE_RELATION_MISSING", "PIE-R2007"),
    ("MYSQL_SOURCE_NULL_UNPROVEN", "PIE-R2007"),
    ("MYSQL_SOURCE_NULL_FOUND", "PIE-R2007"),
    ("MYSQL_SOURCE_KEY_UNPROVEN", "PIE-R2007"),
    ("MYSQL_SOURCE_UNIQUE", "PIE-R2007"),
    ("MYSQL_SOURCE_VIEW_CALL", "PIE-R2007"),
    ("MYSQL_SOURCE_VIEW_COMPUTED_COLUMN", "PIE-R2007"),
    ("MYSQL_SOURCE_VIEW_EXPRESSION", "PIE-R2007"),
    ("MYSQL_SOURCE_VIEW_READ_TWICE", "PIE-R2007"),
    ("DUCKDB_SOURCE_NULL", "PIE-R2007"),
    ("DUCKDB_SOURCE_UNIQUE", "PIE-R2007"),
    ("DUCKDB_SOURCE_VALUES", "PIE-R2007"),
    ("MYSQL_SCAN_WARNING", "PIE-R3003"),
    ("MYSQL_SESSION_MISSING", "PIE-R3003"),
    ("POSTGRES_SOURCE_VIEW_NOT_POPULATED", "PIE-R3003"),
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
    // What PostgreSQL's recovery refuses when it prepares the query, MySQL's refuses at its page.
    ("REFINEMENT_COMPARISON_DOMAIN", "PIE-R1004"),
    ("REFINEMENT_EXPRESSION_BLOCK_READ", "PIE-R1004"),
    ("REFINEMENT_LATERAL_JOIN", "PIE-R1004"),
    ("REFINEMENT_NATIVE_SQL", "PIE-R1004"),
    ("REFINEMENT_WINDOW_FUNCTION", "PIE-R1004"),
    ("REFINEMENT_BATCH_LIMIT", "PIE-R3004"),
    ("REFINEMENT_RESOURCE_LIMIT", "PIE-R3004"),
    ("SQLITE_FILE_LIMIT", "PIE-R3004"),
    ("SQLITE_SOURCE_LIMIT", "PIE-R3004"),
    ("SQLITE_SOURCE_VIEW_BYTES", "PIE-R3004"),
    ("REFINEMENT_CARRIER", "PIE-R3005"),
    ("REFINEMENT_COORDINATE_DOMAIN", "PIE-R3005"),
    ("REFINEMENT_METADATA", "PIE-R3005"),
    ("REFINEMENT_NULL_COORDINATE", "PIE-R3005"),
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
        "REFINEMENT_RESOURCE_LIMIT",
        "PIE-R3004",
        "resource_limit_exceeded",
    ),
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
    ("CONTINUATION_PREDECESSOR", "checkpoint_mismatch"),
    ("COMPILED_CODE_ORIGIN", "code_origin_unproven"),
    ("COMPILED_COMPATIBILITY", "code_identity_mismatch"),
    ("COMPILED_EXECUTION_ROUTE", "query_route_mismatch"),
    ("COMPILED_FRESH_PROFILE_REQUIRED", "fresh_profile_missing"),
    ("DUCKDB_ARROW_CAPTURE_COPY", "capture_copy_failed"),
    ("DUCKDB_ARROW_CAPTURE_LIMIT", "capture_limit_exceeded"),
    ("DUCKDB_ARROW_COLUMN_MISSING", "source_column_missing"),
    ("DUCKDB_ARROW_COLUMN_TYPE", "source_column_type_mismatch"),
    ("DUCKDB_ARROW_NULL", "source_null_found"),
    ("DUCKDB_ARROW_RELATION_MISSING", "source_relation_missing"),
    ("DUCKDB_ARROW_SCHEMA", "source_schema_mismatch"),
    ("DUCKDB_ARROW_VALUES", "source_value_out_of_range"),
    ("DUCKDB_DRIVER_PROFILE", "driver_profile_mismatch"),
    ("DUCKDB_RESULT_CHECK", "result_value_mismatch"),
    ("DUCKDB_SESSION_CONTEXT", "session_setting_mismatch"),
    ("DUCKDB_SOURCE_NULL", "source_null_found"),
    ("DUCKDB_SOURCE_UNIQUE", "source_key_duplicate"),
    ("DUCKDB_SOURCE_VALUES", "source_value_out_of_range"),
    ("EXECUTION_ACCESS", "access_not_admitted"),
    ("EXECUTION_ACCESS_PROFILE", "access_profile_not_admitted"),
    (
        "EXECUTION_AMBIENT_CONNECTION_PROFILE",
        "ambient_connection_profile_conflict",
    ),
    ("EXECUTION_ARTIFACT", "query_artifact_mismatch"),
    ("EXECUTION_CONNECTION", "session_connection_mismatch"),
    ("EXECUTION_CONTEXT", "session_context_mismatch"),
    ("EXECUTION_TIME_ZONE", "time_zone_missing"),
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
    (
        "EXTRACTION_QUALIFICATION_CHANGED",
        "recovery_source_mismatch",
    ),
    ("EXTRACTION_UNKNOWN", "saved_page_missing"),
    ("GENERATION_ATTEMPT_LIMIT", "saved_attempt_limit_exceeded"),
    ("GENERATION_CHUNK_LIMIT", "saved_batch_limit_exceeded"),
    ("GUARD_RESOURCE_LIMIT", "guard_resource_limit_exceeded"),
    ("GUARD_SOURCE_COLLATION", "source_collation_mismatch"),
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
    ("MYSQL_SESSION_MISSING", "session_missing"),
    ("MYSQL_SCAN_WARNING", "statement_warning_found"),
    ("MYSQL_SERVER_VERSION", "server_version_mismatch"),
    ("MYSQL_SESSION_ACCOUNT", "session_account_mismatch"),
    ("MYSQL_SOURCE_ENGINE", "source_engine_not_admitted"),
    ("MYSQL_SOURCE_METADATA_REQUIRED", "source_catalog_missing"),
    (
        "MYSQL_SOURCE_READ_TIME_GENERATED",
        "source_generated_column_not_admitted",
    ),
    (
        "MYSQL_SOURCE_COLLATION_MISMATCH",
        "source_collation_mismatch",
    ),
    ("MYSQL_SOURCE_COLUMN_MISSING", "source_column_missing"),
    ("MYSQL_SOURCE_COLUMN_TYPE", "source_column_type_mismatch"),
    ("MYSQL_SOURCE_ENUM_LABELS", "source_enum_labels_mismatch"),
    ("MYSQL_SOURCE_KEY_UNPROVEN", "source_key_unproven"),
    ("MYSQL_SOURCE_NULL_FOUND", "source_null_found"),
    ("MYSQL_SOURCE_NULL_UNPROVEN", "source_null_unproven"),
    ("MYSQL_SOURCE_RELATION_MISSING", "source_relation_missing"),
    ("MYSQL_SOURCE_UNIQUE", "source_key_duplicate"),
    ("MYSQL_TABLE_FUNCTION_ROUTE", "table_function_not_admitted"),
    ("MYSQL_SOURCE_VIEW_CALL", "view_call_not_admitted"),
    (
        "MYSQL_SOURCE_VIEW_COMPUTED_COLUMN",
        "view_computed_column_not_admitted",
    ),
    (
        "MYSQL_SOURCE_VIEW_EXPRESSION",
        "view_expression_not_admitted",
    ),
    (
        "MYSQL_SOURCE_VIEW_READ_TWICE",
        "view_read_twice_not_admitted",
    ),
    (
        "MYSQL_VIEW_COMMENT_OR_CONTROL",
        "view_expression_not_admitted",
    ),
    (
        "MYSQL_VIEW_COMPUTED_COLUMN",
        "view_computed_column_not_admitted",
    ),
    ("MYSQL_VIEW_DERIVED_ALIAS", "view_expression_not_admitted"),
    ("MYSQL_VIEW_IDENTIFIER", "view_expression_not_admitted"),
    ("MYSQL_VIEW_NUMERIC_TOKEN", "view_expression_not_admitted"),
    ("MYSQL_VIEW_QUALIFICATION", "view_expression_not_admitted"),
    ("MYSQL_VIEW_SYNTAX", "view_expression_not_admitted"),
    ("MYSQL_VIEW_TOKEN", "view_expression_not_admitted"),
    ("MYSQL_VIEW_TRAILING_SYNTAX", "view_expression_not_admitted"),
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
        "POSTGRES_SOURCE_COLLATION_MISMATCH",
        "source_collation_mismatch",
    ),
    (
        "POSTGRES_SOURCE_COLLATION_NOT_QUALIFIED",
        "source_collation_not_admitted",
    ),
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
        "POSTGRES_SOURCE_POLICY_CALL_NOT_QUALIFIED",
        "policy_call_not_admitted",
    ),
    (
        "POSTGRES_SOURCE_POLICY_NODE_NOT_QUALIFIED",
        "policy_expression_not_admitted",
    ),
    (
        "POSTGRES_SOURCE_RLS_NOT_QUALIFIED",
        "source_row_security_not_admitted",
    ),
    (
        "POSTGRES_SOURCE_RLS_NO_POLICY",
        "source_row_security_policy_missing",
    ),
    (
        "POSTGRES_SOURCE_RLS_ROLE",
        "source_row_security_role_mismatch",
    ),
    (
        "POSTGRES_SOURCE_TYPE_IO_NOT_QUALIFIED",
        "source_type_io_not_admitted",
    ),
    (
        "POSTGRES_SOURCE_TYPE_NOT_QUALIFIED",
        "source_type_not_admitted",
    ),
    ("POSTGRES_SOURCE_COLUMN_MISSING", "source_column_missing"),
    ("POSTGRES_SOURCE_COLUMN_TYPE", "source_column_type_mismatch"),
    ("POSTGRES_SOURCE_ENUM_LABELS", "source_enum_labels_mismatch"),
    ("POSTGRES_SOURCE_KEY_UNPROVEN", "source_key_unproven"),
    ("POSTGRES_SOURCE_NULL_FOUND", "source_null_found"),
    ("POSTGRES_SOURCE_NULL_UNPROVEN", "source_null_unproven"),
    (
        "POSTGRES_SOURCE_RELATION_CHANGED",
        "source_relation_conflict",
    ),
    (
        "POSTGRES_SOURCE_RELATION_MISSING",
        "source_relation_missing",
    ),
    ("POSTGRES_SOURCE_UNIQUE", "source_key_duplicate"),
    (
        "POSTGRES_SOURCE_VIEW_NOT_POPULATED",
        "source_view_rows_missing",
    ),
    (
        "POSTGRES_SOURCE_VIEW_READ_TWICE",
        "view_read_twice_not_admitted",
    ),
    ("POSTGRES_TRANSACTION_CHANGED", "transaction_mismatch"),
    (
        "POSTGRES_TRANSACTION_NOT_ESTABLISHED",
        "transaction_missing",
    ),
    ("POSTGRES_TRANSACTION_STATUS", "transaction_status_mismatch"),
    ("PREMISE_VERIFY", "premise_verify_not_admitted"),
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
    ("PUBLIC_R2_MEASURE_PLAN", "measure_plan_not_admitted"),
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
    ("RECONCILIATION_EXTENT", "recovery_source_mismatch"),
    ("RECONCILIATION_MISMATCH", "recovery_source_mismatch"),
    ("RECONCILIATION_PREMATURE_END", "recovery_source_mismatch"),
    ("REFERENCE_SINK_BUDGET", "sink_budget_mismatch"),
    ("REFERENCE_SINK_BUSY", "busy_seconds_type_mismatch"),
    ("REFERENCE_SINK_EPOCH", "sink_epoch_mismatch"),
    ("REFERENCE_SINK_IDENTITY", "sink_identity_mismatch"),
    ("REFERENCE_SINK_NAMESPACE", "sink_namespace_mismatch"),
    ("REFERENCE_SINK_RETENTION", "sink_retention_mismatch"),
    ("REFERENCE_SINK_ROOT", "sink_root_mismatch"),
    ("REFINEMENT_BATCH_LIMIT", "batch_limit_exceeded"),
    (
        "REFINEMENT_COMPARISON_DOMAIN",
        "refinement_comparison_not_admitted",
    ),
    ("REFINEMENT_COORDINATE_DOMAIN", "result_value_out_of_range"),
    (
        "REFINEMENT_EXPRESSION_BLOCK_READ",
        "refinement_relation_read_not_admitted",
    ),
    (
        "REFINEMENT_LATERAL_JOIN",
        "refinement_lateral_join_not_admitted",
    ),
    ("REFINEMENT_METADATA", "result_metadata_mismatch"),
    ("REFINEMENT_NATIVE_SQL", "refinement_sql_not_admitted"),
    ("REFINEMENT_NULL_COORDINATE", "result_null_found"),
    (
        "REFINEMENT_RESOURCE_LIMIT",
        "refinement_resource_limit_exceeded",
    ),
    ("REFINEMENT_WINDOW_FUNCTION", "refinement_sql_not_admitted"),
    ("RUNTIME_ALLOWANCE", "saved_size_limit_exceeded"),
    ("SINK_BUDGET", "sink_budget_limit_exceeded"),
    ("SINK_BUDGET_BOUND", "sink_budget_out_of_range"),
    ("SINK_BUSY", "sink_in_use_conflict"),
    ("SINK_CONTRACT", "sink_contract_mismatch"),
    ("SINK_IDENTITY", "sink_identity_mismatch"),
    ("SINK_IN_PROCESS", "sink_open_conflict"),
    ("SINK_SETTINGS", "sink_settings_mismatch"),
    ("SINK_SPACE", "local_disk_limit_exceeded"),
    ("SOURCE_COLLATION", "source_collation_mismatch"),
    ("SQLITE_BUILD", "engine_build_mismatch"),
    ("SQLITE_FILE_ENCODING", "file_encoding_mismatch"),
    ("SQLITE_FILE_IN_PROCESS", "file_open_conflict"),
    ("SQLITE_FILE_LIMIT", "file_size_limit_exceeded"),
    ("SQLITE_FILE_TYPE", "file_type_mismatch"),
    ("SQLITE_INTEGER_OVERFLOW", "int_overflow"),
    ("SQLITE_RESULT_CHECK", "result_value_mismatch"),
    ("SQLITE_SESSION_CONTEXT", "session_setting_mismatch"),
    ("SQLITE_SOURCE_COLUMN_MISSING", "source_column_missing"),
    ("SQLITE_SOURCE_COLUMN_TYPE", "source_column_type_mismatch"),
    ("SQLITE_SOURCE_COLUMNS", "source_columns_mismatch"),
    ("SQLITE_SOURCE_INTEGRITY", "source_integrity_failed"),
    ("SQLITE_SOURCE_LIMIT", "source_row_limit_exceeded"),
    ("SQLITE_SOURCE_NULL", "source_null_found"),
    ("SQLITE_SOURCE_OBJECT", "source_object_mismatch"),
    ("SQLITE_SOURCE_RELATION_MISSING", "source_relation_missing"),
    ("SQLITE_SOURCE_UNIQUE", "source_key_duplicate"),
    ("SQLITE_SOURCE_VALUES", "source_value_out_of_range"),
    ("SQLITE_SOURCE_VIEW_BYTES", "view_resource_limit_exceeded"),
    ("SQLITE_SOURCE_VIEW_CALL", "view_call_not_admitted"),
    (
        "SQLITE_SOURCE_VIEW_EXPRESSION",
        "view_expression_not_admitted",
    ),
    ("STORE_FULL", "local_disk_limit_exceeded"),
    ("STORE_LIMIT", "workspace_record_limit_exceeded"),
    ("VALUE_DOMAIN", "result_value_out_of_range"),
    ("WORKSPACE_BUDGET", "workspace_budget_limit_exceeded"),
    ("WORKSPACE_BUDGET_BOUND", "workspace_budget_out_of_range"),
    ("WORKSPACE_BUSY_BOUND", "busy_seconds_out_of_range"),
    ("WORKSPACE_IN_PROCESS", "workspace_open_conflict"),
    ("WORKSPACE_PROFILE_PLATFORM", "workspace_platform_mismatch"),
    ("WORKSPACE_PROFILE_SQLITE", "workspace_engine_mismatch"),
    ("WORKSPACE_SPACE", "local_disk_limit_exceeded"),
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

/// `_DUCKDB_GUARDS` (py 204): the detail word of a checked DuckDB operation's error, of
/// DuckDB's own error for a `Decimal` past its type or of an exceeded `memory_limit`, keyed by its
/// exception class name and `args`.
fn _duckdb_guard(name: &str, args: &[Option<String>]) -> Option<&'static str> {
    use pietto_emit::_project::project_duckdb_sql::{
        DECIMAL_OVERFLOW, FLOAT_OVERFLOW, FLOAT_QUOTIENT_UNDERFLOW, FLOAT_UNDERFLOW,
        FLOAT_ZERO_DIVISOR,
    };
    use pietto_sql::sql::failures::{
        DATE_OUT_OF_RANGE, DUCKDB_DECIMAL_DIVISION_BY_ZERO, DURATION_DIVISION_BY_ZERO,
        DURATION_OVERFLOW, INSTANT_OUT_OF_RANGE, LOCAL_TIME_DUPLICATE, LOCAL_TIME_MISSING,
        TIMESTAMP_OUT_OF_RANGE,
    };
    let [Some(text)] = args else { return None };
    if name == "OutOfMemoryException" {
        return Some("memory_limit_exceeded");
    }
    // A sum of Decimals runs in HUGEINT and then has to fit in DECIMAL(38), and a quotient is
    // computed in the 128 bits that hold a DECIMAL.
    let out_of_range = |text: &str| {
        text == "Overflow in repeated aggregate state combine"
            || text.starts_with("Overflow in ")
                && (text.contains(" of DECIMAL(") || text.contains(" of INT128 ("))
            || text.starts_with("Overflow in SUM of DECIMAL: ")
            || text.starts_with("Overflow in HUGEINT ")
    };
    let conversion = |text: &str| {
        text.starts_with("Casting value \"")
            && text.contains(" to type DECIMAL(")
            && text.contains(") failed: value is out of range!")
            || text.starts_with("Could not cast value ") && text.contains(" to DECIMAL(")
            || text.ends_with(" is out of range for type INT128")
    };
    if name == "OutOfRangeException"
        && text
            .strip_prefix("Out of Range Error: ")
            .is_some_and(out_of_range)
        || name == "ConversionException"
            && text
                .strip_prefix("Conversion Error: ")
                .is_some_and(conversion)
    {
        return Some("decimal_overflow");
    }
    if name != "InvalidInputException" {
        return None;
    }
    let text = text.strip_prefix("Invalid Input Error: ")?;
    if text == DECIMAL_OVERFLOW {
        Some("decimal_overflow")
    } else if text == FLOAT_OVERFLOW {
        Some("float_overflow")
    } else if text == FLOAT_UNDERFLOW || text == FLOAT_QUOTIENT_UNDERFLOW {
        Some("float_underflow")
    } else if text == FLOAT_ZERO_DIVISOR {
        Some("float_division_by_zero")
    } else if text == DUCKDB_DECIMAL_DIVISION_BY_ZERO {
        Some("decimal_division_by_zero")
    } else if text == DATE_OUT_OF_RANGE {
        Some("date_out_of_range")
    } else if text == TIMESTAMP_OUT_OF_RANGE {
        Some("timestamp_out_of_range")
    } else if text == INSTANT_OUT_OF_RANGE {
        Some("instant_out_of_range")
    } else if text == DURATION_OVERFLOW {
        Some("duration_overflow")
    } else if text == DURATION_DIVISION_BY_ZERO {
        Some("duration_division_by_zero")
    } else if text == LOCAL_TIME_MISSING {
        Some("local_time_missing")
    } else if text == LOCAL_TIME_DUPLICATE {
        Some("local_time_duplicate")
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

/// Whether a failure with `code` can have `word`: a failure past the deadline keeps the word of
/// its own cause.
pub(crate) fn registered(word: &str, code: &str) -> bool {
    _registered(word, Some(code).filter(|code| *code != "PIE-R3001"))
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
    /// The label of the result column whose value was refused.
    pub column: Option<String>,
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
            column: None,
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
        // A binding's label, or that of a bound of a collection, can have a sentence behind it,
        // which explains the refusal.
        if let Some((label, text)) = error.message.split_once(": ")
            && (error.class == "BindingError" || label == "COLLECTION_RESOURCE_LIMIT")
        {
            raised.args = Some(vec![Some(label.to_owned()), Some(text.to_owned())]);
        }
        // shortcut: the builtin ImportError classes only (a driver's own ImportError subclass is
        // propagated by `pinned_modules` under its class name). Upgrade if a cell raises one.
        raised.import_error = matches!(error.class, "ImportError" | "ModuleNotFoundError");
        raised.column.clone_from(&error.column);
        raised
    }
}

impl From<pietto_results::_project::project_result_contract::Raise> for Box<Raised> {
    /// What a result owner raises: `ResultError`, `ScalarMeaningError`, PyArrow's `ArrowInvalid`,
    /// or a builtin.
    fn from(error: pietto_results::_project::project_result_contract::Raise) -> Self {
        Box::new(Raised::from(
            &pietto_exec::_project::project_execution::results_raised(error),
        ))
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
            JobError::Driver {
                module,
                sqlstate,
                error,
            } => {
                let mut raised = Self::new((module, error.class), &error.message);
                raised.sqlstate = sqlstate.clone();
                raised
            }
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
    /// The relation and column at fault, by names of the query and its schema; never a value.
    pub premise: Option<std::sync::Arc<FailedPremise>>,
    /// Of a PIE-R3005 that a value of one result column caused, the column's label, and of a
    /// `time_zone_missing` that a route found before the statement, the time zone.
    pub column: Option<String>,
    /// The name and the kind of the data rule that `check()` was running.
    pub rule: Option<(String, String)>,
    /// What the error text says in place of its code's explanation.
    pub explanation: Option<String>,
}
impl Failure {
    /// The failure that a public call raises. A debug build stops at a word that its row in the
    /// registry does not hold with the code; a failure past the deadline keeps the word of its own
    /// cause under PIE-R3001.
    pub fn raised(self) -> Box<Self> {
        debug_assert!(
            (self.detail.as_deref()).is_none_or(|word| registered(word, &self.code)),
            "{self:?} is not registered with its code in pietto_diag::details"
        );
        Box::new(self)
    }

    /// py: line 316. `None` where Python raises `KeyError(code)`: a code that is not in `CODES`
    /// (only a caller-built `Failure` can hold one).
    pub fn __str__(&self) -> Option<String> {
        let explanation = code_entry(&self.code)?[1];
        let own = match (&*self.code, self.detail.as_deref()) {
            ("PIE-R1009", Some("batch_limit_exceeded")) => Some(
                "the rows asked for make a batch of more than 8 MiB, and a saved read joins the saved \
                 batches to no larger one: ask next() for fewer rows"
                    .to_owned(),
            ),
            ("PIE-R2002", Some("engine_build_mismatch")) => Some(sqlite_build_explanation()),
            ("PIE-R1002", Some(detail)) if input_explanation(detail).is_some() => {
                input_explanation(detail).map(str::to_owned)
            }
            ("PIE-R2004", Some(detail)) => sqlite_open_explanation(detail).map(str::to_owned),
            // A saved or relayed run checks the packages of its route before it begins.
            ("PIE-R1009", Some("dependency_missing")) => {
                code_entry("PIE-R2001").map(|entry| entry[1].to_owned())
            }
            (
                "PIE-R1009",
                Some(
                    "driver_library_mismatch"
                    | "driver_profile_mismatch"
                    | "pyarrow_version_mismatch",
                ),
            ) => code_entry("PIE-R2002").map(|entry| entry[1].to_owned()),
            // `postgres_adbc` and `mysql_rows` have the code of an unknown reason; the word names it.
            ("PIE-R3999", Some("server_version_mismatch")) => {
                code_entry("PIE-R2005").map(|entry| entry[1].to_owned())
            }
            ("PIE-R2007", Some("source_value_out_of_range")) if self.in_sqlite() => {
                Some(self.sqlite_value_explanation().to_owned())
            }
            ("PIE-R3003", Some("collection_limit_exceeded")) => Some(
                "the statement makes a value that is longer than PostgreSQL holds, 1 GB: collect \
                 fewer rows, or read the elements as rows of a query of their own"
                    .to_owned(),
            ),
            ("PIE-R3003", Some("decimal_overflow")) if self.premise.is_some() => Some(
                "a value of the column, or a total of its values, has more decimal places or digits \
                 than its field, or is NaN or infinite: declare the field with more digits, or round \
                 the values in a view"
                    .to_owned(),
            ),
            (_, Some("source_type_not_admitted")) => {
                Some(type_explanation(self.premise.as_deref()))
            }
            (_, Some(detail)) => premise_explanation(detail)
                .or_else(|| workspace_explanation(detail))
                .map(str::to_owned)
                .or_else(|| sqlite_explanation(detail))
                .or_else(|| resources_explanation(detail)),
            _ => None,
        };
        let explanation = (self.explanation.as_deref())
            .or_else(|| self.premise.as_ref()?.view.as_ref()?.explanation.as_deref())
            .or(own.as_deref())
            .unwrap_or(explanation);
        let word = |(name, value): (&str, &Option<String>)| {
            value.as_ref().map(|value| format!("{name}={value}"))
        };
        let mut context: Vec<String> = word(("detail", &self.detail)).into_iter().collect();
        context.extend(self.place());
        context.extend(
            [
                ("phase", &self.phase),
                ("sqlstate", &self.sqlstate),
                ("cause", &self.cause),
            ]
            .into_iter()
            .filter_map(word),
        );
        let text = format!("{} {}: {explanation}", self.code, self.category);
        Some(if context.is_empty() {
            text
        } else {
            format!("{text} ({})", context.join(", "))
        })
    }

    /// Whether the source at fault is a table of the `sqlite_file` route, whose namespace is always
    /// `main`; a source of the DuckDB route has `arrow`.
    fn in_sqlite(&self) -> bool {
        (self.premise.as_ref()).is_some_and(|premise| premise.namespace == "main")
    }

    /// What to change where rows of a SQLite table hold what the field of their column does not
    /// read: values of another type, or of its own and outside its domain.
    fn sqlite_value_explanation(&self) -> &'static str {
        if (self.premise.as_ref()).is_some_and(|premise| premise.types.is_some()) {
            "rows of the column hold a value of another type than its field reads, which SQLite \
             admits in a view and in a table that is not STRICT: find them with typeof() and repair \
             them, or leave the field out of the query"
        } else {
            "a value of the column is not one that the contract admits: correct the data, or the \
             contract's domain or length; sqlite_file reads a Date as the text YYYY-MM-DD, and a \
             Timestamp or an Instant as YYYY-MM-DD HH:MM:SS.ffffff, always with six decimal places"
        }
    }

    /// The names of the data at fault, each under its attribute of the package's `Failure`.
    fn place(&self) -> Vec<String> {
        let mut place = Vec::new();
        if let Some(premise) = &self.premise {
            place.push(format!(
                "relation={:?}.{:?}",
                premise.namespace, premise.name
            ));
            match &premise.subject {
                PremiseSubject::Relation => {}
                PremiseSubject::Field(field) => place.push(format!("field={field:?}")),
                PremiseSubject::Key(key) => {
                    let key: Vec<_> = key.iter().map(|field| format!("{field:?}")).collect();
                    place.push(format!("key_fields=({})", key.join(", ")));
                }
            }
            place.extend(premise.count.map(|count| format!("count={count}")));
            if let Some((found, expected)) = &premise.types {
                place.push(format!("found_type={found:?}"));
                place.extend((expected.iter()).map(|stated| format!("expected_type={stated:?}")));
            }
            let function = premise.view.as_ref().and_then(|v| v.function.as_ref());
            place.extend(function.map(|name| format!("function={name:?}")));
        } else if let Some(column) = &self.column {
            place.push(format!("field={column:?}"));
        }
        place.extend(self.rule.as_ref().map(|(rule, _)| format!("rule={rule:?}")));
        place
    }
}

/// The explanation of `source_type_not_admitted`, where the failure has no longer one of its own.
fn type_explanation(premise: Option<&FailedPremise>) -> String {
    premise.and_then(|premise| premise.type_explanation(false)).unwrap_or_else(|| {
        "a column that this query reads has a type that no contract storage describes: leave the column \
         out of the query"
            .to_owned()
    })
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

/// Whether `detail` is the word of a failure about one relation, which its owner then names, or can
/// be one about a column of it.
pub fn names_source(detail: &str) -> bool {
    detail.starts_with("source_")
        || detail.starts_with("view_")
        || detail.starts_with("policy_")
        || matches!(detail, "premise_scope_mismatch" | "decimal_overflow")
}

/// The explanation of a caller's table that does not fit the query: what to change.
fn input_explanation(detail: &str) -> Option<&'static str> {
    Some(match detail {
        "source_relation_missing" => {
            "no input has the name of this relation, which the query reads: give a DuckDBArrowInput \
             with this name"
        }
        "source_column_missing" => {
            "the input's table has no such column, which the query reads: add it to the table, or \
             correct the contract's column"
        }
        "source_column_type_mismatch" => {
            "the column has another Arrow type than the contract's storage: cast the column, or \
             correct the contract"
        }
        "source_schema_mismatch" => {
            "the query reads no relation of this name, two inputs have it, or two columns of the \
             table have the name of this field"
        }
        "source_value_out_of_range" => {
            "the column holds a value that the contract does not admit, or the table's Arrow data is \
             not valid, which table.validate(full=True) shows: correct the data, or the contract's \
             domain or length"
        }
        _ => return None,
    })
}

/// The explanation of a relation, column or declared fact of the data that the database does not
/// have, or does not prove, as the contract states it: what to change. The failure's fields name
/// the relation and the field or key.
fn premise_explanation(detail: &str) -> Option<&'static str> {
    Some(match detail {
        "time_zone_missing" => {
            "the server has no rules for a time zone that the query names: load MySQL's time zone \
             tables with mysql_tzinfo_to_sql, update the server's time zone data, or name another \
             zone"
        }
        "source_relation_missing" => {
            "the database has no such relation, or this user may not see it: correct the binding's \
             name, or restore the relation"
        }
        "source_relation_conflict" => {
            "another session truncated, rewrote or replaced the relation, changed its row security, or \
             did so to a relation below it, while the attempt opened: run it again; with SELECT on the \
             whole table the attempt locks it first, but no materialized view, which REFRESH ... \
             CONCURRENTLY leaves readable"
        }
        "source_column_missing" => {
            "a column that the query reads is not in the relation, or this user may not see it: \
             correct the binding's column, or restore the column or the user's privilege; `pietto \
             contract check` lists each difference"
        }
        "source_column_type_mismatch" => {
            "a column's type is not the one that the contract states: state the column's own type, \
             in the contract's storage and the shape's field; where no storage describes that type, \
             leave the column out of the query, or give it another type; `pietto contract check` lists \
             each difference"
        }
        "source_generated_column_not_admitted" => {
            "the query, or a view that it reads, names a VIRTUAL generated column of a MySQL table, \
             or each column of the expression of an indexed generated column that does not hold \
             the expression's values: store the VIRTUAL column or leave it out; give the indexed \
             one, and each CAST in it, a type that holds the value, or drop its index"
        }
        "source_enum_labels_mismatch" => {
            "an enum column has other labels than the contract states, or sorts them in another \
             order: write the contract's `labels` and the enum of the module in the order of the \
             database, which `pietto contract draft --replace NAME` reads"
        }
        "source_null_unproven" => {
            "the database's catalog does not prove that a field declared without None holds no \
             NULL: add a NOT NULL constraint and validate it, declare the field with None, or, with \
             execute() or check(), pass verify=\"data\" to check the data"
        }
        "source_null_found" => {
            "a field declared without None holds NULL: declare it with None, or remove those rows"
        }
        "source_key_unproven" => {
            "the database's catalog does not prove a unique key that the query relies on: add the \
             key to the table, take it out of the shape, or, with execute() or check(), pass \
             verify=\"data\" to check the data"
        }
        "source_key_duplicate" => {
            "rows are equal in a unique key that the query relies on: remove the duplicates, or \
             take the key out of the shape"
        }
        "source_value_out_of_range" => {
            "a value of the column is not one that the contract admits: correct the data, or the \
             contract's domain or length"
        }
        "source_collation_mismatch" => {
            "a Text column has another collation than the emission contract declares: declare the \
             column's own collation in the contract. No contract can name a nondeterministic \
             collation, and a query that reads a PostgreSQL column with one is refused, also where a \
             view reads the column: give it a collation of pg_catalog"
        }
        "source_resource_limit_exceeded" => {
            "the relations that the query reads, with those below their views, pass a bound of the \
             check: 128 relations, each partition included, 1,024 columns of one relation, 262,144 \
             values in the stored query of a view that nest 256 deep, 8 MiB of catalog rows, or 128 \
             roles in 64 levels, which are the reader, each owner and every role that one of them \
             belongs to: read smaller views, or the tables themselves; for the columns, store those \
             that the query reads in a table or a materialized view; for the roles, let another login \
             read, or give the table to a role that belongs to few"
        }
        "source_view_rows_missing" => {
            "a materialized view that the query reads holds no rows yet: run REFRESH MATERIALIZED VIEW \
             first"
        }
        "view_call_not_admitted" => {
            "a view, or a generated column, that the query reads calls a function or an operator \
             that the route does not admit: read the tables below the view, or store its rows in a \
             table"
        }
        "view_expression_not_admitted" => {
            "a view, or a generated column, that the query reads holds a form that this release does \
             not read: read the tables below the view"
        }
        "view_read_twice_not_admitted" => {
            "the server may read a view, or a table with a row security policy, more than once for \
             the attempt, and the view or the policy may choose other rows each time: read it once, in \
             a query of its own, and read that query twice, or join it instead of reading it in an \
             `any`, an `in`, an `exists` or a `scalar`; on MySQL, which reads a view once for each \
             query that names it, that query needs a limit or a distinct; for verify=\"data\" and a recoverable save, \
             store its rows in a table"
        }
        "view_computed_column_not_admitted" => {
            "MySQL may compute a column of a view for a row that an outer JOIN did not find, where it \
             is None: JOIN a query that reads the view with a distinct or a limit, whose rows MySQL \
             stores, or create the view with ALGORITHM=TEMPTABLE"
        }
        "statement_warning_found" => {
            "MySQL gave a warning, as it does where it clamps a number, or cuts or converts a value, also in \
             a view that the query reads, such as the CAST of a text that is no number: correct the \
             values or the view"
        }
        "view_lexical_context_mismatch" => {
            "a view was made in a session of another character set, holds a CAST AS CHAR and was made \
             under utf8mb4_0900_bin, or compares the text of a function with another spelling of it, \
             which the collation of the reader decides: create or replace it after SET NAMES utf8mb4, \
             or give that text a COLLATE"
        }
        "source_row_security_not_admitted" => {
            "a table that the query reads has row security, so its rows depend on the role: add \
             {\"key\":\"row_security\",\"scope\":\"source\",\"value\":\"ROLE\"} to the source's \
             \"premises\", with the role that reads it for ROLE"
        }
        "source_row_security_role_mismatch" => {
            "the contract names another role that reads the source than the connection's: connect as \
             that role, or write another contract"
        }
        "source_row_security_policy_missing" => {
            "a table that the query reads has row security and no permissive policy for SELECT that \
             holds for the role that reads it, so the server shows this role no row at all: write a \
             policy for the role, or read the table as a role that has one"
        }
        "policy_call_not_admitted" => {
            "a row security policy of a table that the query reads calls a function or an operator \
             that the route does not admit: read the table as a role that the policy does not bind, \
             or write the policy with current_user"
        }
        "policy_expression_not_admitted" => {
            "a row security policy of a table that the query reads holds a form that this release \
             does not read: read the table as a role that the policy does not bind, or write the \
             policy with current_user"
        }
        "source_collation_not_admitted" => {
            "a Text column that the query, or a view below it, reads has a collation outside the \
             schema pg_catalog: give the column a collation of pg_catalog"
        }
        _ => return None,
    })
}

/// The explanation of a failure of the store of a run, or of its sink, that the code's own text
/// would lay on the workspace or on an argument.
fn workspace_explanation(detail: &str) -> Option<&'static str> {
    Some(match detail {
        "batch_rows_out_of_range" => "batch_rows is not a whole number from 1 to 4096",
        "checkpoint_mismatch" => {
            "the checkpoint is not the latest one of the generation, which recover() goes on from: \
             pass the checkpoint of the last reply, or the one that inspect_job() shows"
        }
        "internal_acceptance_expired" => {
            "the seconds that you gave have passed: open the saved read or the export again, or repeat \
             the call with a new operation and more seconds"
        }
        "internal_acceptance_foreign_process"
        | "internal_publisher_foreign_process"
        | "internal_replay_foreign_process"
        | "internal_workspace_foreign_process" => {
            "another process opened this reader, and only that one can use and close it: open one in this \
             process"
        }
        "internal_acceptance_route" | "internal_runtime_route" => {
            "the generation was saved over another route, and keeps it: pass the route of the generation, \
             which inspect_job() shows"
        }
        "internal_attempt_open" | "internal_publication_attempt_open" => {
            "an attempt of the job has no recorded end, because its process died or its end could not be \
             written, and the job takes no other: start a new job in the same workspace"
        }
        "internal_capture_unknown" => {
            "no run of the generation has saved a row: pass a generation for which inspect_job() shows a \
             checkpoint"
        }
        "internal_consumer_released" | "internal_retention_released" => {
            "the consumer has released the saved result with release_saved_read(), which ends its reads: \
             read it as a new consumer, with new_consumer_identity()"
        }
        "internal_extraction_specification" => {
            "source_requirements is not the declaration that the generation was saved with: pass the same \
             values in each R2SourceInput"
        }
        "internal_generation_published" => {
            "the generation is published already, by an earlier call: it takes no other publication, no \
             retirement and no more rows"
        }
        "internal_generation_retired" => {
            "the generation was retired by retire_generation(), for good: it takes no publication, no new \
             consumer and no more rows"
        }
        "internal_job_revision" => {
            "the job changed while inspect_job() read it, as it does during a save: call it again"
        }
        "internal_generation_unknown" | "internal_job_unknown" => {
            "the workspace holds no such generation of such a job: pass the job and the generation \
             of the reply"
        }
        "internal_acceptance_isolation" => {
            "the generation was saved with another isolation, and keeps it: pass the isolation of the \
             generation, which inspect_job() shows"
        }
        "internal_publication_cleanup"
        | "internal_publication_delivery"
        | "internal_publication_primary"
        | "internal_publication_source"
        | "internal_publication_transaction" => {
            "the attempt that closing names did not end COMPLETED, so it proves no whole result: pass the \
             closing of one that did, or go on with recover() or a new save"
        }
        "internal_publisher_busy" => {
            "another call uses the job, such as a SavedRead that is still open: call again when it has \
             ended or is closed"
        }
        "internal_retention_expired" | "internal_sink_retention_expired" => {
            "the retention of the reference sink has ended, and it takes no more rows: relay into a new \
             sink"
        }
        "internal_runtime_busy" => {
            "another save, recovery, relay or retirement runs in the workspace, which takes one at a \
             time, or has ended without a close() of its reply's cleanup: call again with a new operation \
             when it has ended and is closed"
        }
        "internal_runtime_close_unjoined" => {
            "a step of the call has not ended, such as the wait for a cleanup or for a sink: where the \
             reply has a cleanup, call its close() again"
        }
        "internal_runtime_unit_bound" => {
            "seconds in ExecutionLimits is more than 86400, the most that a saved or relayed run takes"
        }
        "internal_sink_commit_unknown" => {
            "the disk did not confirm the commit of a row, which the reference sink may hold or not, so \
             the relay cannot go on: relay again with a new operation, which delivers every row under a \
             new generation"
        }
        "internal_sink_effect" => {
            "a row has more than 8 MiB as the reference sink keeps it, where Bytes count twice: leave \
             the value out, or use save()"
        }
        "internal_sink_exists" | "internal_workspace_exists" => {
            "the root exists already, and the create call makes a new directory: name another one, or go \
             on with what is there, a workspace with open_workspace() or a sink with its descriptor"
        }
        "internal_store_busy" => {
            "another connection held the workspace's write lock for longer than the call waits: let it \
             finish, and open store.sqlite in no other program while a call runs"
        }
        "internal_store_commit_unknown" => {
            "the disk did not confirm a commit, so the workspace holds the step or not: \
             operation_result() and inspect_job() say what it holds"
        }
        "internal_stream_batch_limit" => {
            "a batch has more than 16 MiB as the reference sink keeps it: relay with a smaller \
             batch_rows"
        }
        "internal_workspace_object" => {
            "the root of the workspace or the reference sink is not as its create call made it: it or a \
             file in it is missing or was changed, or was deleted or replaced during the call, or this \
             process has too many open files. The root and its files belong to you, are no links and are \
             closed to everyone else, with the modes 0700 and 0600"
        }
        "internal_workspace_parent" | "internal_workspace_path" => {
            "a workspace or a reference sink needs Linux and a root that is an absolute path without \
             links, `.`, `..` or a doubled or trailing `/`, in an existing directory that belongs to you \
             and that nobody else can write to"
        }
        "internal_workspace_profile_filesystem" => {
            "a workspace or a reference sink needs a root on an ext4 file system that is mounted \
             read-write, without nobarrier or barrier=0"
        }
        "internal_workspace_retired" => {
            "an earlier call of this reader could not finish its write into the workspace: close the \
             reader and open it again"
        }
        "job_code_mismatch" => {
            "another Pietto saved the job, and this one only shows it with inspect_job(): use the Pietto \
             that saved it, or save the query again"
        }
        "local_disk_limit_exceeded" => {
            "the disk that holds the workspace or the reference sink has no room left: free some, or \
             use another disk"
        }
        "purpose_not_admitted" => "purpose is not a printable text of 1 to 256 UTF-8 bytes",
        "recovery_source_mismatch" => {
            "the source no longer gives the rows that the generation holds: start a new job with \
             save_recoverable()"
        }
        "saved_attempt_limit_exceeded" => {
            "the generation has 1024 attempts, the most that one can have: start again with a new save"
        }
        "saved_batch_limit_exceeded" => {
            "the result has more batches than the 256 that one generation can hold: start again with \
             a larger batch_rows in ExecutionLimits, up to 4096"
        }
        "saved_binding_limit_exceeded" => {
            "the values and parameters have more than the 4 MiB that a saved job records: pass shorter \
             ones, or execute() the query"
        }
        "saved_binding_mismatch" => {
            "the values or parameters are not the ones that the job was saved with: pass exactly those"
        }
        "saved_page_missing" => {
            "the generation has no saved page to go on from: save() made it, or its \
             save_recoverable() failed before the first page. Repair what that failure names and \
             call save_recoverable() again"
        }
        "saved_size_limit_exceeded" => {
            "the result has more bytes than one call can store: 64 MiB, or half of what budget_bytes \
             leaves beyond 4 MiB where that is less. After save_recoverable(), recover() goes on if the \
             workspace has as much room again. Else take a new workspace whose budget_bytes holds the \
             whole result, its records and 72 MiB more, and save more than 64 MiB in parts"
        }
        "seconds_out_of_range" => "seconds is not a whole number from 1 to 86400",
        "sink_budget_limit_exceeded" => {
            "the reference sink has no room left, and keeps every row: relay into a new sink with a \
             larger budget"
        }
        "sink_in_use_conflict" => {
            "another connection held the reference sink's write lock for longer than the call waits: \
             let it finish, or raise sink_busy_seconds"
        }
        "sink_settings_mismatch" => {
            "SQLite did not make the database of the reference sink with the settings that it needs, as \
             where this process has too many open files: no sink was created"
        }
        sink if sink == "sink_open_conflict" || sink.starts_with("internal_sink_") => {
            "the reference sink, not the workspace, is the cause: it could not be opened, read or \
             written as the call asks"
        }
        // The workspace is sound: an argument, or the order of the calls, does not fit its records.
        call if [
            "internal_acceptance_",
            "internal_checkpoint_unknown",
            "internal_consumer_",
            "internal_delivery_",
            "internal_job_trust_input",
            "internal_publication_",
            "internal_replay_",
            "internal_workspace_identity",
        ]
        .iter()
        .any(|word| call.starts_with(word)) =>
        {
            "the call does not fit what the workspace holds, and the detail names where: check the \
             identities, the trust records and the other arguments, and the order of the calls"
        }
        "workspace_budget_limit_exceeded" => {
            "the workspace has too little room left within its budget_bytes, of which a run needs 68 MiB \
             to begin, or half and 2 MiB where that is less: use a new workspace with a larger budget"
        }
        "workspace_budget_out_of_range" => {
            "budget_bytes is not from 8 MiB to 4 GiB; no workspace was created"
        }
        "workspace_open_conflict" => {
            "another copy of SQLite in this process, such as Python's sqlite3, may hold store.sqlite open: \
             close it there, or open the workspace in another process"
        }
        "workspace_record_limit_exceeded" => {
            "the workspace holds as many jobs, operations or other records as it can: use a new one"
        }
        _ => return None,
    })
}

/// The explanation of a file that the `sqlite_file` route cannot open, where no server has a part.
fn sqlite_open_explanation(detail: &str) -> Option<&'static str> {
    Some(match detail {
        "file_type_mismatch" => {
            "the path that SQLiteFileInput names is no regular file of more than one byte, or a file \
             beside it (-wal, -journal, -shm) is no regular file of its own: give the path of the \
             database file"
        }
        "file_open_conflict" => {
            "another copy of SQLite in this process, such as Python's sqlite3, may hold the file that \
             SQLiteFileInput names open: close it there, or execute in another process"
        }
        "engine_call_failed:26" => {
            "the file that SQLiteFileInput names is no SQLite database, or an encrypted or damaged \
             one: give the path of the database file"
        }
        _ if detail.starts_with("engine_call_failed:") => {
            "SQLite could not open the file that SQLiteFileInput names, and the detail has its \
             extended result code: check the file, its permissions, its directory's and its locks"
        }
        _ => return None,
    })
}

/// The explanation of a file or table that the `sqlite_file` route does not read.
pub(crate) fn sqlite_explanation(detail: &str) -> Option<String> {
    use crate::execution::_sqlite::{MAX_FILE_BYTES, MAX_SOURCE_ROWS};
    Some(match detail {
        "file_size_limit_exceeded" => format!(
            "the file that SQLiteFileInput names, with its -wal file, has more than {MAX_FILE_BYTES} bytes (128 MiB), \
             the most that sqlite_file reads: give a smaller file, or run the \
             SQL of `pietto emit-sql` with a driver of your own"
        ),
        "source_row_limit_exceeded" => {
            format!(
                "the table or view has more than {MAX_SOURCE_ROWS} rows, the most that sqlite_file reads"
            )
        }
        "source_object_mismatch" => {
            "sqlite_file reads a table or a view of the file's main schema in the letter case of the \
             contract's name, but no virtual table and no table one of whose indexes has an \
             expression or a WHERE clause"
                .to_owned()
        }
        "source_columns_mismatch" => {
            "sqlite_file reads a table without generated or hidden columns".to_owned()
        }
        "source_integrity_failed" => {
            "SQLite's PRAGMA integrity_check finds a fault in the table: repair or restore the file"
                .to_owned()
        }
        _ => return None,
    })
}

/// The explanation of a failure that the caller's `DuckDBArrowResources` decides: its figures and
/// what to change.
fn resources_explanation(detail: &str) -> Option<String> {
    use pietto_emit::_project::project_duckdb_contract::{
        INPUT_BYTES_CEILING, INPUT_BYTES_DEFAULT, MEMORY_BYTES_CEILING, MEMORY_BYTES_DEFAULT,
        THREADS_CEILING,
    };
    Some(match detail {
        "capture_limit_exceeded" => format!(
            "the Arrow columns that the query reads measure more than input_bytes, {INPUT_BYTES_DEFAULT} by default; \
             give smaller tables or raise it with resources=DuckDBArrowResources(input_bytes=...), up to {INPUT_BYTES_CEILING}"
        ),
        "memory_limit_exceeded" => format!(
            "DuckDB needs more than memory_bytes, {MEMORY_BYTES_DEFAULT} by default, and writes nothing to disk; \
             raise it with resources=DuckDBArrowResources(memory_bytes=...), up to {MEMORY_BYTES_CEILING}, or read fewer rows"
        ),
        "resources_out_of_range" => format!(
            "in DuckDBArrowResources input_bytes is an int from 1 to {INPUT_BYTES_CEILING}, memory_bytes a multiple of 1073741824 \
             up to {MEMORY_BYTES_CEILING} and threads an int from 1 to {THREADS_CEILING}"
        ),
        _ => return None,
    })
}

pub(crate) fn code_entry(code: &str) -> Option<&'static [&'static str]> {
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
        premise: None,
        column: None,
        rule: None,
        explanation: None,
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
        // The explanation of a refused value or of a bound stands behind this one.
        Some([Some(word), Some(_)])
            if error.name == "BindingError" && word == "BINDING_INVALID"
                || word == "COLLECTION_RESOURCE_LIMIT" =>
        {
            Some(word.clone())
        }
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
    let mut failed = failure(code, word.as_deref(), None, None, Some(&error.name));
    if let (Some(_), Some([_, explanation])) = (&word, error.args.as_deref()) {
        failed.explanation.clone_from(explanation);
    }
    failed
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
            | "SINK_BUDGET_BOUND"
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
    if root == "mysql"
        && let Some(missing) = error.text.strip_prefix("1146 (42S02): ")
        && own_temporary_table(missing)
    {
        // server fault: second-read-without-memory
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

/// The detail word of a limit of the database server that ended a statement, by MySQL's error
/// number or PostgreSQL's SQLSTATE. A number enters only where the word is true of each of its
/// causes, whatever the statement does, and the word's row on the page names them all: 53100 is a
/// full disk or a full `/dev/shm`. PostgreSQL's 54000 (any fixed limit) and MySQL's 3 (any error of
/// a file) have none here; where the statement makes a collection, 54000 has the collection's
/// (`_handle::server_word`).
pub const _SERVER_LIMITS: &[(&str, &str)] = &[
    ("1037", "server_memory_limit_exceeded"),
    ("53200", "server_memory_limit_exceeded"),
    ("4082", "connection_memory_limit_exceeded"),
    ("4081", "global_connection_memory_limit_exceeded"),
    ("1038", "sort_memory_limit_exceeded"),
    ("1114", "temporary_space_limit_exceeded"),
    ("53400", "temporary_space_limit_exceeded"),
    ("53100", "disk_space_limit_exceeded"),
    ("1104", "join_size_limit_exceeded"),
    ("1205", "lock_wait_limit_exceeded"),
    ("55P03", "lock_wait_limit_exceeded"),
    ("3024", "statement_time_limit_exceeded"),
    ("25P04", "transaction_time_limit_exceeded"),
    ("25P03", "transaction_idle_limit_exceeded"),
    ("1153", "packet_size_limit_exceeded"),
    ("1461", "prepared_statement_limit_exceeded"),
    ("1226", "account_limit_exceeded"),
    ("1436", "stack_depth_limit_exceeded"),
    ("54001", "stack_depth_limit_exceeded"),
    ("3699", "matches_time_limit_exceeded"),
    ("3698", "matches_stack_limit_exceeded"),
    ("3636", "recursion_depth_limit_exceeded"),
];

/// The numbers and SQLSTATEs by which a server says that it ends the session: a shutdown, an
/// inactive or killed session of MySQL; an administrator, a crash of another session, a dropped
/// database or an idle session of PostgreSQL.
const _ENDED_SESSIONS: &[&str] = &["1053", "3169", "4031", "57P01", "57P02", "57P04", "57P05"];

/// The word of a server's error: that of [`_SERVER_LIMITS`], that of a session which the server
/// ended or whose connection broke, or that of the read wait of `mysql_rows`, which its driver
/// reports with MySQL's number 3024 or, for the attempt's second connection, by the class alone.
/// No error of a driver of its own has a SQLSTATE.
fn server_word(error: &Raised) -> Option<&'static str> {
    let own = error.sqlstate.is_none();
    let (number, broken) = match error.module.as_str() {
        "mysql.connector.errors"
            if matches!(&*error.name, "ReadTimeoutError" | "ConnectionTimeoutError") =>
        {
            return Some("read_wait_limit_exceeded");
        }
        "mysql.connector.errors" => {
            let number = error.text.split([' ', ':']).next();
            let lost = matches!(number, Some("2006" | "2013" | "2055"))
                || error.text.trim_end_matches('.') == "MySQL Connection not available";
            (number.filter(|_| !own), lost)
        }
        "psycopg" => {
            let lost = ["consuming input failed: ", "sending query failed: "];
            let lost = lost.iter().any(|text| error.text.starts_with(text));
            (None, lost || error.text == "the connection is closed")
        }
        _ => (error.sqlstate.as_deref(), false),
    };
    if own && broken || number.is_some_and(|number| _ENDED_SESSIONS.contains(&number)) {
        return Some("session_missing");
    }
    lookup(_SERVER_LIMITS, number?)
}

/// The detail word of a server's numeric error: the only kind of failure that can raise it, among
/// those that the evidence of the statement's requirements records, else `None`. PostgreSQL gives
/// one SQLSTATE and a translated message to several kinds, and `computing` says that a source of
/// the statement can raise them too. MySQL's error 1690 quotes what failed: one of Pietto's
/// guards, the first shared by a window's `Int` sum and an underflow, or a DOUBLE or DECIMAL value;
/// any other `Int` operation quotes itself. A Date or Timestamp outside its range fails by a guard,
/// and an `lpad` past the server's limit by another; PostgreSQL's error quotes its text, and a time
/// zone that the server lacks, of those that the evidence names.
pub fn numeric_word(
    error: &Raised,
    evidence: &[(&str, &str)],
    computing: bool,
) -> Option<&'static str> {
    use pietto_emit::_project::project_sql_emission_rows::{
        TARGET_CHECKED_BINARY64 as OVERFLOW, TARGET_CHECKED_BINARY64_DIVISION as DIVISION,
        TARGET_CHECKED_BINARY64_UNDERFLOW as UNDERFLOW, TARGET_CHECKED_DECIMAL as DECIMAL,
        TARGET_CHECKED_DECIMAL_DIVISION as DECIMAL_DIVISION, TARGET_CHECKED_SIGNED64 as INT,
        TARGET_CHECKED_SIGNED64_DIVISION as INT_DIVISION, TARGET_CHECKED_TEXT_PACKET as PACKET,
    };
    use pietto_sql::sql::failures::{
        DATE_OUT_OF_RANGE, DECIMAL_MISFIT, DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW,
        INSTANT_OUT_OF_RANGE, LOCAL_TIME_DUPLICATE, LOCAL_TIME_MISSING, LPAD_RESULT_LIMIT,
        MYSQL_DATE_OUT_OF_RANGE, MYSQL_DECIMAL_DIVISION_BY_ZERO, MYSQL_DECIMAL_OVERFLOW,
        MYSQL_FLOAT_DIVISION_BY_ZERO, MYSQL_FLOAT_UNDERFLOW, MYSQL_INT_DIVISION_BY_ZERO,
        MYSQL_LOCAL_TIME_DUPLICATE, MYSQL_LOCAL_TIME_MISSING, MYSQL_LPAD_RESULT_LIMIT,
        MYSQL_TIME_ZONE_MISSING, MYSQL_TIMESTAMP_OUT_OF_RANGE, MYSQL_UNSIGNED_RAISED,
        TIMESTAMP_OUT_OF_RANGE, mysql_date_raised, mysql_raised, mysql_time_raised,
    };
    use pietto_sql::sql::time_zones::postgres_zone;
    let mysql = error.module == "mysql.connector.errors";
    let mut zones =
        (evidence.iter()).filter_map(|(of, zone)| (*of == "time_zone").then_some(*zone));
    let kinds: &[&str] = if mysql {
        let failed = error.text.strip_prefix("1690 (22003): ")?;
        if let Some(word) = mysql_time_raised(failed) {
            return Some(word);
        }
        let zone_failures = [
            (MYSQL_TIME_ZONE_MISSING, "time_zone_missing"),
            (MYSQL_LOCAL_TIME_MISSING, "local_time_missing"),
            (MYSQL_LOCAL_TIME_DUPLICATE, "local_time_duplicate"),
        ];
        if let Some((_, word)) =
            (zone_failures.iter()).find(|(number, _)| failed == mysql_raised(*number))
        {
            return Some(word);
        }
        if failed.starts_with(MYSQL_UNSIGNED_RAISED) {
            return Some("int_overflow");
        }
        if failed == mysql_raised(MYSQL_TIMESTAMP_OUT_OF_RANGE) {
            return Some("timestamp_out_of_range");
        }
        if mysql_date_raised(failed) || failed == mysql_raised(MYSQL_DATE_OUT_OF_RANGE) {
            return Some("date_out_of_range");
        } else if failed == mysql_raised(MYSQL_INT_DIVISION_BY_ZERO) {
            &[INT_DIVISION]
        } else if failed == mysql_raised(MYSQL_FLOAT_DIVISION_BY_ZERO) {
            &[DIVISION]
        } else if failed == mysql_raised(MYSQL_DECIMAL_DIVISION_BY_ZERO) {
            &[DECIMAL_DIVISION]
        } else if failed == mysql_raised(MYSQL_DECIMAL_OVERFLOW)
            || failed.starts_with("DECIMAL value is out of range in '")
        {
            &[DECIMAL]
        } else if failed == mysql_raised(MYSQL_LPAD_RESULT_LIMIT) {
            &[PACKET]
        } else if failed == mysql_raised(MYSQL_FLOAT_UNDERFLOW) {
            &[INT, UNDERFLOW]
        } else if failed.starts_with("DOUBLE value is out of range in '") {
            &[OVERFLOW]
        } else {
            return None;
        }
    } else {
        match error.sqlstate.as_deref() {
            // 22P02 of a cast to numeric.
            Some("22P02" | "22007") if error.text.contains(DATE_OUT_OF_RANGE) => {
                return Some("date_out_of_range");
            }
            // 22P02 of a cast to integer, 22007 of one to timestamp.
            Some("22P02" | "22007") if error.text.contains(TIMESTAMP_OUT_OF_RANGE) => {
                return Some("timestamp_out_of_range");
            }
            Some("22P02" | "22007") if error.text.contains(INSTANT_OUT_OF_RANGE) => {
                return Some("instant_out_of_range");
            }
            Some("22P02") if error.text.contains(DECIMAL_MISFIT) => {
                return Some("decimal_overflow");
            }
            Some("22P02") if error.text.contains(DURATION_OVERFLOW) => {
                return Some("duration_overflow");
            }
            Some("22P02") if error.text.contains(DURATION_DIVISION_BY_ZERO) => {
                return Some("duration_division_by_zero");
            }
            Some("22007") if error.text.contains(LOCAL_TIME_MISSING) => {
                return Some("local_time_missing");
            }
            Some("22007") if error.text.contains(LOCAL_TIME_DUPLICATE) => {
                return Some("local_time_duplicate");
            }
            // The words are those of the server's `lc_messages`, and the zone stands in all of them.
            Some("22023") if zones.any(|zone| error.text.contains(postgres_zone(zone))) => {
                return Some("time_zone_missing");
            }
            Some("22P02") if error.text.contains(LPAD_RESULT_LIMIT) => {
                return Some("lpad_result_limit_exceeded");
            }
            _ if computing => return None,
            Some("22003") => &[INT, INT_DIVISION, DECIMAL, OVERFLOW, UNDERFLOW],
            Some("22012") => &[INT_DIVISION, DIVISION, DECIMAL_DIVISION],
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
        DECIMAL_DIVISION => Some("decimal_division_by_zero"),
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
    // Under any other code something else ended the attempt, such as its deadline.
    let server = || (code == "PIE-R3003").then(|| server_word(error))?;
    let detail =
        (word.clone().or_else(|| native_word(error))).or_else(|| server().map(str::to_owned));
    let mut failed = failure(
        code,
        detail.as_deref(),
        phase,
        state.as_deref(),
        Some(&error.name),
    );
    if code == "PIE-R3005" {
        failed.column.clone_from(&error.column);
    }
    if let (Some(_), Some([_, explanation])) = (&word, error.args.as_deref())
        && code != "PIE-R3001"
    {
        failed.explanation.clone_from(explanation);
    }
    failed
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
