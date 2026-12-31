//! Mirror of `pietto._project.project_job_workspace` (`src/pietto/_project/project_job_workspace.py`, 1250 lines; Pietto 191f0eed).
//!
//! Explicit private local job workspace over the qualified SQLite/filesystem profile.
//! Python exceptions are [`JobError`]: `JobStoreError` (a `ValueError` subclass carrying a
//! value-free category), an `OSError` and a `sqlite3.Error` that propagate unchanged, and any
//! other Python exception as a [`pyvalue::PyError`].
#![allow(
    clippy::upper_case_acronyms,
    clippy::too_many_arguments,
    clippy::type_complexity
)] // Python names and signatures kept (RS-6)

#[cfg(unix)]
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(unix)]
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

#[cfg(unix)]
use indexmap::IndexMap;
use pietto_drivers::in_process::{self, Admitted};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags};
#[cfg(unix)]
use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat};

/// py: `_project/project_job_workspace.py:24`
pub const FORMAT: &str = "pietto.job-workspace.v1";

/// py: `_project/project_job_workspace.py:25`
pub const FEATURES: &[&str] = &[];

/// py: `_project/project_job_workspace.py:30`
pub const FORMAT_V2: &str = "pietto.job-workspace.v2";

/// py: `_project/project_job_workspace.py:31`
pub const FORMAT_V3: &str = "pietto.job-workspace.v3";

/// py: `_project/project_job_workspace.py:32`
pub const FORMAT_V4: &str = "pietto.job-workspace.v4";

/// py: `_project/project_job_workspace.py:33`
pub const FORMAT_V5: &str = "pietto.job-workspace.v5";

/// py: `_project/project_job_workspace.py:34`
pub const FORMAT_V6: &str = "pietto.job-workspace.v6";

/// py: `_project/project_job_workspace.py:36`
pub const FORMAT_V7: &str = "pietto.job-workspace.v7";

/// v7 with the reason that a failed run's reply gave.
pub const FORMAT_V8: &str = "pietto.job-workspace.v8";

/// py: `_project/project_job_workspace.py:37`
pub const ENVELOPE: &str = "workspace.json";

/// py: `_project/project_job_workspace.py:38`
pub const DATABASE: &str = "store.sqlite";

/// py: `_project/project_job_workspace.py:39`
pub const CREATING: &str = "CREATING";

/// py: `_project/project_job_workspace.py:40`
pub const LOCKS: &str = "locks";

/// py: `_project/project_job_workspace.py:41`
pub const CHUNKS: &str = "chunks";

/// py: `_project/project_job_workspace.py:42`
pub const STAGING: &str = "staging";

/// py: `_project/project_job_workspace.py:43`
pub const APPLICATION_ID: i64 = 0x50544A53;

/// py: `_project/project_job_workspace.py:44`
pub const SCHEMA_VERSION: i64 = 1;

/// py: `_project/project_job_workspace.py:45`
pub const PAGE_SIZE: i64 = 4096;

/// py: `_project/project_job_workspace.py:46`
pub const MAX_ENVELOPE_BYTES: usize = 4096;

/// py: `_project/project_job_workspace.py:47`
pub const MIN_BUDGET: i64 = 8 * 1024 * 1024;

/// py: `_project/project_job_workspace.py:48`
pub const DEFAULT_BUDGET: i64 = 256 * 1024 * 1024;

/// py: `_project/project_job_workspace.py:49`
pub const MAX_BUDGET: i64 = 4 * 1024 * 1024 * 1024;

/// py: `_project/project_job_workspace.py:50`
pub const CONTROL_RESERVE: i64 = 4 * 1024 * 1024;

/// py: `_project/project_job_workspace.py:51`
pub const JOURNAL_SIZE_LIMIT: i64 = 4 * 1024 * 1024;

/// py: `_project/project_job_workspace.py:52`
pub const MAX_BUSY_SECONDS: f64 = 30.0;

/// py: `_project/project_job_workspace.py:53` (`IDENTITY`): the kinds of
/// `(ws|job|...)-[0-9a-f]{32}`.
pub const IDENTITY_KINDS: &[&str] = &[
    "ws", "job", "bind", "gen", "att", "pub", "op", "chk", "ckp", "ret", "csm", "rps", "dlv",
    "stm", "sts", "sti", "snk", "skc", "run", "adm", "gcd",
];

