//! Compiles routes.txt into the extension, so the route table is part of the native bytes
//! (and so of the code identity). A malformed, unsorted or repeated key fails the build.
//!
//! Also computes the native build's code identity (lead ruling R-W9-33, blueprint 3.7):
//! SHA-256 of the domain tag `pietto.compiled-native-build.v1\0` (the pure build's stays
//! `pietto.compiled-semantic-code.v1\0`, in `project_compiled_loading.py`) followed by three
//! sections, each a label and its entries; every label, path and value is preceded by its
//! byte length as 8 big-endian bytes (the pure digest's framing):
//! - `workspace`: `Cargo.lock`, the workspace `Cargo.toml` and every file of each workspace
//!   crate in this crate's normal dependency closure (this crate included, the top-level
//!   `tests`, `benches` and `examples` directories left out), by path relative to the
//!   workspace root; third-party crates are pinned by the lock's checksums;
//! - `shim`: the wheel's Python files, `src/pietto/**/*.py` beside the workspace (maturin's
//!   `python-source`), by path relative to `src`; none in a workspace-only build;
//! - `build`: `features` (this crate's, sorted, one per line), `profile`, `rustc`
//!   (`rustc -vV`) and `target`.
//!
//! Paths are `/`-joined and sorted by bytes. A symlink among the inputs fails the build, as it
//! refuses the pure identity. The digest is compiled in as `CODE_IDENTITY` and, when there is a
//! `src/pietto`, written to the implementation marker `src/pietto/_native.marker`, which
//! `[tool.maturin] include` packs next to the extension; the extension's `code_identity()`
//! gives it while both, every `.py` file the RECORD lists and the ANTLR runtime's hold their
//! recorded bytes (lead ruling R-W9-52), and otherwise the digest of the installed code
//! (R-W9-53).

