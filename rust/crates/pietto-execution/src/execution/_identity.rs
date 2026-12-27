//! The native build's code identity, checked on every call (lead rulings R-W9-33, R-W9-52 and
//! R-W9-53, blueprint 3.7).
//!
//! No Python module mirrors this one. A pure install keeps `project_compiled_loading.py`'s
//! `semantic_build_identity()` (domain tag `pietto.compiled-semantic-code.v1`, every pietto and
//! ANTLR `.py` byte hashed on each call). A native install's identity is the digest
//! `pietto-native`'s build script computes at build time under `pietto.compiled-native-build.v1`
//! (its doc lists the inputs) and compiles into the extension and writes to the implementation
//! marker `pietto/_native.marker`; the shell's `semantic_build_identity()` takes it from here
//! while every code file the pietto RECORD lists and the ANTLR runtime's code files hold their
//! recorded bytes (R-W9-52), and otherwise the digest of the installed code, so that a change
//! gives a new identity as it does on a pure install (R-W9-53). The shell first refuses, as the
//! pure identity does, unless one distribution on `sys.path` owns the imported ANTLR runtime
//! (`owner_versions`), and passes that owner's release. The PyPI driver library a native
//! route loads is checked against its own distribution's RECORD the same way on every load
//! ([`recorded_library`], lead ruling R-W9-42). RECORD is read on every call; a hashed file's
//! digest is reused while its metadata key holds (lead ruling R-W9-50).
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use pyvalue::hashlib::{sha256_digest, sha256_hexdigest, sha256_reader};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

/// The implementation marker's file name, beside the extension.
pub const MARKER: &str = "_native.marker";

/// The code identity of the native build whose extension was loaded from `native` and has
/// `built` compiled in, the ANTLR runtime imported from `antlr` (its `__init__.py`) and owned by
/// the one distribution on `sys.path` of `release` (the shell's `owner_versions`, which refuses
/// otherwise), or `None`: the refusal `COMPILED_CODE_ORIGIN`, where the pure build refuses
/// (R-W9-53).
///
/// `built` while the install is the one built ([`recorded`], [`runtime_current`]); otherwise the
/// digest of the installed code ([`installed`]), as the pure build computes a new identity after
/// any change. RECORDs and the marker are read on every call; the digests are reused while each
/// file's metadata key holds (R-W9-50).
pub fn native_identity(native: &Path, antlr: &Path, release: &str, built: &str) -> Option<String> {
    let native = native.canonicalize().ok()?;
    let package = native.parent()?;
    if recorded(package, &native, built).is_some() && runtime_current(antlr) {
        return Some(built.to_owned());
    }
    installed(package, &native, Some((antlr, release)))
}

/// The code identity of a native install whose shell ships no ANTLR runtime (L5 and after: the
/// Python implementation retired, lead ruling R-L5-8, PL.139 (1)'s ANTLR clause lapsed): `built`
/// while the install is the one built ([`recorded`]), otherwise the digest of the installed code
/// ([`installed`] without the runtime's section), or `None` where that refuses.
pub fn native_identity_alone(native: &Path, built: &str) -> Option<String> {
    let native = native.canonicalize().ok()?;
    let package = native.parent()?;
    if recorded(package, &native, built).is_some() {
        return Some(built.to_owned());
    }
    installed(package, &native, None)
}

/// Whether the package holds the build (R-W9-52): exactly one `pietto` distribution beside it
/// lists the extension in its RECORD; that RECORD also lists the marker, its rows of these two and
/// of every `.py` file hold the sha256 of the file's current bytes, every `.py` file of the
/// package is a row ([`code_current`]), and the marker holds `built`.
fn recorded(package: &Path, native: &Path, built: &str) -> Option<()> {
    let marker = package.join(MARKER).canonicalize().ok()?;
    let owners = owners(package.parent()?, "pietto", native)?;
    let [(_, rows)] = owners.as_slice() else {
        return None;
    };
    (current(rows, native)
        && current(rows, &marker)
        && code_current(package, rows)
        && fs::read(&marker).ok()? == built.as_bytes())
    .then_some(())
}