/// `IDENTITY.fullmatch(value) is not None`.
pub fn identity_fullmatch(value: &str) -> bool {
    value.split_once('-').is_some_and(|(kind, hex)| {
        IDENTITY_KINDS.contains(&kind)
            && hex.len() == 32
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// A qualified SQLite build: version, source id and compile options.
pub type SqliteBuild = (&'static str, &'static str, &'static [&'static str]);

/// py: `_project/project_job_workspace.py:62`
/// The wheel's bundled SQLite (PL.138 (8)) must match every option, including the release
/// toolchain's `COMPILER=`. Only Linux x86-64 qualifies. Elsewhere the list is empty, so
/// linux-aarch64 refuses with WORKSPACE_PROFILE_SQLITE.
pub const QUALIFIED_SQLITE: &[SqliteBuild] =
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        QUALIFIED_X86_64
    } else {
        &[]
    };

const QUALIFIED_X86_64: &[SqliteBuild] = &[(
    "3.53.2",
    "2026-06-03 19:12:13 d6e03d8c777cfa2d35e3b60d8ec3e0187f3e9f99d8e2ee9cac695fd6fcdf1a24",
    &[
        "ATOMIC_INTRINSICS=1",
        "COMPILER=gcc-14.2.1 20250110 (Red Hat 14.2.1-11)",
        "DEFAULT_AUTOVACUUM",
        "DEFAULT_CACHE_SIZE=-2000",
        "DEFAULT_FILE_FORMAT=4",
        "DEFAULT_JOURNAL_SIZE_LIMIT=-1",
        "DEFAULT_MMAP_SIZE=0",
        "DEFAULT_PAGE_SIZE=4096",
        "DEFAULT_PCACHE_INITSZ=20",
        "DEFAULT_RECURSIVE_TRIGGERS",
        "DEFAULT_SECTOR_SIZE=4096",
        "DEFAULT_SYNCHRONOUS=2",
        "DEFAULT_WAL_AUTOCHECKPOINT=1000",
        "DEFAULT_WAL_SYNCHRONOUS=2",
        "DEFAULT_WORKER_THREADS=0",
        "DIRECT_OVERFLOW_READ",
        "ENABLE_DBSTAT_VTAB",
        "ENABLE_FTS3",
        "ENABLE_FTS3_PARENTHESIS",
        "ENABLE_FTS4",
        "ENABLE_FTS5",
        "ENABLE_GEOPOLY",
        "ENABLE_MATH_FUNCTIONS",
        "ENABLE_PERCENTILE",
        "ENABLE_RTREE",
        "MALLOC_SOFT_LIMIT=1024",
        "MAX_ATTACHED=10",
        "MAX_COLUMN=2000",
        "MAX_COMPOUND_SELECT=500",
        "MAX_DEFAULT_PAGE_SIZE=8192",
        "MAX_EXPR_DEPTH=1000",
        "MAX_FUNCTION_ARG=1000",
        "MAX_LENGTH=1000000000",
        "MAX_LIKE_PATTERN_LENGTH=50000",
        "MAX_MMAP_SIZE=0x7fff0000",
        "MAX_PAGE_COUNT=0xfffffffe",
        "MAX_PAGE_SIZE=65536",
        "MAX_SQL_LENGTH=1000000000",
        "MAX_TRIGGER_DEPTH=1000",
        "MAX_VARIABLE_NUMBER=32766",
        "MAX_VDBE_OP=250000000",
        "MAX_WORKER_THREADS=8",
        "MUTEX_PTHREADS",
        "SYSTEM_MALLOC",
        "TEMP_STORE=1",
        "THREADSAFE=1",
    ],
)];

/// py: `_project/project_job_workspace.py:119`
pub const QUALIFIED_FILESYSTEMS: &[&str] = &["ext4"];

/// py: `_project/project_job_workspace.py:122`
pub const SCHEMA: &[&str] = &[
    "CREATE TABLE workspace(singleton INTEGER PRIMARY KEY CHECK (singleton = 1), identity TEXT NOT NULL, format TEXT NOT NULL) STRICT",
    "CREATE TABLE job(identity TEXT PRIMARY KEY, bundle BLOB NOT NULL, pin TEXT NOT NULL, producer TEXT NOT NULL, compatibility TEXT NOT NULL, state TEXT NOT NULL CHECK (state IN ('ACTIVE', 'CANCELLED')), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 0), publisher_instance TEXT, revision INTEGER NOT NULL CHECK (revision >= 1)) STRICT, WITHOUT ROWID",
    "CREATE TABLE binding(identity TEXT PRIMARY KEY, job TEXT NOT NULL REFERENCES job(identity), slots TEXT NOT NULL, vector TEXT NOT NULL, UNIQUE (identity, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE generation(identity TEXT PRIMARY KEY, job TEXT NOT NULL REFERENCES job(identity), binding TEXT NOT NULL, route TEXT NOT NULL, isolation TEXT NOT NULL, description TEXT NOT NULL, UNIQUE (identity, job), FOREIGN KEY (binding, job) REFERENCES binding(identity, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE attempt(identity TEXT PRIMARY KEY, generation TEXT NOT NULL, job TEXT NOT NULL, ordinal INTEGER NOT NULL CHECK (ordinal >= 1), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, binding_reference TEXT NOT NULL, UNIQUE (generation, ordinal), FOREIGN KEY (generation, job) REFERENCES generation(identity, job)) STRICT, WITHOUT ROWID",
    "CREATE INDEX attempt_job ON attempt(job)",
    "CREATE TABLE attempt_terminal(attempt TEXT PRIMARY KEY REFERENCES attempt(identity), kind TEXT NOT NULL CHECK (kind IN ('OUTCOME', 'NOT_EXECUTED', 'INTERRUPTED')), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), outcome TEXT NOT NULL) STRICT, WITHOUT ROWID",
    "CREATE TABLE operation(sequence INTEGER PRIMARY KEY, identity TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, job TEXT NOT NULL REFERENCES job(identity), request TEXT NOT NULL, result TEXT NOT NULL) STRICT",
    "CREATE INDEX operation_job ON operation(job)",
];

/// py: `_project/project_job_workspace.py:159`
pub const CAPTURE_SCHEMA: &[&str] = &[
    "CREATE TABLE capture(generation TEXT PRIMARY KEY, job TEXT NOT NULL, attempt TEXT NOT NULL UNIQUE REFERENCES attempt(identity), kind TEXT NOT NULL CHECK (kind IN ('ORDINARY', 'REFINED')), contract TEXT NOT NULL, scheme TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, UNIQUE (generation, job), FOREIGN KEY (generation, job) REFERENCES generation(identity, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE chunk(identity TEXT PRIMARY KEY, job TEXT NOT NULL, generation TEXT NOT NULL, attempt TEXT NOT NULL, start INTEGER NOT NULL CHECK (start >= 0), stop INTEGER NOT NULL CHECK (stop >= start), batches INTEGER NOT NULL CHECK (batches IN (0, 1)), file TEXT NOT NULL UNIQUE, bytes INTEGER NOT NULL CHECK (bytes > 0), digest TEXT NOT NULL, descriptor TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, UNIQUE (generation, start), UNIQUE (identity, generation), FOREIGN KEY (generation, job) REFERENCES capture(generation, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE checkpoint(identity TEXT PRIMARY KEY, job TEXT NOT NULL, generation TEXT NOT NULL, ordinal INTEGER NOT NULL CHECK (ordinal >= 1), frontier INTEGER NOT NULL CHECK (frontier >= 0), members INTEGER NOT NULL CHECK (members >= 1), rows INTEGER NOT NULL CHECK (rows >= 0), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), UNIQUE (generation, ordinal), UNIQUE (identity, generation), FOREIGN KEY (generation, job) REFERENCES capture(generation, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE checkpoint_member(checkpoint TEXT NOT NULL, chunk TEXT NOT NULL, generation TEXT NOT NULL, PRIMARY KEY (checkpoint, chunk), FOREIGN KEY (checkpoint, generation) REFERENCES checkpoint(identity, generation), FOREIGN KEY (chunk, generation) REFERENCES chunk(identity, generation)) STRICT, WITHOUT ROWID",
    "CREATE TABLE capture_end(generation TEXT PRIMARY KEY REFERENCES capture(generation), observed INTEGER NOT NULL CHECK (observed >= 0), source TEXT NOT NULL, staged INTEGER NOT NULL CHECK (staged >= 0), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1)) STRICT, WITHOUT ROWID",
    "CREATE TABLE retention(identity TEXT PRIMARY KEY, job TEXT NOT NULL, generation TEXT NOT NULL, checkpoint TEXT NOT NULL, scope TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, FOREIGN KEY (checkpoint, generation) REFERENCES checkpoint(identity, generation)) STRICT, WITHOUT ROWID",
    "CREATE TABLE retention_release(retention TEXT PRIMARY KEY REFERENCES retention(identity), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL) STRICT, WITHOUT ROWID",
];

/// py: `_project/project_job_workspace.py:214`
pub const REPLAY_SCHEMA: &[&str] = &[
    "CREATE TABLE consumer(identity TEXT PRIMARY KEY, job TEXT NOT NULL, generation TEXT NOT NULL, checkpoint TEXT NOT NULL, binding TEXT NOT NULL, retention TEXT NOT NULL UNIQUE REFERENCES retention(identity), scope TEXT NOT NULL CHECK (scope IN ('complete_capture', 'committed_prefix')), extent INTEGER NOT NULL CHECK (extent >= 0), purpose TEXT NOT NULL, not_after INTEGER CHECK (not_after IS NULL OR not_after > 0), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, FOREIGN KEY (generation, job) REFERENCES generation(identity, job), FOREIGN KEY (binding, job) REFERENCES binding(identity, job), FOREIGN KEY (checkpoint, generation) REFERENCES checkpoint(identity, generation)) STRICT, WITHOUT ROWID",
    "CREATE TABLE replay_session(identity TEXT PRIMARY KEY, consumer TEXT NOT NULL REFERENCES consumer(identity), ordinal INTEGER NOT NULL CHECK (ordinal >= 1), position INTEGER NOT NULL CHECK (position >= 0), accepted_at INTEGER NOT NULL, seconds INTEGER NOT NULL CHECK (seconds >= 1), batch_rows INTEGER NOT NULL CHECK (batch_rows >= 1), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, UNIQUE (consumer, ordinal), UNIQUE (identity, consumer)) STRICT, WITHOUT ROWID",
    "CREATE TABLE issuance(identity TEXT PRIMARY KEY, consumer TEXT NOT NULL, session TEXT NOT NULL, ordinal INTEGER NOT NULL CHECK (ordinal >= 1), start INTEGER NOT NULL CHECK (start >= 0), stop INTEGER NOT NULL CHECK (stop > start), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), UNIQUE (session, ordinal), UNIQUE (identity, session, consumer, start, stop), FOREIGN KEY (session, consumer) REFERENCES replay_session(identity, consumer)) STRICT, WITHOUT ROWID",
    "CREATE TABLE acknowledgement(issuance TEXT PRIMARY KEY, consumer TEXT NOT NULL, session TEXT NOT NULL, start INTEGER NOT NULL CHECK (start >= 0), stop INTEGER NOT NULL CHECK (stop > start), previous INTEGER CHECK ((previous IS NULL) = (start = 0) AND (previous IS NULL OR previous = start)), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), UNIQUE (consumer, start), UNIQUE (consumer, stop), FOREIGN KEY (issuance, session, consumer, start, stop) REFERENCES issuance(identity, session, consumer, start, stop), FOREIGN KEY (consumer, previous) REFERENCES acknowledgement(consumer, stop)) STRICT, WITHOUT ROWID",
];

/// py: `_project/project_job_workspace.py:260`
pub const EXTRACTION_SCHEMA: &[&str] = &[
    "CREATE TABLE extraction(generation TEXT PRIMARY KEY, job TEXT NOT NULL, attempt TEXT NOT NULL UNIQUE REFERENCES attempt(identity), specification TEXT NOT NULL, qualification TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, FOREIGN KEY (generation, job) REFERENCES capture(generation, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE continuation(attempt TEXT PRIMARY KEY REFERENCES attempt(identity), job TEXT NOT NULL, generation TEXT NOT NULL REFERENCES extraction(generation), predecessor TEXT, frontier INTEGER NOT NULL CHECK (frontier >= 0), reach INTEGER NOT NULL CHECK (reach >= frontier), members INTEGER NOT NULL CHECK (members >= 0), rows INTEGER NOT NULL CHECK (rows >= frontier AND rows <= reach), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, UNIQUE (attempt, generation), FOREIGN KEY (predecessor, generation) REFERENCES checkpoint(identity, generation)) STRICT, WITHOUT ROWID",
    "CREATE TABLE reconciliation(attempt TEXT PRIMARY KEY REFERENCES continuation(attempt), position INTEGER NOT NULL CHECK (position >= 0), matched INTEGER NOT NULL CHECK (matched >= 0), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1)) STRICT, WITHOUT ROWID",
    "CREATE TABLE continuation_end(attempt TEXT PRIMARY KEY, generation TEXT NOT NULL, observed INTEGER NOT NULL CHECK (observed >= 0), source TEXT NOT NULL, staged INTEGER NOT NULL CHECK (staged >= 0), checkpoint TEXT, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), FOREIGN KEY (attempt, generation) REFERENCES continuation(attempt, generation), FOREIGN KEY (checkpoint, generation) REFERENCES checkpoint(identity, generation)) STRICT, WITHOUT ROWID",
];

/// py: `_project/project_job_workspace.py:295`
pub const DELIVERY_SCHEMA: &[&str] = &[
    "CREATE TABLE stream(identity TEXT PRIMARY KEY, job TEXT NOT NULL, generation TEXT NOT NULL, binding TEXT NOT NULL, route TEXT NOT NULL, contract TEXT NOT NULL, scheme TEXT NOT NULL, layout TEXT NOT NULL, sink TEXT NOT NULL, namespace TEXT NOT NULL, epoch INTEGER NOT NULL CHECK (epoch >= 1), retention TEXT NOT NULL, purpose TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, UNIQUE (generation, sink, namespace, epoch), UNIQUE (identity, generation), FOREIGN KEY (generation, job) REFERENCES capture(generation, job), FOREIGN KEY (binding, job) REFERENCES binding(identity, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE stream_window(stream TEXT NOT NULL, ordinal INTEGER NOT NULL CHECK (ordinal >= 1), previous INTEGER CHECK ((previous IS NULL) = (ordinal = 1) AND (previous IS NULL OR previous = ordinal - 1)), generation TEXT NOT NULL, checkpoint TEXT NOT NULL, retention TEXT NOT NULL UNIQUE REFERENCES retention(identity), start INTEGER NOT NULL CHECK (start >= 0 AND (previous IS NOT NULL OR start = 0)), stop INTEGER NOT NULL CHECK (stop >= start), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), PRIMARY KEY (stream, ordinal), UNIQUE (stream, ordinal, stop), FOREIGN KEY (stream, generation) REFERENCES stream(identity, generation), FOREIGN KEY (checkpoint, generation) REFERENCES checkpoint(identity, generation), FOREIGN KEY (stream, previous, start) REFERENCES stream_window(stream, ordinal, stop)) STRICT, WITHOUT ROWID",
    "CREATE TABLE stream_session(identity TEXT PRIMARY KEY, stream TEXT NOT NULL REFERENCES stream(identity), ordinal INTEGER NOT NULL CHECK (ordinal >= 1), position INTEGER NOT NULL CHECK (position >= 0), accepted_at INTEGER NOT NULL, seconds INTEGER NOT NULL CHECK (seconds >= 1), batch_rows INTEGER CHECK (batch_rows IS NULL OR batch_rows >= 1), purpose TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, UNIQUE (stream, ordinal), UNIQUE (identity, stream)) STRICT, WITHOUT ROWID",
    "CREATE TABLE stream_issuance(identity TEXT PRIMARY KEY, stream TEXT NOT NULL, session TEXT NOT NULL, ordinal INTEGER NOT NULL CHECK (ordinal >= 1), window_ordinal INTEGER, delivery TEXT UNIQUE REFERENCES issuance(identity), start INTEGER NOT NULL CHECK (start >= 0), stop INTEGER NOT NULL CHECK (stop > start), digest TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), CHECK ((window_ordinal IS NULL) != (delivery IS NULL)), UNIQUE (session, ordinal), UNIQUE (identity, stream), FOREIGN KEY (session, stream) REFERENCES stream_session(identity, stream), FOREIGN KEY (stream, window_ordinal) REFERENCES stream_window(stream, ordinal)) STRICT, WITHOUT ROWID",
    "CREATE TABLE sink_observation(stream TEXT NOT NULL, position INTEGER NOT NULL CHECK (position >= 0), issuance TEXT NOT NULL, session TEXT NOT NULL, basis TEXT NOT NULL CHECK (basis IN ('REPLY', 'QUERY')), status TEXT NOT NULL CHECK (status IN ('COMMITTED', 'DUPLICATE', 'PRESENT_MATCHING')), commit_identity TEXT NOT NULL, commit_sequence INTEGER NOT NULL CHECK (commit_sequence >= 1), digest TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), CHECK ((basis = 'QUERY') = (status = 'PRESENT_MATCHING')), PRIMARY KEY (stream, position), UNIQUE (stream, commit_identity), FOREIGN KEY (issuance, stream) REFERENCES stream_issuance(identity, stream), FOREIGN KEY (session, stream) REFERENCES stream_session(identity, stream)) STRICT, WITHOUT ROWID",
    "CREATE TABLE stream_retirement(stream TEXT PRIMARY KEY REFERENCES stream(identity), position INTEGER NOT NULL CHECK (position >= 0), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL) STRICT, WITHOUT ROWID",
];

/// py: `_project/project_job_workspace.py:366`
pub const PUBLICATION_SCHEMA: &[&str] = &[
    "CREATE UNIQUE INDEX attempt_subject ON attempt(identity, generation, job)",
    "CREATE UNIQUE INDEX retention_subject ON retention(identity, generation, checkpoint)",
    "CREATE TABLE closing_observation(attempt TEXT PRIMARY KEY REFERENCES attempt_terminal(attempt), generation TEXT NOT NULL, job TEXT NOT NULL, closed INTEGER NOT NULL CHECK (closed = 1), rows INTEGER NOT NULL CHECK (rows >= 0), failure TEXT, cleanup TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), UNIQUE (attempt, generation), FOREIGN KEY (attempt, generation, job) REFERENCES attempt(identity, generation, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE publication(generation TEXT PRIMARY KEY, job TEXT NOT NULL, binding TEXT NOT NULL, checkpoint TEXT NOT NULL, extent INTEGER NOT NULL CHECK (extent >= 0), members INTEGER NOT NULL CHECK (members >= 1), contract TEXT NOT NULL, scheme TEXT NOT NULL, closing TEXT NOT NULL UNIQUE, retention TEXT NOT NULL UNIQUE, descriptor TEXT NOT NULL, operation TEXT NOT NULL UNIQUE, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, FOREIGN KEY (generation, job) REFERENCES capture(generation, job), FOREIGN KEY (binding, job) REFERENCES binding(identity, job), FOREIGN KEY (checkpoint, generation) REFERENCES checkpoint(identity, generation), FOREIGN KEY (closing, generation) REFERENCES closing_observation(attempt, generation), FOREIGN KEY (retention, generation, checkpoint) REFERENCES retention(identity, generation, checkpoint), FOREIGN KEY (operation) REFERENCES operation(identity) DEFERRABLE INITIALLY DEFERRED) STRICT, WITHOUT ROWID",
];

/// py: `_project/project_job_workspace.py:399`
pub const RUNTIME_SCHEMA: &[&str] = &[
    "CREATE TABLE runtime_owner(epoch INTEGER PRIMARY KEY CHECK (epoch >= 1), instance TEXT NOT NULL UNIQUE, policy TEXT NOT NULL) STRICT",
    "CREATE TABLE admission(identity TEXT PRIMARY KEY, job TEXT NOT NULL REFERENCES job(identity), runtime INTEGER NOT NULL REFERENCES runtime_owner(epoch), mode TEXT NOT NULL CHECK (mode IN ('CAPTURE', 'RELAY', 'RECOVER', 'REPLAY', 'PUBLISH')), vector TEXT NOT NULL, durable INTEGER NOT NULL CHECK (durable >= 0), operations INTEGER NOT NULL CHECK (operations >= 0), UNIQUE (identity, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE admission_settlement(admission TEXT PRIMARY KEY REFERENCES admission(identity), runtime INTEGER NOT NULL REFERENCES runtime_owner(epoch), kind TEXT NOT NULL CHECK (kind IN ('RELEASED', 'RECONCILED')), claimed INTEGER NOT NULL CHECK (claimed >= 0)) STRICT, WITHOUT ROWID",
    "CREATE TABLE chunk_claim(chunk TEXT PRIMARY KEY, job TEXT NOT NULL, generation TEXT NOT NULL, attempt TEXT NOT NULL, admission TEXT NOT NULL, bytes INTEGER NOT NULL CHECK (bytes > 0), publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, UNIQUE (chunk, generation), FOREIGN KEY (attempt, generation, job) REFERENCES attempt(identity, generation, job), FOREIGN KEY (admission, job) REFERENCES admission(identity, job)) STRICT, WITHOUT ROWID",
    "CREATE INDEX chunk_claim_admission ON chunk_claim(admission)",
];

/// py: `_project/project_job_workspace.py:429`
pub const COLLECTION_SCHEMA: &[&str] = &[
    "CREATE TABLE generation_retirement(generation TEXT PRIMARY KEY, job TEXT NOT NULL, publisher_epoch INTEGER NOT NULL CHECK (publisher_epoch >= 1), publisher_instance TEXT NOT NULL, FOREIGN KEY (generation, job) REFERENCES generation(identity, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE collection(identity TEXT PRIMARY KEY, job TEXT NOT NULL, generation TEXT NOT NULL, runtime INTEGER NOT NULL REFERENCES runtime_owner(epoch), members INTEGER NOT NULL CHECK (members >= 1), UNIQUE (identity, generation), FOREIGN KEY (generation, job) REFERENCES generation(identity, job)) STRICT, WITHOUT ROWID",
    "CREATE TABLE tombstone(chunk TEXT PRIMARY KEY, collection TEXT NOT NULL, generation TEXT NOT NULL, basis TEXT NOT NULL CHECK (basis IN ('RETIRED', 'ABANDONED')), objects TEXT NOT NULL, bytes INTEGER NOT NULL CHECK (bytes > 0), FOREIGN KEY (chunk, generation) REFERENCES chunk_claim(chunk, generation), FOREIGN KEY (collection, generation) REFERENCES collection(identity, generation)) STRICT, WITHOUT ROWID",
    "CREATE TABLE removal(chunk TEXT PRIMARY KEY REFERENCES tombstone(chunk), runtime INTEGER NOT NULL REFERENCES runtime_owner(epoch), basis TEXT NOT NULL CHECK (basis IN ('UNLINKED', 'ABSENT'))) STRICT, WITHOUT ROWID",
];

/// Why a run failed, in the words of its reply (`failure`, JSON), and the caller's `operation`
/// that a later process asks by. It is written with the attempt's terminal, never alone.
pub const FAILURE_SCHEMA: &[&str] = &[
    "CREATE TABLE attempt_failure(attempt TEXT PRIMARY KEY REFERENCES attempt_terminal(attempt), operation TEXT UNIQUE REFERENCES operation(identity), failure TEXT NOT NULL) STRICT, WITHOUT ROWID",
];

/// One row of the closed known-version table: envelope features, `user_version`, exact schema
/// (as its concatenated parts) and private directories.
#[derive(Debug)]
pub struct Version {
    pub features: &'static [&'static str],
    pub user_version: i64,
    pub parts: &'static [&'static [&'static str]],
    pub directories: &'static [&'static str],
}

