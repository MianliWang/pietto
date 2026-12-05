//! The bundled SQLite is the Rust implementation's qualified engine identity
//! (lead ruling 2026-12-02 ~19:40Z from the owner's answer): release 3.53.1,
//! the same source id, and the compile options of `QUALIFIED_SQLITE_BUILD`
//! except `COMPILER=`, which names the compiler that really built it. That
//! identity is a Linux x86-64 fact: elsewhere `qualified_build` refuses
//! `sqlite_file` (PIE-R2002 SQLITE_BUILD; pietto-execution's sqlite_oracle),
//! and an MSVC build has its own atomics and mutex options.
#![cfg(feature = "sqlite")]

use pietto_drivers::Value;
use pietto_drivers::sqlite::Connection;

/// `pietto.sql.sqlite.QUALIFIED_SQLITE_BUILD.compile_options` on 191f0eed,
/// without its `COMPILER=clang-22.1.3`.
const QUALIFIED: &[&str] = &[
    "ATOMIC_INTRINSICS=1",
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
];

fn text(row: &[Value]) -> String {
    match row {
        [Value::Str(s)] => s.as_str().unwrap().to_owned(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn bundled_build_is_the_qualified_identity() {
    let connection = Connection::connect("file::memory:").unwrap();
    let session = connection.session().unwrap();
    let version = session
        .fetchall("SELECT sqlite_version(), sqlite_source_id()", &[])
        .unwrap();
    assert_eq!(
        version,
        vec![vec![
            Value::Str("3.53.1".into()),
            Value::Str(
                "2026-05-05 10:34:17 c88b22011a54b4f6fbd149e9f8e4de77658ce58143a1af0e3785e4e6475127e9"
                    .into()
            ),
        ]]
    );
    let options: Vec<String> = session
        .fetchall("PRAGMA compile_options", &[])
        .unwrap()
        .iter()
        .map(|row| text(row))
        .collect();
    let (compiler, rest): (Vec<_>, Vec<_>) =
        options.iter().partition(|o| o.starts_with("COMPILER="));
    assert_eq!(compiler.len(), 1, "{options:?}");
    // MSVC (run 47242591659): no GCC/clang `__atomic` intrinsics, Win32 mutexes.
    let expected: Vec<&str> = QUALIFIED
        .iter()
        .map(|option| match *option {
            "ATOMIC_INTRINSICS=1" if cfg!(target_env = "msvc") => "ATOMIC_INTRINSICS=0",
            "MUTEX_PTHREADS" if cfg!(target_env = "msvc") => "MUTEX_W32",
            other => other,
        })
        .collect();
    assert_eq!(rest, expected, "{options:?}");
}