/// The domain tag of [`installed`]: neither the pure tag nor the build digest's.
const INSTALLED: &[u8] = b"pietto.compiled-native-code.v1\0";

/// The digest of the installed code (R-W9-53), computed as the pure `semantic_build_identity()`
/// computes its own under the tag [`INSTALLED`], so it never equals a pure identity or a build
/// digest: the sections `pietto` (release `resolved-code`) and `antlr4-python3-runtime`
/// (`release`, its one owner's) of every `*.py` under each package in `rglob`'s order
/// ([`code`]), then `pietto-native` (`build`) of the extension and the marker. Each file enters
/// as its `/`-joined path relative to its package and its RECORD hash field instead of its bytes,
/// so the R-W9-50 cache serves it too. `None` where the pure build raises `COMPILED_CODE_ORIGIN`
/// (a symlinked `.py` file), or a file cannot be read. Without `antlr` (R-L5-8) the runtime's
/// section is left out.
fn installed(package: &Path, native: &Path, antlr: Option<(&Path, &str)>) -> Option<String> {
    let runtime = match antlr {
        Some((init, release)) => {
            let init = init.canonicalize().ok()?;
            let root = init.parent()?.to_owned();
            Some((code(&root)?, root, release))
        }
        None => None,
    };
    let build = BTreeSet::from([native.to_owned(), package.join(MARKER)]);
    let mut sections = vec![("pietto", package, "resolved-code", code(package)?)];
    if let Some((files, root, release)) = &runtime {
        sections.push((
            "antlr4-python3-runtime",
            root.as_path(),
            *release,
            files.clone(),
        ));
    }
    sections.push(("pietto-native", package, "build", build));
    let mut stream = INSTALLED.to_vec();
    for (name, root, label, files) in sections {
        framed(&mut stream, format!("{name}\0{label}").as_bytes());
        for file in files {
            let parts = file.strip_prefix(root).ok()?.components();
            let parts: Option<Vec<&str>> = parts.map(|part| part.as_os_str().to_str()).collect();
            framed(&mut stream, parts?.join("/").as_bytes());
            framed(&mut stream, digest(&file).ok()?.as_bytes());
        }
    }
    Some(sha256_hexdigest(&stream))
}

/// `len(data).to_bytes(8, "big") + data`, the pure digest's framing.
fn framed(stream: &mut Vec<u8>, data: &[u8]) {
    stream.extend_from_slice(&(data.len() as u64).to_be_bytes());
    stream.extend_from_slice(data);
}

/// The ANTLR runtime release the build digest stands for (pyproject's
/// `antlr4-python3-runtime==4.13.2`, the generated parser's `checkVersion`). The pure identity
/// names the owner's release, so another release is hashed as installed, with its release.
pub const ANTLR_RUNTIME: &str = "4.13.2";

/// Whether the ANTLR runtime whose `__init__.py` is `init` has one `antlr4-python3-runtime`
/// owner beside its package (`owner_versions`' check), [`ANTLR_RUNTIME`], whose `.py` rows hold
/// current bytes.
fn runtime_current(init: &Path) -> bool {
    let Ok(init) = init.canonicalize() else {
        return false;
    };
    let Some((package, site)) = init
        .parent()
        .and_then(|package| Some((package, package.parent()?)))
    else {
        return false;
    };
    matches!(owners(site, "antlr4-python3-runtime", &init).as_deref(),
        Some([(release, rows)]) if release == ANTLR_RUNTIME && code_current(package, rows))
}

/// Whether a native route's driver library from PyPI (the `postgres_adbc` route's
/// `libadbc_driver_postgresql`, lead ruling R-W9-42) is listed in the RECORD of exactly one
/// `distribution` beside its package, that one is `version`, and the row holds the sha256 of the
/// file's current bytes. Checked on every call, as [`native_identity`].
pub fn recorded_library(library: &Path, distribution: &str, version: &str) -> bool {
    let Ok(library) = library.canonicalize() else {
        return false;
    };
    let Some(site) = library.parent().and_then(Path::parent) else {
        return false;
    };
    matches!(owners(site, distribution, &library).as_deref(),
        Some([(owner, rows)]) if owner == version && current(rows, &library))
}