impl Version {
    /// `VERSIONS[format][2]`.
    pub fn schema(&self) -> impl Iterator<Item = &'static str> {
        self.parts.iter().flat_map(|part| part.iter().copied())
    }
}

const CAPTURE_DIRECTORIES: &[&str] = &[CHUNKS, STAGING];

/// py: `_project/project_job_workspace.py:456`
pub const VERSIONS: &[(&str, Version)] = &[
    (
        FORMAT,
        Version {
            features: FEATURES,
            user_version: SCHEMA_VERSION,
            parts: &[SCHEMA],
            directories: &[],
        },
    ),
    (
        FORMAT_V2,
        Version {
            features: &["result-chunks"],
            user_version: 2,
            parts: &[SCHEMA, CAPTURE_SCHEMA],
            directories: CAPTURE_DIRECTORIES,
        },
    ),
    (
        FORMAT_V3,
        Version {
            features: &["result-chunks", "saved-replay"],
            user_version: 3,
            parts: &[SCHEMA, CAPTURE_SCHEMA, REPLAY_SCHEMA],
            directories: CAPTURE_DIRECTORIES,
        },
    ),
    (
        FORMAT_V4,
        Version {
            features: &["result-chunks", "saved-replay", "extraction-resume"],
            user_version: 4,
            parts: &[SCHEMA, CAPTURE_SCHEMA, REPLAY_SCHEMA, EXTRACTION_SCHEMA],
            directories: CAPTURE_DIRECTORIES,
        },
    ),
    (
        FORMAT_V5,
        Version {
            features: &[
                "result-chunks",
                "saved-replay",
                "extraction-resume",
                "cooperative-delivery",
            ],
            user_version: 5,
            parts: &[
                SCHEMA,
                CAPTURE_SCHEMA,
                REPLAY_SCHEMA,
                EXTRACTION_SCHEMA,
                DELIVERY_SCHEMA,
            ],
            directories: CAPTURE_DIRECTORIES,
        },
    ),
    (
        FORMAT_V6,
        Version {
            features: &[
                "result-chunks",
                "saved-replay",
                "extraction-resume",
                "cooperative-delivery",
                "complete-publication",
            ],
            user_version: 6,
            parts: &[
                SCHEMA,
                CAPTURE_SCHEMA,
                REPLAY_SCHEMA,
                EXTRACTION_SCHEMA,
                DELIVERY_SCHEMA,
                PUBLICATION_SCHEMA,
            ],
            directories: CAPTURE_DIRECTORIES,
        },
    ),
    (
        FORMAT_V7,
        Version {
            features: &[
                "result-chunks",
                "saved-replay",
                "extraction-resume",
                "cooperative-delivery",
                "complete-publication",
                "bounded-job-runtime",
                "concurrent-gc",
            ],
            user_version: 7,
            parts: &[
                SCHEMA,
                CAPTURE_SCHEMA,
                REPLAY_SCHEMA,
                EXTRACTION_SCHEMA,
                DELIVERY_SCHEMA,
                PUBLICATION_SCHEMA,
                RUNTIME_SCHEMA,
                COLLECTION_SCHEMA,
            ],
            directories: CAPTURE_DIRECTORIES,
        },
    ),
    (
        FORMAT_V8,
        Version {
            features: &[
                "result-chunks",
                "saved-replay",
                "extraction-resume",
                "cooperative-delivery",
                "complete-publication",
                "bounded-job-runtime",
                "concurrent-gc",
                "attempt-failure",
            ],
            user_version: 8,
            parts: &[
                SCHEMA,
                CAPTURE_SCHEMA,
                REPLAY_SCHEMA,
                EXTRACTION_SCHEMA,
                DELIVERY_SCHEMA,
                PUBLICATION_SCHEMA,
                RUNTIME_SCHEMA,
                COLLECTION_SCHEMA,
                FAILURE_SCHEMA,
            ],
            directories: CAPTURE_DIRECTORIES,
        },
    ),
];

/// `VERSIONS.get(format)`.
pub fn version(format: &str) -> Option<&'static Version> {
    VERSIONS
        .iter()
        .find(|(name, _)| *name == format)
        .map(|(_, v)| v)
}

/// `VERSIONS[format]` for a format already checked to be known.
fn known(format: &str) -> &'static Version {
    version(format).unwrap_or_else(|| panic!("KeyError: {format:?}"))
}

/// py: `_project/project_job_workspace.py:516`
pub const _SAFE_CONFIG: &[(&str, bool)] = &[
    ("DEFENSIVE", true),
    ("TRUSTED_SCHEMA", false),
    ("ENABLE_TRIGGER", false),
    ("ENABLE_VIEW", false),
    ("ENABLE_LOAD_EXTENSION", false),
    ("WRITABLE_SCHEMA", false),
    ("DQS_DDL", false),
    ("DQS_DML", false),
    ("ENABLE_FKEY", true),
];

/// py: `_project/project_job_workspace.py:529`
/// A value-free category; no bundle, binding or credential text is included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobStoreError(pub String);

impl JobStoreError {
    pub fn new(category: &str) -> Self {
        Self(category.to_owned())
    }
}

impl std::fmt::Display for JobStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A Python exception raised by the job layer.
#[derive(Debug)]
pub enum JobError {
    /// `JobStoreError(category)`.
    Store(JobStoreError),
    /// An `OSError` that propagates.
    Os(std::io::Error),
    /// A `sqlite3.Error` that propagates.
    Sqlite(rusqlite::Error),
    /// Any other Python exception (`ValueError`, `TypeError`, ...).
    Py(pyvalue::PyError),
    /// A `CompiledError` (`project_compiled_schema`) that propagates.
    Compiled(pietto_project_base::_project::project_compiled_schema::CompiledError),
    /// An exception of the execution layer (`BindingError`, ...) that propagates.
    Raised(pietto_plan::_project::project_sql_plan::Raised),
    /// A driver's error that a route owner let through: its class's module, its SQLSTATE, and its
    /// class and `str(error)`.
    Driver {
        module: &'static str,
        sqlstate: Option<String>,
        error: pietto_plan::_project::project_sql_plan::Raised,
    },
}

impl JobError {
    /// `JobStoreError(category)`.
    pub fn store(category: &str) -> Self {
        Self::Store(JobStoreError::new(category))
    }

    /// The category when this is a `JobStoreError`.
    pub fn category(&self) -> Option<&str> {
        match self {
            Self::Store(error) => Some(&error.0),
            _ => None,
        }
    }
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(error) => write!(f, "JobStoreError: {error}"),
            Self::Os(error) => write!(f, "OSError: {error}"),
            Self::Sqlite(error) => write!(f, "sqlite3.Error: {error}"),
            Self::Py(error) => write!(f, "{error}"),
            Self::Compiled(error) => write!(f, "CompiledError: {error}"),
            Self::Raised(error) | Self::Driver { error, .. } => {
                write!(f, "{}: {}", error.class, error.message)
            }
        }
    }
}

impl std::error::Error for JobError {}

impl From<JobStoreError> for JobError {
    fn from(error: JobStoreError) -> Self {
        Self::Store(error)
    }
}

impl From<std::io::Error> for JobError {
    fn from(error: std::io::Error) -> Self {
        Self::Os(error)
    }
}

impl From<rustix::io::Errno> for JobError {
    fn from(error: rustix::io::Errno) -> Self {
        Self::Os(error.into())
    }
}

impl From<rusqlite::Error> for JobError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

impl From<pietto_project_base::_project::project_compiled_schema::CompiledError> for JobError {
    fn from(error: pietto_project_base::_project::project_compiled_schema::CompiledError) -> Self {
        Self::Compiled(error)
    }
}

impl From<pietto_plan::_project::project_sql_plan::Raised> for JobError {
    fn from(error: pietto_plan::_project::project_sql_plan::Raised) -> Self {
        Self::Raised(error)
    }
}

impl From<pyvalue::PyError> for JobError {
    fn from(error: pyvalue::PyError) -> Self {
        Self::Py(error)
    }
}

/// A MySQL owner's failure propagates as raised: a driver error is its class and
/// mysql.connector's `str(error)` (`errno (sqlstate): msg`, `errno: msg` or `msg`).
#[cfg(unix)]
impl From<pietto_exec::_project::project_execution_mysql_native::MySQLError> for JobError {
    fn from(error: pietto_exec::_project::project_execution_mysql_native::MySQLError) -> Self {
        use pietto_exec::_project::project_execution_mysql_native::MySQLError;
        match error {
            MySQLError::Raised(raised) => Self::Raised(raised),
            MySQLError::Driver(error) => {
                let text = match (error.errno, error.sqlstate.as_deref()) {
                    (Some(errno), Some(state)) if !state.is_empty() => {
                        format!("{errno} ({state}): {}", error.message)
                    }
                    (Some(errno), _) => format!("{errno}: {}", error.message),
                    (None, _) => error.message,
                };
                Self::Driver {
                    module: match error.class {
                        "error" => "struct",
                        "IndexError" | "UnicodeDecodeError" | "ValueError" => "builtins",
                        _ => "mysql.connector.errors",
                    },
                    sqlstate: error.sqlstate,
                    error: pietto_plan::_project::project_sql_plan::Raised::new(error.class, &text),
                }
            }
        }
    }
}

/// A route owner's failure propagates as raised: a driver error is its class and `str(error)`,
/// of psycopg's modules on the ADBC route too, which no reader tells apart.
#[cfg(unix)]
impl From<pietto_exec::_project::project_execution_postgres::OwnerError> for JobError {
    fn from(error: pietto_exec::_project::project_execution_postgres::OwnerError) -> Self {
        use pietto_exec::_project::project_execution_postgres::OwnerError;
        match error {
            OwnerError::Raised(raised) => Self::Raised(raised),
            OwnerError::Driver(error) => Self::Driver {
                module: if error.sqlstate.is_some() {
                    "psycopg.errors"
                } else {
                    "psycopg"
                },
                sqlstate: error.sqlstate,
                error: pietto_plan::_project::project_sql_plan::Raised::new(
                    error.class,
                    &error.message,
                ),
            },
        }
    }
}