use pietto_toml::value::{Table, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

const SEAMS: [&str; 6] = ["pure", "parse", "file", "project", "exec", "api"];
const TAG: &[u8] = b"pietto.compiled-native-build.v1\0";

fn main() {
    let text = fs::read_to_string("routes.txt").expect("routes.txt");
    let keys: Vec<&str> = text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    for key in &keys {
        let well_formed = key.split_once('.').is_some_and(|(seam, name)| {
            SEAMS.contains(&seam)
                && !name.is_empty()
                && key
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        });
        assert!(well_formed, "bad route key {key:?} in routes.txt");
    }
    assert!(
        keys.windows(2).all(|pair| pair[0] < pair[1]),
        "routes.txt must be sorted without repeats"
    );
    // A build script learns OUT_DIR, its manifest dir and the build facts from its environment;
    // product code never reads them.
    let env = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
    let out = PathBuf::from(env("OUT_DIR"));
    let table = format!(
        "/// Route keys this build claims, from routes.txt.\npub const ROUTES: &[&str] = &{keys:?};\n"
    );
    fs::write(out.join("routes.rs"), table).expect("write routes.rs");

    let root = PathBuf::from(env("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root");
    let src = root.parent().expect("workspace parent").join("src");
    let shim = src.join("pietto");
    let mut workspace = BTreeMap::new();
    for name in ["Cargo.lock", "Cargo.toml"] {
        println!("cargo:rerun-if-changed={}", root.join(name).display());
        workspace.insert(name.to_owned(), read(&root.join(name)));
    }
    for dir in closure(&root, "crates/pietto-native") {
        let dir = root.join(dir);
        println!("cargo:rerun-if-changed={}", dir.display());
        let skip = ["tests", "benches", "examples"].map(|top| dir.join(top));
        files(
            &root,
            &dir,
            &|path| !skip.iter().any(|top| top == path),
            &mut workspace,
        );
    }
    let mut python = BTreeMap::new();
    if shim.is_dir() {
        println!("cargo:rerun-if-changed={}", shim.display());
        let py = |path: &Path| path.is_dir() || path.extension().is_some_and(|e| e == "py");
        files(&src, &shim, &py, &mut python);
    }
    let rustc = std::process::Command::new(env("RUSTC"))
        .arg("-vV")
        .output()
        .expect("rustc -vV");
    assert!(rustc.status.success(), "rustc -vV failed");
    let mut features: Vec<String> = std::env::vars()
        .filter_map(|(name, _)| name.strip_prefix("CARGO_FEATURE_").map(str::to_owned))
        .collect();
    features.sort();
    let build = BTreeMap::from([
        ("features".to_owned(), features.join("\n").into_bytes()),
        ("profile".to_owned(), env("PROFILE").into_bytes()),
        ("rustc".to_owned(), rustc.stdout),
        ("target".to_owned(), env("TARGET").into_bytes()),
    ]);
    let mut stream = TAG.to_vec();
    for (label, entries) in [("workspace", workspace), ("shim", python), ("build", build)] {
        framed(&mut stream, label.as_bytes());
        for (path, data) in entries {
            framed(&mut stream, path.as_bytes());
            framed(&mut stream, &data);
        }
    }
    let identity = pyvalue::hashlib::sha256_hexdigest(&stream);
    fs::write(
        out.join("identity.rs"),
        format!(
            "/// This build's code identity (build.rs).\npub const CODE_IDENTITY: &str = {identity:?};\n"
        ),
    )
    .expect("write identity.rs");
    let marker = shim.join("_native.marker");
    // Rewriting an unchanged marker would make cargo rerun this script on every build.
    if shim.is_dir() && fs::read(&marker).ok().as_deref() != Some(identity.as_bytes()) {
        fs::write(&marker, &identity).expect("write the implementation marker");
    }
}

/// `len(data).to_bytes(8, "big") + data`.
fn framed(stream: &mut Vec<u8>, data: &[u8]) {
    stream.extend_from_slice(&(data.len() as u64).to_be_bytes());
    stream.extend_from_slice(data);
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn manifest(root: &Path, dir: &str) -> Table {
    let path = root.join(dir).join("Cargo.toml");
    let text = String::from_utf8(read(&path)).expect("UTF-8 manifest");
    pietto_toml::tomllib::loads(&text, pietto_toml::RECURSION_LIMIT).expect("manifest TOML")
}

/// The workspace crates `start` reaches through `[dependencies]` (target-specific ones too) by
/// path, as `/`-joined directories relative to the workspace root, `start` included.
fn closure(root: &Path, start: &str) -> Vec<String> {
    let workspace = manifest(root, ".");
    let inherited = match workspace.get("workspace") {
        Some(Value::Table(table)) => match table.get("dependencies") {
            Some(Value::Table(dependencies)) => dependencies.clone(),
            _ => Table::new(),
        },
        _ => Table::new(),
    };
    let mut seen = Vec::new();
    let mut pending = vec![start.to_owned()];
    while let Some(dir) = pending.pop() {
        if seen.contains(&dir) {
            continue;
        }
        let crate_manifest = manifest(root, &dir);
        let mut tables = vec![crate_manifest.get("dependencies")];
        if let Some(Value::Table(targets)) = crate_manifest.get("target") {
            for target in targets.values() {
                if let Value::Table(target) = target {
                    tables.push(target.get("dependencies"));
                }
            }
        }
        for table in tables.into_iter().flatten() {
            let Value::Table(table) = table else { continue };
            for (name, spec) in table {
                let Value::Table(spec) = spec else { continue };
                let (base, spec) = match (spec.get("workspace"), inherited.get(name)) {
                    (Some(Value::Bool(true)), Some(Value::Table(spec))) => (".", spec),
                    _ => (dir.as_str(), spec),
                };
                if let Some(Value::Str(path)) = spec.get("path") {
                    pending.push(normal(&Path::new(base).join(path)));
                }
            }
        }
        seen.push(dir);
    }
    seen.sort();
    seen
}

/// `a/./b/../c` as `a/c`; a path leaving the workspace fails the build.
fn normal(path: &Path) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                assert!(
                    parts.pop().is_some(),
                    "path dependency outside the workspace: {path:?}"
                );
            }
            Component::Normal(name) => parts.push(name.to_str().expect("UTF-8 path")),
            _ => {}
        }
    }
    parts.join("/")
}

/// Every file under `dir` that `keep` keeps (a directory it drops is not entered), keyed by its
/// `/`-joined path relative to `base`.
fn files(
    base: &Path,
    dir: &Path,
    keep: &dyn Fn(&Path) -> bool,
    into: &mut BTreeMap<String, Vec<u8>>,
) {
    let entries = fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
    for entry in entries {
        let path = entry.expect("directory entry").path();
        let kind = fs::symlink_metadata(&path).expect("metadata").file_type();
        // Any symlink met fails the build, as a symlinked `.py` refuses the pure identity.
        assert!(
            !kind.is_symlink(),
            "symlink in the code identity: {}",
            path.display()
        );
        if !keep(&path) {
            continue;
        }
        if kind.is_dir() {
            files(base, &path, keep, into);
        } else {
            let relative = path.strip_prefix(base).expect("under base");
            into.insert(normal(relative), read(&path));
        }
    }
}