/// RECORD rows: each path joined to the site dir, and its hash field.
type Rows = Vec<(PathBuf, String)>;

/// Each `{distribution}-*.dist-info` in `site` whose RECORD lists `file` (a canonical path): its
/// [`version`] and its rows. One without a RECORD (missing, or not a readable file) has no files
/// and owns nothing, as `owner_versions` skips a candidate whose `files` is None (lead L2 ruling
/// 3b, w84 TRUST-8). `None` when `site` cannot be listed or a RECORD of `distribution` cannot be
/// read otherwise, which leaves the owner open.
fn owners(site: &Path, distribution: &str, file: &Path) -> Option<Vec<(String, Rows)>> {
    // Distribution names compare normalized (case, and `-`, `_` and `.` alike).
    let normal = |name: &str| name.to_ascii_lowercase().replace(['-', '.'], "_");
    let mut owners = Vec::new();
    for entry in fs::read_dir(site).ok()? {
        let name = entry.ok()?.file_name();
        let Some(dist) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".dist-info"))
        else {
            continue;
        };
        // `{name}-{version}.dist-info`, the name escaped to hold no `-`.
        if dist.split('-').next().map(normal) != Some(normal(distribution)) {
            continue;
        }
        let dist = site.join(&name);
        // The errors `importlib.metadata`'s `read_text` suppresses into `files` None.
        let record = match fs::read_to_string(dist.join("RECORD")) {
            Ok(record) => record,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::IsADirectory
                        | io::ErrorKind::NotADirectory
                        | io::ErrorKind::PermissionDenied
                ) =>
            {
                continue;
            }
            Err(_) => return None,
        };
        let rows: Rows = record
            .lines()
            .filter_map(|line| {
                // path,hash,size: only the path can hold a comma (CSV-quoted, never ours).
                let mut fields = line.rsplitn(3, ',');
                let (_, hash, path) = (fields.next()?, fields.next()?, fields.next()?);
                Some((site.join(path), hash.to_owned()))
            })
            .collect();
        if rows.iter().any(|(path, _)| is(path, file)) {
            owners.push((version(&dist), rows));
        }
    }
    Some(owners)
}

/// A distribution's version as `importlib.metadata` reads it, not its directory's name (lead L2
/// ruling 3b): the first `Version` header of its METADATA (names compare case-blind, the value
/// without leading blanks), empty without one.
// shortcut: no PKG-INFO fallback or folded header lines (installers write neither); upgrade if
// one does.
fn version(dist: &Path) -> String {
    let text = fs::read_to_string(dist.join("METADATA")).unwrap_or_default();
    text.lines()
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("Version"))
        .map(|(_, value)| value.trim_start_matches([' ', '\t']).to_owned())
        .unwrap_or_default()
}

/// Whether a row's `path` locates the canonical `file`; only a row of the same file name is
/// resolved, as `owner_versions` compares names before `samefile`.
fn is(path: &Path, file: &Path) -> bool {
    path.file_name() == file.file_name() && path.canonicalize().is_ok_and(|path| path == file)
}

/// Whether exactly one of `rows` locates `file`, and its hash field is that of the current bytes.
fn current(rows: &[(PathBuf, String)], file: &Path) -> bool {
    let mut own = rows.iter().filter(|(path, _)| is(path, file));
    matches!((own.next(), own.next()), (Some((_, hash)), None)
        if digest(file).is_ok_and(|current| current == *hash))
}

/// Whether every `.py` row's hash field is that of its file's current bytes (R-W9-52), and every
/// `.py` file under `package` is a row: the pure identity hashes each one `rglob("*.py")` finds,
/// so an added module (one that shadows a recorded one, say) changes it too.
fn code_current(package: &Path, rows: &[(PathBuf, String)]) -> bool {
    let listed: BTreeSet<&Path> = rows
        .iter()
        .map(|(path, _)| path.as_path())
        .filter(|path| is_code(path))
        .collect();
    code(package).is_some_and(|found| found.iter().all(|path| listed.contains(path.as_path())))
        && rows
            .iter()
            .filter(|(path, _)| listed.contains(path.as_path()))
            .all(|(path, hash)| digest(path).is_ok_and(|current| current == *hash))
}