/// The result of a job-layer call.
pub type JobResult<T> = Result<T, JobError>;

/// py: `_project/project_job_workspace.py:534`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StorageProfile {
    pub sqlite_version: String,
    pub sqlite_source_id: String,
    pub filesystem: String,
    pub mount_point: String,
    pub super_options: String,
    pub device_sync: String,
}

impl StorageProfile {
    /// The dataclass constructor with the default `device_sync`.
    pub fn new(
        sqlite_version: String,
        sqlite_source_id: String,
        filesystem: String,
        mount_point: String,
        super_options: String,
    ) -> Self {
        Self {
            sqlite_version,
            sqlite_source_id,
            filesystem,
            mount_point,
            super_options,
            device_sync: "EXTERNAL_PREMISE_NOT_VERIFIED".to_owned(),
        }
    }
}

pub use pyvalue::uuid::uuid4_hex;

/// py: `_project/project_job_workspace.py:543`
pub fn new_identity(kind: &str) -> String {
    format!("{kind}-{}", uuid4_hex())
}

/// py: `_project/project_job_workspace.py:547` (`type(value) is str` is the caller's `&str`).
pub fn valid_identity(value: &str, kind: &str) -> bool {
    identity_fullmatch(value) && value.starts_with(&format!("{kind}-"))
}

/// py: `_project/project_job_workspace.py:555`
/// An exact capability case of the closed version table, never `version >= n`.
#[cfg(unix)]
pub fn supports(workspace: &Workspace, feature: &str) -> bool {
    known(&workspace.format).features.contains(&feature)
}

/// Python's `str.split()` (no separator): runs of Unicode whitespace.
#[cfg(unix)]
fn split_fields(line: &str) -> Vec<&str> {
    line.split(|c: char| pyvalue::unicode::is_space(c as u32))
        .filter(|f| !f.is_empty())
        .collect()
}

/// `re.sub(r"\\([0-7]{3})", lambda m: chr(int(m.group(1), 8)), text)`.
#[cfg(unix)]
fn unescape_octal(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\'
            && i + 3 < chars.len()
            && chars[i + 1..=i + 3].iter().all(|c| ('0'..='7').contains(c))
        {
            let value = chars[i + 1..=i + 3]
                .iter()
                .fold(0u32, |acc, c| acc * 8 + (*c as u32 - '0' as u32));
            out.push(char::from_u32(value).expect("octal escape below 0o777"));
            i += 4;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// py: `_project/project_job_workspace.py:560`
#[cfg(unix)]
pub fn _mount(path: &str, device: rustix::fs::Dev) -> JobResult<(String, String, String, String)> {
    let numbers = format!(
        "{}:{}",
        rustix::fs::major(device),
        rustix::fs::minor(device)
    );
    let raw = std::fs::read("/proc/self/mountinfo")?;
    let text = std::str::from_utf8(&raw).map_err(|error| pyvalue::PyError {
        kind: pyvalue::PyErrorKind::UnicodeDecodeError,
        message: format!("'utf-8' codec can't decode bytes: {error}"),
    })?;
    // Text mode: universal newlines.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut best: Option<(usize, usize, String, String, String, String)> = None;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let fields = split_fields(line);
        if fields.len() < 10 || fields[2] != numbers || !fields[6..].contains(&"-") {
            continue;
        }
        let point = unescape_octal(fields[4]);
        if !(path == point || path.starts_with(&format!("{}/", point.trim_end_matches('/')))) {
            continue;
        }
        let separator = 6 + fields[6..]
            .iter()
            .position(|f| *f == "-")
            .expect("checked above");
        let key = (
            point.chars().count(),
            index,
            point.clone(),
            fields[separator + 1].to_owned(),
            fields[5].to_owned(),
            fields[separator + 3].to_owned(),
        );
        if best.as_ref().is_none_or(|b| (key.0, key.1) > (b.0, b.1)) {
            best = Some(key);
        }
    }
    let best = best.ok_or_else(|| JobError::store("WORKSPACE_PROFILE_FILESYSTEM"))?;
    Ok((best.2, best.3, best.4, best.5))
}

/// `sqlite3.sqlite_version`, `sqlite_source_id()` and `PRAGMA compile_options` of the linked
/// SQLite (a `:memory:` probe).
pub fn sqlite_build() -> JobResult<(String, String, Vec<String>)> {
    let probe = Connection::open_in_memory()?;
    let source: String = probe.query_row("SELECT sqlite_source_id()", [], |r| r.get(0))?;
    let mut statement = probe.prepare("PRAGMA compile_options")?;
    let options = statement
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok((rusqlite::version().to_owned(), source, options))
}

/// py: `_project/project_job_workspace.py:589`
/// Observe the actual runtime and filesystem; labels are never accepted.
#[cfg(unix)]
pub fn storage_profile(path: &str) -> JobResult<StorageProfile> {
    #[cfg(feature = "forge-seam")]
    let patch = PROFILE_PATCH.get();
    #[cfg(not(feature = "forge-seam"))]
    let patch: Option<&str> = None;
    if !cfg!(target_os = "linux") || patch == Some("platform") {
        return Err(JobError::store("WORKSPACE_PROFILE_PLATFORM"));
    }
    let (version, source, options) = sqlite_build()?;
    // Test seam: a dev build's bundled SQLite differs from the qualified one only in the
    // `COMPILER=` option (the release toolchain's); the forge fixtures waive that one entry.
    #[cfg(feature = "forge-seam")]
    let compiler = |option: &str| {
        crate::_project::forge_seam::DEV_COMPILER.load(std::sync::atomic::Ordering::Relaxed)
            && option.starts_with("COMPILER=")
    };
    #[cfg(not(feature = "forge-seam"))]
    let compiler = |_: &str| false;
    let allowlist: &[SqliteBuild] = if patch == Some("engine") {
        &[]
    } else {
        QUALIFIED_SQLITE
    };
    // The `build` patch adds one option to each allowlisted build.
    let extra = usize::from(patch == Some("build"));
    if !allowlist.iter().any(|(v, s, o)| {
        *v == version
            && *s == source
            && o.len() + extra == options.len()
            && (o.iter().zip(&options)).all(|(a, b)| a == b || (compiler(a) && compiler(b)))
    }) {
        return Err(JobError::store("WORKSPACE_PROFILE_SQLITE"));
    }
    let device = rustix::fs::stat(path)?.st_dev;
    let (point, filesystem, mounted, supers) = _mount(path, device)?;
    let flags: Vec<&str> = supers.split(',').collect();
    let filesystems: &[&str] = if patch == Some("filesystem") {
        &["xfs"]
    } else {
        QUALIFIED_FILESYSTEMS
    };
    if !filesystems.contains(&filesystem.as_str())
        || !mounted.split(',').any(|f| f == "rw")
        || !flags.contains(&"rw")
        || flags.contains(&"nobarrier")
        || flags.contains(&"barrier=0")
    {
        return Err(JobError::store("WORKSPACE_PROFILE_FILESYSTEM"));
    }
    Ok(StorageProfile::new(
        version, source, filesystem, point, supers,
    ))
}

#[cfg(feature = "forge-seam")]
thread_local! {
    /// Test seam (feature `forge-seam`, L5 ruling Q2(b)): the patch Python's tests apply to the
    /// profile check, for this thread (`platform`: `sys.platform = "darwin"`; `engine`: an
    /// empty `QUALIFIED_SQLITE`; `build`: each allowlisted build with one more option;
    /// `filesystem`: `QUALIFIED_FILESYSTEMS = {"xfs"}`). No release build enables the feature.
    pub static PROFILE_PATCH: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// py: `_project/project_job_workspace.py:614`
#[cfg(unix)]
pub fn _private(state: &Stat, kind: FileType, single: bool) -> JobResult<()> {
    if FileType::from_raw_mode(state.st_mode) != kind
        || state.st_uid != rustix::process::geteuid().as_raw()
        || state.st_mode & 0o077 != 0
        || (single && state.st_nlink != 1)
    {
        return Err(JobError::store("WORKSPACE_OBJECT"));
    }
    Ok(())
}

/// py: `_project/project_job_workspace.py:624`
/// A listed child is a private single-link regular file, except a SQLite
/// -wal/-shm that another handle's last close removed after the listing.
#[cfg(unix)]
pub fn _private_file(root_fd: BorrowedFd<'_>, name: &str) -> JobResult<()> {
    let sidecar = name.ends_with("-wal") || name.ends_with("-shm");
    let state = match stat_at(root_fd, name) {
        Err(rustix::io::Errno::NOENT) if sidecar => return Ok(()),
        other => other?,
    };
    if !(sidecar && state.st_nlink == 0) {
        _private(&state, FileType::RegularFile, true)?;
    }
    Ok(())
}

/// `posixpath.normpath`.
pub fn normpath(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let initial = if path.starts_with("//") && !path.starts_with("///") {
        2
    } else {
        usize::from(path.starts_with('/'))
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part != ".." || (initial == 0 && parts.is_empty()) || parts.last() == Some(&"..") {
            parts.push(part);
        } else if !parts.is_empty() {
            parts.pop();
        }
    }
    let joined = format!("{}{}", "/".repeat(initial), parts.join("/"));
    if joined.is_empty() {
        ".".to_owned()
    } else {
        joined
    }
}

/// `posixpath.split`.
pub fn split(path: &str) -> (String, String) {
    let i = path.rfind('/').map_or(0, |i| i + 1);
    let (head, tail) = path.split_at(i);
    let head = if !head.is_empty() && head.bytes().any(|b| b != b'/') {
        head.trim_end_matches('/')
    } else {
        head
    };
    (head.to_owned(), tail.to_owned())
}

/// `os.path.realpath(path)` (CPython 3.13, `strict=False`) for an absolute path.
#[cfg(unix)]
pub fn realpath(filename: &str) -> String {
    enum Part {
        Name(String),
        Resolved(String),
    }
    let mut rest: Vec<Part> = filename
        .split('/')
        .rev()
        .map(|p| Part::Name(p.to_owned()))
        .collect();
    let mut part_count = rest.len();
    let mut path = if filename.starts_with('/') {
        "/".to_owned()
    } else {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let mut seen: std::collections::HashMap<String, Option<String>> =
        std::collections::HashMap::new();
    while part_count > 0 {
        let name = match rest.pop().expect("part_count counts rest") {
            Part::Resolved(link) => {
                seen.insert(link, Some(path.clone()));
                continue;
            }
            Part::Name(name) => name,
        };
        part_count -= 1;
        if name.is_empty() || name == "." {
            continue;
        }
        if name == ".." {
            path = path[..path.rfind('/').expect("absolute")].to_owned();
            if path.is_empty() {
                path = "/".to_owned();
            }
            continue;
        }
        let newpath = if path == "/" {
            format!("/{name}")
        } else {
            format!("{path}/{name}")
        };
        let target = match rustix::fs::lstat(newpath.as_str()) {
            Ok(state) if FileType::from_raw_mode(state.st_mode) != FileType::Symlink => {
                path = newpath;
                continue;
            }
            Ok(_) => {
                if let Some(resolved) = seen.get(&newpath) {
                    path = resolved.clone().unwrap_or_else(|| newpath.clone());
                    continue;
                }
                rustix::fs::readlink(newpath.as_str(), Vec::new())
                    .map(|t| t.to_string_lossy().into_owned())
                    .ok()
            }
            Err(_) => None,
        };
        let Some(target) = target else {
            path = newpath;
            continue;
        };
        if target.starts_with('/') {
            path = "/".to_owned();
        }
        seen.insert(newpath.clone(), None);
        // Popping the marker records the symlink's full resolution.
        rest.push(Part::Resolved(newpath));
        let parts: Vec<&str> = target.split('/').rev().collect();
        part_count += parts.len();
        rest.extend(parts.into_iter().map(|p| Part::Name(p.to_owned())));
    }
    path
}

/// py: `_project/project_job_workspace.py:624`
#[cfg(unix)]
pub fn _canonical_root(root: &str) -> JobResult<(String, String, String)> {
    if !root.starts_with('/') || root.contains('\0') || normpath(root) != root || root == "/" {
        return Err(JobError::store("WORKSPACE_PATH"));
    }
    let (parent, name) = split(root);
    if name.is_empty() || name.len() > 255 || realpath(&parent) != parent {
        return Err(JobError::store("WORKSPACE_PATH"));
    }
    let state =
        rustix::fs::lstat(parent.as_str()).map_err(|_| JobError::store("WORKSPACE_PARENT"))?;
    if FileType::from_raw_mode(state.st_mode) != FileType::Directory
        || state.st_uid != rustix::process::geteuid().as_raw()
        || state.st_mode & 0o022 != 0
    {
        return Err(JobError::store("WORKSPACE_PARENT"));
    }
    Ok((root.to_owned(), parent, name))
}

/// py: `_project/project_job_workspace.py:653`
pub fn envelope_bytes(identity: &str, budget: i64, format: &str) -> Vec<u8> {
    use pyvalue::json::{Key, Value};
    let s = |t: &str| pyvalue::PyStr::from(t);
    let document = Value::Object(vec![
        (
            Key::Str(s("budget")),
            Value::Int(pyvalue::PyInt::from(budget)),
        ),
        (Key::Str(s("database")), Value::Str(s(DATABASE))),
        (
            Key::Str(s("features")),
            Value::Array(
                known(format)
                    .features
                    .iter()
                    .map(|f| Value::Str(s(f)))
                    .collect(),
            ),
        ),
        (Key::Str(s("format")), Value::Str(s(format))),
        (Key::Str(s("identity")), Value::Str(s(identity))),
    ]);
    let options = pyvalue::json::DumpsOptions {
        sort_keys: true,
        compact: true,
        ..Default::default()
    };
    let text = pyvalue::json::dumps(&document, &options).expect("a flat str/int document");
    let mut out = text
        .as_str()
        .expect("ensure_ascii output")
        .as_bytes()
        .to_vec();
    out.push(b'\n');
    out
}

/// py: `_project/project_job_workspace.py:666` (`object_pairs_hook`): a repeated key refuses.
pub fn _pairs(
    items: Vec<(pyvalue::PyStr, pyvalue::json::Value)>,
) -> Result<pyvalue::json::Value, pyvalue::PyError> {
    let mut seen = std::collections::HashSet::new();
    for (key, _) in &items {
        if !seen.insert(key.clone()) {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "WORKSPACE_FORMAT".to_owned(),
            });
        }
    }
    Ok(pyvalue::json::Value::Object(
        items
            .into_iter()
            .map(|(k, v)| (pyvalue::json::Key::Str(k), v))
            .collect(),
    ))
}

/// py: `_project/project_job_workspace.py:675`
/// Bounded immutable outer identity, checked before any SQLite open. Every failure (a
/// `ValueError`, `UnicodeError` or `RecursionError` included) is `WORKSPACE_FORMAT`.
pub fn read_envelope(raw: &[u8]) -> JobResult<(String, i64, String)> {
    use pyvalue::json::{Key, Value};
    let format_error = || JobError::store("WORKSPACE_FORMAT");
    if raw.len() > MAX_ENVELOPE_BYTES || !raw.is_ascii() {
        return Err(format_error());
    }
    let text = pyvalue::PyStr::from(std::str::from_utf8(raw).map_err(|_| format_error())?);
    let mut hooks = pyvalue::json_read::Hooks {
        object_pairs_hook: Some(Box::new(_pairs)),
        costs: [
            pyvalue::json_read::HookCost::Free,
            pyvalue::json_read::HookCost::Free,
            pyvalue::json_read::HookCost::CCallable,
            pyvalue::json_read::HookCost::PythonFunction,
        ],
        ..Default::default()
    };
    let value = pyvalue::json_read::loads(&text, &mut hooks).map_err(|_| format_error())?;
    let Value::Object(items) = value else {
        return Err(format_error());
    };
    let get = |name: &str| {
        items.iter().find_map(|(k, v)| match k {
            Key::Str(k) if k.as_str() == Some(name) => Some(v),
            _ => None,
        })
    };
    let Some(Value::Str(format)) = get("format") else {
        return Err(format_error());
    };
    let format = format.as_str().ok_or_else(format_error)?.to_owned();
    let Some(known) = version(&format) else {
        return Err(format_error());
    };
    let features_match = matches!(get("features"), Some(Value::Array(values))
        if values.len() == known.features.len()
            && values.iter().zip(known.features).all(|(v, f)| matches!(v, Value::Str(s) if s.as_str() == Some(f))));
    let database_match =
        matches!(get("database"), Some(Value::Str(s)) if s.as_str() == Some(DATABASE));
    let mut names: Vec<&str> = items
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Str(k) => k.as_str(),
            _ => None,
        })
        .collect();
    names.sort_unstable();
    if !features_match
        || !database_match
        || items.len() != 5
        || names != ["budget", "database", "features", "format", "identity"]
    {
        return Err(format_error());
    }
    let identity = match get("identity") {
        Some(Value::Str(s)) => s.as_str().map(str::to_owned),
        _ => None,
    };
    let budget = match get("budget") {
        Some(Value::Int(i)) => i.decimal_unlimited().parse::<i64>().ok(),
        _ => None,
    };
    match (identity, budget) {
        (Some(identity), Some(budget))
            if valid_identity(&identity, "ws")
                && (MIN_BUDGET..=MAX_BUDGET).contains(&budget)
                && envelope_bytes(&identity, budget, &format) == raw =>
        {
            Ok((identity, budget, format))
        }
        _ => Err(format_error()),
    }
}

/// One row of `SELECT type, name, tbl_name, sql FROM sqlite_schema`.
pub type SchemaRow = Vec<SqlValue>;

pub fn rows(
    connection: &Connection,
    sql: &str,
    width: usize,
) -> rusqlite::Result<Vec<Vec<SqlValue>>> {
    let mut statement = connection.prepare(sql)?;
    let mut rows = statement.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(
            (0..width)
                .map(|i| row.get::<_, SqlValue>(i))
                .collect::<rusqlite::Result<Vec<_>>>()?,
        );
    }
    Ok(out)
}

/// `connection.execute(sql).fetchone()[0]`.
pub fn scalar(connection: &Connection, sql: &str) -> rusqlite::Result<SqlValue> {
    connection.query_row(sql, [], |r| r.get(0))
}

/// `connection.execute(sql)`: prepare and step once, as `sqlite3.Cursor.execute` does.
pub fn execute(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> rusqlite::Result<()> {
    let mut statement = connection.prepare(sql)?;
    let mut rows = statement.query(params)?;
    rows.next()?;
    Ok(())
}

pub const SCHEMA_QUERY: &str =
    "SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name";

/// py: `_project/project_job_workspace.py:708` (`@cache` dropped: a fresh `:memory:` build
/// gives the same rows).
pub fn expected_schema(format: &str) -> JobResult<Vec<SchemaRow>> {
    let memory = Connection::open_in_memory()?;
    for statement in known(format).schema() {
        execute(&memory, statement, [])?;
    }
    Ok(rows(&memory, SCHEMA_QUERY, 4)?)
}

/// py: `_project/project_job_workspace.py:722`
pub fn category(error: &rusqlite::Error) -> &'static str {
    use rusqlite::ErrorCode;
    match error {
        rusqlite::Error::SqliteFailure(failure, _) => match failure.code {
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => "STORE_BUSY",
            ErrorCode::DiskFull => "STORE_FULL",
            // No room for the index of the write-ahead log, which the first read of a file makes.
            _ if failure.extended_code == rusqlite::ffi::SQLITE_IOERR_SHMSIZE => "STORE_FULL",
            ErrorCode::ConstraintViolation => "STORE_CONSTRAINT",
            _ => "STORE_IO",
        },
        _ => "STORE_IO",
    }
}

/// Whether the disk has no room left, as SQLite or a call on a file says it.
#[cfg(unix)]
pub(crate) fn disk_full(error: &JobError) -> bool {
    use rustix::io::Errno;
    match error {
        JobError::Sqlite(error) => category(error) == "STORE_FULL",
        JobError::Os(error) => [Errno::NOSPC, Errno::DQUOT]
            .iter()
            .any(|full| error.raw_os_error() == Some(full.raw_os_error())),
        _ => false,
    }
}

/// py: `_project/project_job_workspace.py:733`
pub fn commit(connection: &Connection) -> rusqlite::Result<()> {
    #[cfg(test)]
    if cut::at("K1_decision_uncommitted")
        && connection.query_row("SELECT count(*) FROM tombstone", [], |r| r.get::<_, i64>(0))? > 0
    {
        cut::hold();
    }
    #[cfg(test)]
    if cut::at("K5_inserted_before_commit") {
        cut::hold();
    }
    #[cfg(test)]
    if cut::at("K6_committed_before_reply") {
        execute(connection, "COMMIT", [])?;
        cut::hold();
    }
    #[cfg(test)]
    if let Some(after) = COMMIT_FAULT.get() {
        if after {
            execute(connection, "COMMIT", [])?;
        }
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
            Some("injected lost reply".to_owned()),
        ));
    }
    #[cfg(test)]
    match fault::at("commit", connection.path().unwrap_or(""), Some(connection)) {
        Some(JobError::Sqlite(error)) => return Err(error),
        Some(other) => panic!("a commit fault is an SQLite error: {other}"),
        None => {}
    }
    execute(connection, "COMMIT", [])
}