/// Every entry under `dir` that `rglob("*.py")` finds, in its order (`Path`'s, by component):
/// a symlinked directory is not entered. `None` when a directory cannot be read.
fn code(dir: &Path) -> Option<BTreeSet<PathBuf>> {
    let mut found = BTreeSet::new();
    let mut pending = vec![dir.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let path = entry.path();
            let file_type = entry.file_type().ok()?;
            // rglob's `DirEntry.is_dir(follow_symlinks=False)`: CPython reports only a symbolic
            // link's tag as `S_IFLNK`, so it enters a junction; std counts any name surrogate as
            // a link.
            #[cfg(windows)]
            let junction = std::os::windows::fs::FileTypeExt::is_symlink_dir(&file_type)
                && pietto_project_base::_project::path_trust::stat_file_type(&path, false)
                    .is_ok_and(|kind| kind == pietto_project_base::_project::path_trust::S_IFDIR);
            #[cfg(not(windows))]
            let junction = false;
            if file_type.is_dir() || junction {
                pending.push(path.clone());
            }
            if is_code(&path) {
                found.insert(path);
            }
        }
    }
    Some(found)
}

/// Whether the pattern `*.py` matches the name, case-blind on Windows as pathlib's glob is.
fn is_code(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        let name = name.as_encoded_bytes();
        let tail = &name[name.len().saturating_sub(3)..];
        tail == b".py" || cfg!(windows) && tail.eq_ignore_ascii_case(b".py")
    })
}

/// What a rewrite or a reinstall of a file changes (R-W9-50): its length and modification time
/// and, on Unix, its device, inode and status-change time, elsewhere its creation time (on
/// Windows `modified` and `created` are `last_write_time` and `creation_time`).
#[derive(PartialEq)]
struct Key {
    len: u64,
    times: [Option<SystemTime>; 2],
    node: Option<(u64, u64)>,
}

impl Key {
    fn of(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let (changed, node) = {
            use std::os::unix::fs::MetadataExt;
            let changed = u64::try_from(meta.ctime())
                .ok()
                .zip(u32::try_from(meta.ctime_nsec()).ok())
                .and_then(|(secs, nanos)| {
                    SystemTime::UNIX_EPOCH.checked_add(Duration::new(secs, nanos))
                });
            (changed, Some((meta.dev(), meta.ino())))
        };
        #[cfg(not(unix))]
        let (changed, node) = (meta.created().ok(), None);
        Self {
            len: meta.len(),
            times: [meta.modified().ok(), changed],
            node,
        }
    }

    /// Whether every time is older than [`SETTLE`]: a rewrite in the same timestamp tick as the
    /// hashed bytes could leave the key unchanged (git's "racy clean"), a later one cannot.
    fn settled(&self) -> bool {
        let now = SystemTime::now();
        self.times.iter().all(|time| {
            time.and_then(|time| now.duration_since(time).ok())
                .is_some_and(|age| age > SETTLE)
        })
    }
}

/// Past the coarsest file timestamp granularity (FAT's 2 s) and the kernel's coarse clock lag.
const SETTLE: Duration = Duration::from_secs(3);

/// Each hashed file's key and RECORD hash field, by path, for this process.
static DIGESTS: Mutex<BTreeMap<PathBuf, (Key, String)>> = Mutex::new(BTreeMap::new());

/// The RECORD hash field of `file`'s current bytes, hashed again unless a settled hash of the same
/// [`Key`] is cached (Python hashes on every call; a reinstall or rewrite changes the key). A
/// symlink is an error, as it refuses the pure identity.
fn digest(file: &Path) -> io::Result<String> {
    let meta = fs::symlink_metadata(file)?;
    if meta.is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let key = Key::of(&meta);
    let mut digests = DIGESTS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, hash)) = digests.get(file).filter(|(cached, _)| *cached == key) {
        return Ok(hash.clone());
    }
    let hash = record_field(sha256_reader(fs::File::open(file)?)?);
    if key.settled() {
        digests.insert(file.to_owned(), (key, hash.clone()));
    } else {
        digests.remove(file);
    }
    Ok(hash)
}