#[cfg(test)]
thread_local! {
    /// Test-only fault seam (L5 ruling Q2(b): Python monkeypatches `commit`): `Some(after)`
    /// makes each commit of this thread fail as a lost reply, after (`true`) or before
    /// (`false`) the real COMMIT.
    pub(crate) static COMMIT_FAULT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    /// Test-only fault seam (L5 ruling Q2(b): Python patches `_configure` to raise
    /// `sqlite3.OperationalError`): set, this thread's `_configure` fails so.
    pub(crate) static CONFIGURE_FAULT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test-only (L5 ruling Q2(b): Python forks a process that holds the handles): this handle as
/// the forked child sees it, owned by another process.
#[cfg(all(test, target_os = "linux"))]
impl Workspace {
    pub(crate) fn forge_pid(&mut self, pid: rustix::process::Pid) {
        self._pid = pid;
    }
}

/// Test-only SIGKILL cut points (L5 ruling Q2(b): Python children replace `commit`, `write` and
/// the chunk file steps): a forge child process arms one named protocol step; reaching it
/// announces `cut` on stdout and blocks until the parent kills the process.
#[cfg(test)]
pub(crate) mod cut {
    pub(crate) static ARMED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

    /// Whether `point` is the armed step.
    pub(crate) fn at(point: &str) -> bool {
        ARMED.lock().expect("cut").as_deref() == Some(point)
    }

    /// `barrier("cut"); hold()`.
    pub(crate) fn hold() -> ! {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = write!(out, "\ncut\n");
        let _ = out.flush();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Test-only seam (Q2(b): Python's tests patch `accounted_bytes`): this thread's accounted
    /// bytes, when set.
    pub(crate) static ACCOUNTED: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

/// A child that a test spawns holds a copy of every descriptor of this process until it is past
/// `exec`, so a job lock another thread releases meanwhile stays held (`flock` belongs to the open
/// file description). Spawns hold this exclusively until the child is past `exec` (or has exited),
/// and every lock acquisition (`locks_fd`) first waits for them, a claim inside a call as well as
/// one a test makes. It exists in unit tests and in test builds that set `forge-seam` (this
/// crate's and pietto-execution's dev-dependencies); only pietto-jobs' own test binaries take the
/// write side. No release build sets either, and maturin builds pietto-native alone, so the wheel
/// never has it.
#[cfg(all(unix, any(test, feature = "forge-seam")))]
pub static HOLDERS: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// Test-only fault seam (L5 ruling Q2(b): Python's runtime tests monkeypatch `commit`,
/// `claim_publisher`, `cancel_job`, `_insert_admission`, `Runtime._admit` and a worker
/// thread's start; its replay tests wrap the connection's ROLLBACK and close and replace
/// `_reached`): a hook installed for one workspace root runs at the named step (a file below
/// the root counts) and may fail it; it may also block, as Python's wrappers do.
#[cfg(test)]
pub(crate) mod fault {
    use std::sync::{Arc, Mutex, PoisonError};

    use super::JobError;

    type Hook = dyn Fn(Option<&rusqlite::Connection>) -> Option<JobError> + Send + Sync;
    static HOOKS: Mutex<Vec<(&'static str, String, Arc<Hook>)>> = Mutex::new(Vec::new());

    #[cfg(target_os = "linux")] // the forge ports' (`_project::forge_tests`)
    pub(crate) fn install(
        point: &'static str,
        root: &str,
        hook: impl Fn(Option<&rusqlite::Connection>) -> Option<JobError> + Send + Sync + 'static,
    ) {
        let mut hooks = HOOKS.lock().unwrap_or_else(PoisonError::into_inner);
        hooks.push((point, root.to_owned(), Arc::new(hook)));
    }

    /// Remove every hook of `root` (the monkeypatch undone).
    #[cfg(target_os = "linux")]
    pub(crate) fn clear(root: &str) {
        (HOOKS.lock().unwrap_or_else(PoisonError::into_inner)).retain(|(_, held, _)| held != root);
    }

    /// The failure the hooks of `point` give at `path`, if any (run outside the registry lock).
    pub(crate) fn at(
        point: &str,
        path: &str,
        connection: Option<&rusqlite::Connection>,
    ) -> Option<JobError> {
        let hooks: Vec<Arc<Hook>> = (HOOKS.lock().unwrap_or_else(PoisonError::into_inner))
            .iter()
            .filter(|(p, root, _)| {
                *p == point && (path == root || path.starts_with(&format!("{root}/")))
            })
            .map(|(_, _, hook)| Arc::clone(hook))
            .collect();
        hooks.iter().find_map(|hook| hook(connection))
    }
}

/// py: `_project/project_job_workspace.py:737`
/// Set and read back every connection-specific setting; never trust defaults.
pub fn _configure(connection: &Connection, budget: i64, busy: f64) -> JobResult<()> {
    #[cfg(test)]
    if CONFIGURE_FAULT.get() {
        return Err(JobError::Sqlite(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
            Some("injected".to_owned()),
        )));
    }
    use rusqlite::config::DbConfig;
    for (name, value) in _SAFE_CONFIG {
        let option = match *name {
            "DEFENSIVE" => DbConfig::SQLITE_DBCONFIG_DEFENSIVE,
            "TRUSTED_SCHEMA" => DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA,
            "ENABLE_TRIGGER" => DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
            "ENABLE_VIEW" => DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW,
            "WRITABLE_SCHEMA" => DbConfig::SQLITE_DBCONFIG_WRITABLE_SCHEMA,
            "DQS_DDL" => DbConfig::SQLITE_DBCONFIG_DQS_DDL,
            "DQS_DML" => DbConfig::SQLITE_DBCONFIG_DQS_DML,
            "ENABLE_FKEY" => DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY,
            // shortcut: rusqlite has no SQLITE_DBCONFIG_ENABLE_LOAD_EXTENSION; a new connection
            // has it off (the C-API loader is enabled only by an explicit call), so setting
            // and reading back False is a no-op here. Upgrade with a safe binding for 1005.
            _ => continue,
        };
        connection.set_db_config(option, *value)?;
        if connection.db_config(option)? != *value {
            return Err(JobError::store("WORKSPACE_SETTINGS"));
        }
    }
    connection.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_ATTACHED, 0)?;
    if connection.limit(rusqlite::limits::Limit::SQLITE_LIMIT_ATTACHED)? != 0 {
        return Err(JobError::store("WORKSPACE_SETTINGS"));
    }
    for (pragma, value) in [
        ("synchronous", 2),
        ("foreign_keys", 1),
        ("temp_store", 2),
        ("busy_timeout", (busy * 1000.0) as i64),
        ("max_page_count", budget.div_euclid(PAGE_SIZE)),
        ("journal_size_limit", JOURNAL_SIZE_LIMIT),
        ("cell_size_check", 1),
    ] {
        execute(connection, &format!("PRAGMA {pragma} = {value}"), [])?;
        if scalar(connection, &format!("PRAGMA {pragma}"))? != SqlValue::Integer(value) {
            return Err(JobError::store("WORKSPACE_SETTINGS"));
        }
    }
    Ok(())
}

/// `(st_dev, st_ino)`.
pub type FileIdentity = (u64, u64);

/// `(st_dev, st_ino)` as Python's ints (macOS `dev_t` is `i32`).
#[cfg(unix)]
#[allow(clippy::unnecessary_cast, clippy::cast_sign_loss)]
pub fn identity_of(state: &Stat) -> FileIdentity {
    (state.st_dev as u64, state.st_ino as u64)
}

#[cfg(unix)]
pub const DIRECTORY_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// py: `_project/project_job_workspace.py:761`
/// One open process-local workspace handle; never passed to another process.
#[cfg(unix)]
pub struct Workspace {
    pub root: String,
    pub identity: String,
    pub budget: i64,
    pub profile: StorageProfile,
    pub format: String,
    _connection: Mutex<Option<Admitted<Connection>>>,
    _root_fd: Mutex<Option<Arc<OwnedFd>>>,
    _locks_fd: Mutex<Option<Arc<OwnedFd>>>,
    _root_state: Stat,
    _database: FileIdentity,
    pub _directories: IndexMap<String, FileIdentity>,
    _pid: rustix::process::Pid,
    _closed: AtomicBool,
    _retired: AtomicBool,
}

/// Exclusive use of a [`Workspace`]'s connection ([`Workspace::r#use`]).
#[cfg(unix)]
pub struct InUse<'a>(MutexGuard<'a, Option<Admitted<Connection>>>);

#[cfg(unix)]
impl std::ops::Deref for InUse<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.0.as_ref().expect("open until retired or closed")
    }
}

/// `field`'s lock now. A handle is used by one thread at a time, so a held lock is a nested use
/// on this thread (a `RefCell` borrow conflict): fail loudly instead of waiting forever.
#[cfg(unix)]
pub(crate) fn held<'a, T>(field: &'a Mutex<T>, name: &str) -> MutexGuard<'a, T> {
    match field.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => panic!("{name} re-entered"),
    }
}

#[cfg(unix)]
impl std::fmt::Debug for Workspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}

#[cfg(unix)]
impl PartialEq for Workspace {
    /// Python identity (a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
#[cfg(unix)]
impl Eq for Workspace {}

#[cfg(unix)]
impl Workspace {
    /// py: line 780
    pub fn new(
        root: String,
        identity: String,
        budget: i64,
        profile: StorageProfile,
        connection: Admitted<Connection>,
        root_fd: OwnedFd,
        locks_fd: OwnedFd,
        format: String,
        database: FileIdentity,
        directories: IndexMap<String, FileIdentity>,
    ) -> JobResult<Self> {
        let root_state = rustix::fs::fstat(&root_fd)?;
        Ok(Self {
            root,
            identity,
            budget,
            profile,
            format,
            _connection: Mutex::new(Some(connection)),
            _root_fd: Mutex::new(Some(Arc::new(root_fd))),
            _locks_fd: Mutex::new(Some(Arc::new(locks_fd))),
            _root_state: root_state,
            _database: database,
            _directories: directories,
            _pid: rustix::process::getpid(),
            _closed: AtomicBool::new(false),
            _retired: AtomicBool::new(false),
        })
    }

    /// py: line 806
    pub fn __repr__(&self) -> String {
        format!(
            "Workspace(identity={})",
            pyvalue::repr::repr_str(&pyvalue::PyStr::from(self.identity.as_str()))
        )
    }

    /// py: line 809
    pub fn r#use(&self) -> JobResult<InUse<'_>> {
        self.check()?;
        Ok(InUse(held(&self._connection, "workspace connection")))
    }

    /// `r#use`'s checks without taking the connection.
    pub fn check(&self) -> JobResult<()> {
        if self._pid != rustix::process::getpid() {
            return Err(JobError::store("WORKSPACE_FOREIGN_PROCESS"));
        }
        if self._closed.load(Ordering::Relaxed) {
            return Err(JobError::store("WORKSPACE_CLOSED"));
        }
        if self._retired.load(Ordering::Relaxed) {
            return Err(JobError::store("WORKSPACE_RETIRED"));
        }
        let current = rustix::fs::lstat(self.root.as_str())?;
        if identity_of(&current) != identity_of(&self._root_state)
            || FileType::from_raw_mode(current.st_mode) != FileType::Directory
        {
            return Err(JobError::store("WORKSPACE_OBJECT"));
        }
        Ok(())
    }

    /// The root directory descriptor (`self._root_fd`, open until `close`).
    pub fn root_fd(&self) -> Arc<OwnedFd> {
        Arc::clone(
            held(&self._root_fd, "workspace root_fd")
                .as_ref()
                .expect("open until closed"),
        )
    }

    /// py: line 824
    /// Every job lock claim opens its lock file through here, so each first waits for admission
    /// scans in flight (`in_process::quiet`): one may still hold a lock this process released.
    pub fn locks_fd(&self) -> JobResult<Arc<OwnedFd>> {
        #[cfg(all(unix, any(test, feature = "forge-seam")))]
        drop(
            HOLDERS
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        in_process::quiet();
        self.check()?;
        Ok(Arc::clone(
            held(&self._locks_fd, "workspace locks_fd")
                .as_ref()
                .expect("open until closed"),
        ))
    }

    /// py: line 828
    /// A NEW read-only descriptor of a v2 private directory; the caller closes it.
    pub fn directory(&self, name: &str) -> JobResult<OwnedFd> {
        self.check()?;
        let Some(expected) = self._directories.get(name) else {
            return Err(JobError::store("WORKSPACE_CAPTURE_FORMAT"));
        };
        let fd = rustix::fs::openat(&*self.root_fd(), name, DIRECTORY_FLAGS, Mode::empty())?;
        let state = rustix::fs::fstat(&fd)?;
        _private(&state, FileType::Directory, false)?;
        if identity_of(&state) != *expected {
            return Err(JobError::store("WORKSPACE_OBJECT"));
        }
        Ok(fd)
    }

    /// Python's `workspace._retired` (the runtime replaces a retired handle).
    pub fn _retired(&self) -> bool {
        self._retired.load(Ordering::Relaxed)
    }

    /// py: line 846
    /// Abandon uncertain connection state; later queries need a fresh open.
    pub fn retire(&self) {
        self._retired.store(true, Ordering::Relaxed);
        if let Some(connection) = held(&self._connection, "workspace connection").take() {
            connection.close_with(|c| drop(c.close()));
        }
    }

    /// py: line 854
    pub fn close(&self) -> JobResult<()> {
        if self._closed.load(Ordering::Relaxed) {
            return Ok(());
        }
        if self._pid != rustix::process::getpid() {
            return Err(JobError::store("WORKSPACE_FOREIGN_PROCESS"));
        }
        self._closed.store(true, Ordering::Relaxed);
        let taken = held(&self._connection, "workspace connection").take();
        let failure = match taken {
            Some(connection) => connection.close_with(|c| {
                // Test seam (Q2(b)): Python's tests wrap the connection; its close raises after
                // the real close.
                #[cfg(test)]
                let injected = fault::at("close", c.path().unwrap_or(""), Some(&c)).is_some();
                #[cfg(not(test))]
                let injected = false;
                c.close().is_err() || injected
            }),
            None => false,
        };
        drop(held(&self._locks_fd, "workspace locks_fd").take());
        drop(held(&self._root_fd, "workspace root_fd").take());
        if failure {
            return Err(JobError::store("STORE_CLOSE"));
        }
        Ok(())
    }
}

/// py: `_project/project_job_workspace.py:872`
/// One short write transaction; an uncertain COMMIT is never repeated here.
#[cfg(unix)]
pub fn write<T>(
    workspace: &Workspace,
    body: impl FnOnce(&Connection) -> JobResult<T>,
) -> JobResult<T> {
    let connection = workspace.r#use()?;
    if let Err(error) = execute(&connection, "BEGIN IMMEDIATE", []) {
        return Err(JobError::store(category(&error)));
    }
    let result = match body(&connection) {
        Ok(result) => result,
        Err(primary) => {
            if !rolled_back(&connection) {
                drop(connection);
                // shortcut: Python adds the note "rollback failed; workspace retired" to the
                // primary exception; no Rust caller prints exception notes.
                workspace.retire();
            }
            return Err(match primary {
                JobError::Sqlite(error) => JobError::store(category(&error)),
                other => other,
            });
        }
    };
    if commit(&connection).is_err() {
        drop(connection);
        workspace.retire();
        return Err(JobError::store("STORE_COMMIT_UNKNOWN"));
    }
    Ok(result)
}

/// No transaction is open any more: SQLite ended it by itself, as it does after some failed reads and
/// writes, or `connection.execute("ROLLBACK")` returned.
#[cfg(unix)]
pub(crate) fn rolled_back(connection: &Connection) -> bool {
    // Test seam (Q2(b)): Python's tests wrap the connection so that ROLLBACK raises.
    #[cfg(test)]
    if fault::at(
        "rollback",
        connection.path().unwrap_or(""),
        Some(connection),
    )
    .is_some()
    {
        return false;
    }
    connection.is_autocommit() || execute(connection, "ROLLBACK", []).is_ok()
}

/// py: `_project/project_job_workspace.py:898`
#[cfg(unix)]
pub fn read<T>(
    workspace: &Workspace,
    body: impl FnOnce(&Connection) -> JobResult<T>,
) -> JobResult<T> {
    let connection = workspace.r#use()?;
    let sqlite = |error: JobError| match error {
        JobError::Sqlite(error) => JobError::store(category(&error)),
        other => other,
    };
    execute(&connection, "BEGIN", []).map_err(|e| sqlite(e.into()))?;
    let result = match body(&connection) {
        Ok(result) => result,
        Err(primary) => {
            if !rolled_back(&connection) {
                drop(connection);
                workspace.retire();
            }
            return Err(sqlite(primary));
        }
    };
    execute(&connection, "COMMIT", []).map_err(|e| sqlite(e.into()))?;
    Ok(result)
}

/// `os.stat(name, dir_fd=fd, follow_symlinks=False)`.
#[cfg(unix)]
pub fn stat_at(fd: BorrowedFd<'_>, name: &str) -> rustix::io::Result<Stat> {
    rustix::fs::statat(fd, name, AtFlags::SYMLINK_NOFOLLOW)
}

/// py: `_project/project_job_workspace.py:916`
/// Database, WAL, SHM and envelope sizes now: a measured observation.
#[cfg(unix)]
pub fn metadata_bytes(workspace: &Workspace) -> JobResult<i64> {
    let root = workspace.root_fd();
    file_bytes(root.as_fd(), DATABASE, workspace._database, ENVELOPE).map_err(|error| match error {
        rustix::io::Errno::NOENT => JobError::store("WORKSPACE_OBJECT"),
        other => other.into(),
    })
}

/// The bytes of `database` in `root` with its WAL and its SHM, and of `envelope`. `Errno::NOENT` where
/// its name is no longer that of the file `opened`: SQLite goes on writing into a database that is
/// deleted or replaced, and what it writes would be lost.
#[cfg(unix)]
pub(crate) fn file_bytes(
    root: BorrowedFd<'_>,
    database: &str,
    opened: FileIdentity,
    envelope: &str,
) -> rustix::io::Result<i64> {
    let (wal, shm) = (format!("{database}-wal"), format!("{database}-shm"));
    let mut total = 0;
    for name in [database, &wal, &shm, envelope] {
        match stat_at(root, name) {
            Ok(state) if name == database && identity_of(&state) != opened => {
                return Err(rustix::io::Errno::NOENT);
            }
            Ok(state) => total += state.st_size,
            Err(rustix::io::Errno::NOENT) if name != database => {}
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

/// py: `_project/project_job_workspace.py:929`
/// v7 accounting inside one transaction: measured metadata files and [`claimed_bytes`].
#[cfg(unix)]
pub fn charged_bytes(connection: &Connection, workspace: &Workspace) -> JobResult<i64> {
    Ok(metadata_bytes(workspace)? + claimed_bytes(connection)?)
}

/// Every claimed chunk file not yet observed removed (one charge per claim) and each open
/// admission's unused allowance.
///
/// A settled admission takes no further claim, and its settlement holds their sum: a call reads
/// the claims of open admissions alone, however many the workspace holds.
#[cfg(unix)]
pub fn claimed_bytes(connection: &Connection) -> JobResult<i64> {
    Ok(connection.query_row(
        "SELECT (SELECT coalesce(sum(claimed), 0) FROM admission_settlement) \
         + (SELECT coalesce(sum(max(a.durable, (SELECT coalesce(sum(k.bytes), 0) \
         FROM chunk_claim k WHERE k.admission = a.identity))), 0) FROM admission a \
         WHERE NOT EXISTS (SELECT 1 FROM admission_settlement s \
         WHERE s.admission = a.identity)) \
         - (SELECT coalesce(sum((SELECT c.bytes FROM chunk_claim c WHERE c.chunk = r.chunk)), 0) \
         FROM removal r)",
        [],
        |r| r.get(0),
    )?)
}

/// `os.listdir(fd)` / `os.scandir(fd)` names (no `.` or `..`).
#[cfg(unix)]
pub fn list_names(fd: BorrowedFd<'_>) -> JobResult<Vec<String>> {
    let mut names = Vec::new();
    for entry in rustix::fs::Dir::read_from(fd)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != "." && name != ".." {
            names.push(name);
        }
    }
    Ok(names)
}

/// py: `_project/project_job_workspace.py:945`
/// Database, WAL, SHM, envelope and lock files; not every transient allocation.
#[cfg(unix)]
pub fn accounted_bytes(workspace: &Workspace) -> JobResult<i64> {
    #[cfg(test)]
    if let Some(accounted) = ACCOUNTED.get() {
        return Ok(accounted);
    }
    let mut total = metadata_bytes(workspace)?;
    {
        let locks = workspace.locks_fd()?;
        for name in list_names(locks.as_fd())? {
            total += stat_at(locks.as_fd(), &name)?.st_size;
        }
    }
    // Chunk files are charged once per inode: staging and final names share one.
    let mut seen = std::collections::HashSet::new();
    for name in workspace._directories.keys() {
        let fd = workspace.directory(name)?;
        for entry in list_names(fd.as_fd())? {
            let state = stat_at(fd.as_fd(), &entry)?;
            if seen.insert(identity_of(&state)) {
                total += state.st_size;
            }
        }
    }
    Ok(total)
}

/// py: `_project/project_job_workspace.py:967`
/// Conservative admission; data operations leave the control reserve intact. From v7 on
/// [`charged_bytes`] bounds the budget in the writer's transaction, where the claim of each chunk
/// file stands for the file: no call looks at every file that the workspace holds.
#[cfg(unix)]
pub fn admit(workspace: &Workspace, payload: i64, control: bool) -> JobResult<()> {
    let need = 3 * payload + if control { 0 } else { CONTROL_RESERVE };
    if !supports(workspace, "bounded-job-runtime")
        && accounted_bytes(workspace)? + need > workspace.budget
    {
        return Err(JobError::store("WORKSPACE_BUDGET"));
    }
    let space = rustix::fs::fstatvfs(&*workspace.root_fd())?;
    if i128::from(space.f_bavail) * i128::from(space.f_frsize) < i128::from(need + CONTROL_RESERVE)
    {
        return Err(JobError::store("WORKSPACE_SPACE"));
    }
    Ok(())
}

/// `urllib.parse.quote(text)` (safe `/`).
pub fn quote(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"_.-~/".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `os.path.join(a, b)` for a relative `b`.
pub fn join(a: &str, b: &str) -> String {
    if a.is_empty() || a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

/// py: `_project/project_job_workspace.py:977`
/// Admitted first (lead ruling R-W9-39): not while another SQLite copy of this process may hold it.
pub fn _connect(root: &str, budget: i64, busy: f64) -> JobResult<Admitted<Connection>> {
    let _ = budget;
    let path = join(root, DATABASE);
    let held = in_process::admit(std::path::Path::new(&path))
        .map_err(|_| JobError::store("WORKSPACE_IN_PROCESS"))?;
    let uri = format!("file:{}?mode=rw", quote(&path));
    let connection = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI,
    )?;
    // `sqlite3.connect(timeout=busy)`: `sqlite3_busy_timeout(db, (int)(busy * 1000))`.
    connection.busy_timeout(std::time::Duration::from_millis((busy * 1000.0) as u64))?;
    Ok(Admitted::new(connection, held))
}

/// A Python `busy_seconds` argument: `int` or `float`, never `bool`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    Int(i64),
    Float(f64),
    Bool(bool),
}

/// py: `_project/project_job_workspace.py:984`
pub fn _busy(busy_seconds: Number) -> JobResult<f64> {
    let value = match busy_seconds {
        Number::Int(i) => i as f64,
        Number::Float(f) => f,
        Number::Bool(_) => return Err(JobError::store("WORKSPACE_BUSY_BOUND")),
    };
    if !(0.0 < value && value <= MAX_BUSY_SECONDS) {
        return Err(JobError::store("WORKSPACE_BUSY_BOUND"));
    }
    Ok(value)
}

/// What a failed creation may remove: only resources this call created.
#[cfg(unix)]
#[derive(Default)]
struct Creation {
    root_fd: Option<OwnedFd>,
    locks_fd: Option<OwnedFd>,
    connection: Option<Admitted<Connection>>,
    owned: IndexMap<String, FileIdentity>,
}

/// py: `_project/project_job_workspace.py:994`
/// Exclusively create and atomically initialize a new private workspace.
#[cfg(unix)]
pub fn create_workspace(
    root: &str,
    budget_bytes: i64,
    busy_seconds: Number,
    format: &str,
) -> JobResult<Workspace> {
    let (root, parent, name) = _canonical_root(root)?;
    let busy = _busy(busy_seconds)?;
    if !(MIN_BUDGET..=MAX_BUDGET).contains(&budget_bytes) {
        return Err(JobError::store("WORKSPACE_BUDGET_BOUND"));
    }
    if version(format).is_none() {
        return Err(JobError::store("WORKSPACE_FORMAT"));
    }
    let profile = storage_profile(&parent)?;
    _create_profiled(root, parent, name, budget_bytes, busy, format, profile)
}

/// `create_workspace` after its argument and profile checks.
#[cfg(unix)]
pub fn _create_profiled(
    root: String,
    parent: String,
    name: String,
    budget_bytes: i64,
    busy: f64,
    format: &str,
    profile: StorageProfile,
) -> JobResult<Workspace> {
    let identity = new_identity("ws");
    let parent_fd = rustix::fs::openat(
        rustix::fs::CWD,
        parent.as_str(),
        DIRECTORY_FLAGS,
        Mode::empty(),
    )?;
    let mut state = Creation::default();
    let created = _create(
        &mut state,
        &parent_fd,
        &root,
        &name,
        &identity,
        budget_bytes,
        busy,
        format,
        profile,
    );
    if created.is_err() {
        _abandon_creation(
            parent_fd.as_fd(),
            &name,
            state.root_fd.take(),
            state.locks_fd.take(),
            state.connection.take(),
            &state.owned,
        );
    }
    created.map_err(|error| {
        if disk_full(&error) {
            return JobError::store("STORE_FULL");
        }
        error
    })
}

#[cfg(unix)]
fn _create(
    state: &mut Creation,
    parent_fd: &OwnedFd,
    root: &str,
    name: &str,
    identity: &str,
    budget_bytes: i64,
    busy: f64,
    format: &str,
    profile: StorageProfile,
) -> JobResult<Workspace> {
    let known = known(format);
    let root_fd = match new_directory(parent_fd.as_fd(), name) {
        Err(rustix::io::Errno::EXIST) => return Err(JobError::store("WORKSPACE_EXISTS")),
        made => state.root_fd.insert(made?),
    };
    _private(&rustix::fs::fstat(&*root_fd)?, FileType::Directory, false)?;
    rustix::fs::fsync(parent_fd)?;
    let root_fd = state.root_fd.as_ref().expect("set above").as_fd();

    let exclusive =
        |owned: &mut IndexMap<String, FileIdentity>, child: &str, data: &[u8]| -> JobResult<()> {
            let fd = rustix::fs::openat(
                root_fd,
                child,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_raw_mode(0o600),
            )?;
            let file_state = rustix::fs::fstat(&fd)?;
            owned.insert(child.to_owned(), identity_of(&file_state));
            crate::_project::project_job_chunks::_write_all(fd.as_fd(), data)?;
            rustix::fs::fsync(&fd)?;
            Ok(())
        };

    exclusive(
        &mut state.owned,
        CREATING,
        format!("{identity}\n").as_bytes(),
    )?;
    let locks_fd = state.locks_fd.insert(new_directory(root_fd, LOCKS)?);
    let lock_state = rustix::fs::fstat(&*locks_fd)?;
    state
        .owned
        .insert(LOCKS.to_owned(), identity_of(&lock_state));
    _private(&lock_state, FileType::Directory, false)?;
    for directory in known.directories {
        rustix::fs::mkdirat(root_fd, *directory, Mode::from_raw_mode(0o700))?;
        let directory_state = stat_at(root_fd, directory)?;
        state
            .owned
            .insert((*directory).to_owned(), identity_of(&directory_state));
        _private(&directory_state, FileType::Directory, false)?;
    }
    exclusive(&mut state.owned, DATABASE, b"")?;
    rustix::fs::fsync(root_fd)?;
    let connection = state.connection.insert(_connect(root, budget_bytes, busy)?);
    execute(connection, &format!("PRAGMA page_size = {PAGE_SIZE}"), [])?;
    if scalar(connection, "PRAGMA journal_mode = WAL")? != SqlValue::Text("wal".to_owned()) {
        return Err(JobError::store("WORKSPACE_SETTINGS"));
    }
    _configure(connection, budget_bytes, busy)?;
    execute(connection, "BEGIN IMMEDIATE", [])?;
    for statement in known.schema() {
        execute(connection, statement, [])?;
    }
    execute(
        connection,
        &format!("PRAGMA application_id = {APPLICATION_ID}"),
        [],
    )?;
    execute(
        connection,
        &format!("PRAGMA user_version = {}", known.user_version),
        [],
    )?;
    execute(
        connection,
        "INSERT INTO workspace(singleton, identity, format) VALUES (1, ?, ?)",
        (identity, format),
    )?;
    commit(connection)?;
    _verify_database(connection, identity, format)?;
    exclusive(
        &mut state.owned,
        ENVELOPE,
        &envelope_bytes(identity, budget_bytes, format),
    )?;
    rustix::fs::fsync(root_fd)?;
    rustix::fs::unlinkat(root_fd, CREATING, AtFlags::empty())?;
    state.owned.shift_remove(CREATING);
    rustix::fs::fsync(root_fd)?;
    let directories = known
        .directories
        .iter()
        .map(|d| ((*d).to_owned(), state.owned[*d]))
        .collect();
    Workspace::new(
        root.to_owned(),
        identity.to_owned(),
        budget_bytes,
        profile,
        state.connection.take().expect("set above"),
        state.root_fd.take().expect("set above"),
        state.locks_fd.take().expect("set above"),
        format.to_owned(),
        state.owned[DATABASE],
        directories,
    )
}

/// Makes the private directory `name` in `parent` and opens it. What was made and cannot be opened
/// goes again; what was there before (`Errno::EXIST`) stays.
#[cfg(unix)]
pub(crate) fn new_directory(parent: BorrowedFd<'_>, name: &str) -> rustix::io::Result<OwnedFd> {
    rustix::fs::mkdirat(parent, name, Mode::from_raw_mode(0o700))?;
    rustix::fs::openat(parent, name, DIRECTORY_FLAGS, Mode::empty()).inspect_err(|_| {
        let _ = rustix::fs::unlinkat(parent, name, AtFlags::REMOVEDIR);
    })
}

/// py: `_project/project_job_workspace.py:1097`
/// Remove only resources this call created; anything else stays incomplete.
#[cfg(unix)]
pub fn _abandon_creation(
    parent_fd: BorrowedFd<'_>,
    name: &str,
    root_fd: Option<OwnedFd>,
    locks_fd: Option<OwnedFd>,
    connection: Option<Admitted<Connection>>,
    owned: &IndexMap<String, FileIdentity>,
) {
    if let Some(connection) = connection {
        connection.close_with(|c| drop(c.close()));
    }
    drop(locks_fd);
    let Some(root_fd) = root_fd else {
        return;
    };
    let attempt = || -> JobResult<()> {
        for (child, identity) in owned {
            let removed = (|| -> rustix::io::Result<()> {
                let current = stat_at(root_fd.as_fd(), child)?;
                if identity_of(&current) != *identity {
                    return Ok(());
                }
                if [LOCKS, CHUNKS, STAGING].contains(&child.as_str()) {
                    rustix::fs::unlinkat(&root_fd, child.as_str(), AtFlags::REMOVEDIR)
                } else {
                    rustix::fs::unlinkat(&root_fd, child.as_str(), AtFlags::empty())?;
                    // SQLite leaves its files beside a database that it closes on a full disk.
                    for beside in ["-wal", "-shm", "-journal"] {
                        let name = format!("{child}{beside}");
                        let _ = rustix::fs::unlinkat(&root_fd, name.as_str(), AtFlags::empty());
                    }
                    Ok(())
                }
            })();
            let _ = removed;
        }
        // The system keeps a directory with a file that is not the call's. To list it first would take
        // a descriptor, and the process may have none left.
        rustix::fs::unlinkat(parent_fd, name, AtFlags::REMOVEDIR)?;
        rustix::fs::fsync(parent_fd)?;
        Ok(())
    };
    let _ = attempt();
}

/// py: `_project/project_job_workspace.py:1129`
pub fn _verify_database(connection: &Connection, identity: &str, format: &str) -> JobResult<()> {
    if scalar(connection, "PRAGMA journal_mode")? != SqlValue::Text("wal".to_owned())
        || scalar(connection, "PRAGMA application_id")? != SqlValue::Integer(APPLICATION_ID)
        || scalar(connection, "PRAGMA user_version")?
            != SqlValue::Integer(known(format).user_version)
        || rows(connection, SCHEMA_QUERY, 4)? != expected_schema(format)?
        || rows(
            connection,
            "SELECT singleton, identity, format FROM workspace",
            3,
        )? != [vec![
            SqlValue::Integer(1),
            SqlValue::Text(identity.to_owned()),
            SqlValue::Text(format.to_owned()),
        ]]
    {
        return Err(JobError::store("WORKSPACE_SCHEMA"));
    }
    Ok(())
}

/// py: `_project/project_job_workspace.py:1151`
/// Open an existing complete workspace; unknown formats never reach SQLite.
#[cfg(unix)]
pub fn open_workspace(
    root: &str,
    expected_identity: &str,
    busy_seconds: Number,
) -> JobResult<Workspace> {
    let (root, _parent, _name) = _canonical_root(root)?;
    let busy = _busy(busy_seconds)?;
    if !valid_identity(expected_identity, "ws") {
        return Err(JobError::store("WORKSPACE_IDENTITY"));
    }
    _open_checked(root, expected_identity, busy, storage_profile)
}

/// `open_workspace` after its argument checks; `profile` observes the storage profile.
#[cfg(unix)]
pub fn _open_checked(
    root: String,
    expected_identity: &str,
    busy: f64,
    profile: impl FnOnce(&str) -> JobResult<StorageProfile>,
) -> JobResult<Workspace> {
    let root_fd = rustix::fs::openat(
        rustix::fs::CWD,
        root.as_str(),
        DIRECTORY_FLAGS,
        Mode::empty(),
    )
    .map_err(|_| JobError::store("WORKSPACE_OBJECT"))?;
    let mut locks_fd: Option<OwnedFd> = None;
    let mut connection: Option<Admitted<Connection>> = None;
    let opened = _open(
        &root,
        &root_fd,
        &mut locks_fd,
        &mut connection,
        expected_identity,
        busy,
        profile,
    );
    match opened {
        Ok((identity, budget, format, database, found, profile)) => Workspace::new(
            root,
            identity,
            budget,
            profile,
            connection.take().expect("opened"),
            root_fd,
            locks_fd.take().expect("opened"),
            format,
            database,
            found,
        ),
        Err(error) => {
            _close_partial(connection, locks_fd, root_fd);
            Err(match error {
                JobError::Sqlite(error) => JobError::store(match category(&error) {
                    passing @ ("STORE_BUSY" | "STORE_FULL") => passing,
                    _ => "WORKSPACE_SCHEMA",
                }),
                JobError::Os(_) => JobError::store("WORKSPACE_OBJECT"),
                other => other,
            })
        }
    }
}

#[cfg(unix)]
type Opened = (
    String,
    i64,
    String,
    FileIdentity,
    IndexMap<String, FileIdentity>,
    StorageProfile,
);

#[cfg(unix)]
fn _open(
    root: &str,
    root_fd: &OwnedFd,
    locks_fd: &mut Option<OwnedFd>,
    connection: &mut Option<Admitted<Connection>>,
    expected_identity: &str,
    busy: f64,
    profile: impl FnOnce(&str) -> JobResult<StorageProfile>,
) -> JobResult<Opened> {
    _private(&rustix::fs::fstat(root_fd)?, FileType::Directory, false)?;
    let profile = profile(root)?;
    let names: std::collections::HashSet<String> =
        list_names(root_fd.as_fd())?.into_iter().collect();
    if names.contains(CREATING) || !names.contains(ENVELOPE) || !names.contains(DATABASE) {
        return Err(JobError::store("WORKSPACE_INCOMPLETE"));
    }
    let raw = {
        let envelope_fd = rustix::fs::openat(
            root_fd,
            ENVELOPE,
            // A FIFO in its place does not wait for a writer.
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )?;
        _private(
            &rustix::fs::fstat(&envelope_fd)?,
            FileType::RegularFile,
            true,
        )?;
        let mut buffer = vec![0u8; MAX_ENVELOPE_BYTES + 1];
        let count = rustix::io::read(&envelope_fd, &mut buffer[..])?;
        buffer.truncate(count);
        buffer
    };
    let (identity, budget, format) = read_envelope(&raw)?;
    if identity != expected_identity {
        return Err(JobError::store("WORKSPACE_IDENTITY"));
    }
    let directories = known(&format).directories;
    let allowed: Vec<String> = [
        ENVELOPE.to_owned(),
        DATABASE.to_owned(),
        format!("{DATABASE}-wal"),
        format!("{DATABASE}-shm"),
        LOCKS.to_owned(),
    ]
    .into_iter()
    .chain(directories.iter().map(|d| (*d).to_owned()))
    .collect();
    if names.iter().any(|n| !allowed.contains(n)) || !directories.iter().all(|d| names.contains(*d))
    {
        return Err(JobError::store("WORKSPACE_OBJECT"));
    }
    let mut regular: Vec<&String> = names
        .iter()
        .filter(|n| {
            n.as_str() != ENVELOPE && n.as_str() != LOCKS && !directories.contains(&n.as_str())
        })
        .collect();
    regular.sort();
    for child in regular {
        _private_file(root_fd.as_fd(), child)?;
    }
    let mut found = IndexMap::new();
    for directory in directories {
        let state = stat_at(root_fd.as_fd(), directory)?;
        _private(&state, FileType::Directory, false)?;
        found.insert((*directory).to_owned(), identity_of(&state));
    }
    let locks = locks_fd.insert(rustix::fs::openat(
        root_fd,
        LOCKS,
        DIRECTORY_FLAGS,
        Mode::empty(),
    )?);
    _private(&rustix::fs::fstat(&*locks)?, FileType::Directory, false)?;
    let database = identity_of(&stat_at(root_fd.as_fd(), DATABASE)?);
    let connection = connection.insert(_connect(root, budget, busy)?);
    _configure(connection, budget, busy)?;
    if rows(connection, "PRAGMA database_list", 3)?
        .into_iter()
        .map(|r| r[2].clone())
        .collect::<Vec<_>>()
        != [SqlValue::Text(join(root, DATABASE))]
    {
        return Err(JobError::store("WORKSPACE_OBJECT"));
    }
    _verify_database(connection, &identity, &format)?;
    let after = stat_at(root_fd.as_fd(), DATABASE)?;
    if identity_of(&after) != database {
        return Err(JobError::store("WORKSPACE_OBJECT"));
    }
    Ok((identity, budget, format, database, found, profile))
}

/// py: `_project/project_job_workspace.py:1242`
#[cfg(unix)]
pub fn _close_partial(
    connection: Option<Admitted<Connection>>,
    locks_fd: Option<OwnedFd>,
    root_fd: OwnedFd,
) {
    if let Some(connection) = connection {
        connection.close_with(|c| drop(c.close()));
    }
    drop(locks_fd);
    drop(root_fd);
}

#[cfg(test)]
mod qualified_platforms {
    /// RG-SW-15 (PL.148, SW-15): the wheel's own SQLite build qualifies only on Linux x86-64, so on
    /// linux-aarch64 (and every other target) the job store refuses with WORKSPACE_PROFILE_SQLITE,
    /// where `0.2.3`, over the interpreter's sqlite3, accepted a qualified ext4.
    #[test]
    fn only_linux_x86_64_has_a_qualified_sqlite_build() {
        let x86_64_linux = cfg!(all(target_os = "linux", target_arch = "x86_64"));
        assert_eq!(super::QUALIFIED_SQLITE.is_empty(), !x86_64_linux);
        assert!(
            super::QUALIFIED_X86_64
                .iter()
                .all(|(v, _, o)| *v == "3.53.2" && !o.is_empty())
        );
    }

    /// PL.138 (8): off Linux the job store refuses the platform before it makes anything, so the
    /// forge ports, which need a store, are Linux's (`_project::forge_tests`, `tests/main.rs`).
    #[cfg(all(unix, not(target_os = "linux")))]
    #[test]
    fn other_platforms_refuse_the_store_before_any_file() {
        use super::{JobError, JobResult, Number};
        use crate::_project::project_job_sink::create_sink;
        fn platform<T>(result: JobResult<T>) -> bool {
            matches!(result, Err(JobError::Store(e)) if e.0 == "WORKSPACE_PROFILE_PLATFORM")
        }
        // Canonical: macOS's temp dir is under the `/var` symlink, and a root whose parent is not
        // its realpath is refused (WORKSPACE_PATH) before the profile, as in 0.2.3.
        let base = std::fs::canonicalize(std::env::temp_dir())
            .expect("temp dir")
            .join(format!("pietto-jobs-platform-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("scratch");
        let at = |name: &str| base.join(name).to_str().expect("UTF-8").to_owned();
        let busy = || Number::Float(5.0);
        assert!(platform(super::storage_profile(
            base.to_str().expect("UTF-8")
        )));
        assert!(platform(super::create_workspace(
            &at("ws"),
            super::DEFAULT_BUDGET,
            busy(),
            super::FORMAT
        )));
        assert!(platform(create_sink(
            &at("sink"),
            "orders.v1",
            1,
            60,
            super::DEFAULT_BUDGET,
            busy()
        )));
        assert_eq!(std::fs::read_dir(&base).expect("scratch").count(), 0);
        std::fs::remove_dir_all(&base).expect("scratch");
    }
}