/// A RECORD hash field: `sha256=` and the digest in URL-safe base64 without padding.
pub fn record_hash(data: &[u8]) -> String {
    record_field(sha256_digest(data))
}

fn record_field(hash: [u8; 32]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut field = String::from("sha256=");
    for chunk in hash.chunks(3) {
        let bits = chunk.iter().enumerate().fold(0u32, |bits, (i, byte)| {
            bits | u32::from(*byte) << (16 - 8 * i)
        });
        for i in 0..=chunk.len() {
            field.push(char::from(ALPHABET[(bits >> (18 - 6 * i) & 63) as usize]));
        }
    }
    field
}

#[cfg(test)]
mod tests {
    use super::*;

    /// rglob enters a junction (a directory to CPython), never a directory symbolic link (lane
    /// winparity, w84 TRUST-5).
    #[cfg(windows)]
    #[test]
    fn the_code_walk_enters_a_junction_but_not_a_directory_link() {
        let base = std::env::temp_dir().join(format!("pietto-code-walk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        for dir in ["pkg/real", "joined", "linked"] {
            fs::create_dir_all(base.join(dir)).unwrap();
        }
        for file in ["pkg/real/a.py", "joined/b.py", "linked/c.py"] {
            fs::write(base.join(file), b"").unwrap();
        }
        let package = base.join("pkg");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(package.join("j"))
            .arg(base.join("joined"))
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        std::os::windows::fs::symlink_dir(base.join("linked"), package.join("l")).unwrap();
        let found = code(&package).unwrap();
        assert_eq!(
            found,
            BTreeSet::from([
                package.join("real").join("a.py"),
                package.join("j").join("b.py")
            ])
        );
        let _ = fs::remove_dir_all(&base);
    }

    /// A settled file's digest is cached and reused while its key holds; RECORD is still read and
    /// compared on every call; a rewrite changes the key and hashes again.
    #[test]
    fn a_settled_digest_is_reused_until_the_file_changes() {
        let site = std::env::temp_dir().join(format!("pietto-identity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&site);
        fs::create_dir_all(site.join("drv")).unwrap();
        fs::create_dir_all(site.join("drv-1.0.dist-info")).unwrap();
        fs::write(site.join("drv/lib.so"), b"driver bytes").unwrap();
        fs::write(site.join("drv-1.0.dist-info/METADATA"), "Version: 1.0\n").unwrap();
        let library = site.join("drv/lib.so").canonicalize().unwrap();
        let record = |hash: &str| {
            let text = format!("drv/lib.so,{hash},12\n");
            fs::write(site.join("drv-1.0.dist-info/RECORD"), text).unwrap();
        };
        let loads = || recorded_library(&library, "drv", "1.0");
        let cached = || {
            DIGESTS
                .lock()
                .unwrap()
                .get(&library)
                .map(|entry| entry.1.clone())
        };
        let hash = record_hash(b"driver bytes");
        record(&hash);
        // Too fresh to trust its key: hashed, not cached.
        assert!(loads());
        assert_eq!(cached(), None);
        std::thread::sleep(SETTLE + Duration::from_millis(200));
        assert!(loads());
        assert_eq!(cached(), Some(hash.clone()));
        // RECORD is read again: a row that no longer matches refuses, the restored row passes.
        record("sha256=other");
        assert!(!loads());
        record(&hash);
        assert!(loads());
        // The cached digest is what is compared while the key holds.
        DIGESTS.lock().unwrap().get_mut(&library).unwrap().1 = "sha256=other".into();
        assert!(!loads());
        // A rewrite (same length) changes the key: hashed again, not taken from the cache.
        fs::write(&library, b"driver bytez").unwrap();
        record(&record_hash(b"driver bytez"));
        assert!(loads());
        assert_eq!(cached(), None);
        record(&hash);
        assert!(!loads());
        fs::remove_dir_all(&site).unwrap();
    }
}
