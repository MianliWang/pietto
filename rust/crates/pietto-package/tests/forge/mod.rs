//! Forge fixtures of the pkg group (`stage2/lanes/L5-FORGE-INDEX.md` §3): the forging helpers
//! (`replace!`, `forged!`, the list mutators, `assert_py_err!`), a unique temporary directory,
//! and builders from source text that mirror the Python helpers the package tests call
//! (`_activation`, `_valid_manifest`, `_pietto_project_requirements`,
//! `_pietto_project_extension_selectors`, `_write_package`, `_load`).
//!
//! Every pkg-group crate above `pietto-package` (capability, explain, project, metadata) takes it
//! with `#[path = "../../pietto-package/tests/forge/mod.rs"] mod forge;` at its test binary's
//! root, plus the dev-dependencies `regex` and `pietto-project-base`; a crate below
//! `pietto-package` first takes `pietto-package` as a dev-dependency (INDEX §3).
#![allow(dead_code, unused_imports, unused_macros)]

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_package::_project::package_loader::{
    _compute_package_content_sha256, _load_root_package, LoadedRootPackage,
};
use pietto_package::_project::package_locator::_locate_root_package;
use pietto_package::_project::package_manifest::{
    _validate_root_package_manifest, ValidatedRootPackage,
};
use pietto_project_base::_project::path_trust::_pin_project_root;
use pietto_project_core::_project::model::{
    ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectRootPackageActivation,
};
use pyvalue::{PyError, PyErrorKind};

/// The frames the product's entry points leave the package readers (`capinspect_oracle.rs`).
pub const FRAMES: u32 = 990;
/// `SOURCE` of the helpers: the one module every written package carries as `main.pietto`.
pub const SOURCE: &[u8] = b"shape Row:\n    id: Int\n";
pub const MANIFEST_PATH: &str = "pietto-package.toml";

// ---------------------------------------------------------------------------------------------
// Forging helpers

/// `with pytest.raises(Kind, match=pattern)`: the refusal's kind and, when given, the pattern
/// searched (`re.search`) in its message. Returns the error.
macro_rules! assert_py_err {
    ($result:expr, $kind:ident $(,)?) => {
        $crate::forge::py_err(&$result, pyvalue::PyErrorKind::$kind, None)
    };
    ($result:expr, $kind:ident, $pattern:expr $(,)?) => {
        $crate::forge::py_err(&$result, pyvalue::PyErrorKind::$kind, Some($pattern))
    };
}
pub(crate) use assert_py_err;

#[track_caller]
pub fn py_err<T: std::fmt::Debug>(
    result: &Result<T, PyError>,
    kind: PyErrorKind,
    pattern: Option<&str>,
) -> PyError {
    let error = match result {
        Ok(value) => panic!("expected {kind:?}, got Ok({value:?})"),
        Err(error) => error.clone(),
    };
    assert_eq!(error.kind, kind, "{}", error.message);
    if let Some(pattern) = pattern {
        let regex = regex::Regex::new(pattern).expect("a Python-compatible pattern");
        assert!(
            regex.is_match(&error.message),
            "{:?} does not match {pattern:?}",
            error.message
        );
    }
    error
}

/// `dataclasses.replace(base, field=value, ...)`: a clone of `base` (a value; `*arc` for an
/// `Arc`) with the fields set, through the type's `__post_init__`, which Python re-runs.
macro_rules! replace {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = ::std::clone::Clone::clone(&$base);
        $(forged.$field = $value;)+
        forged.__post_init__().map(|()| forged)
    }};
}
pub(crate) use replace;

/// `object.__setattr__(base, field, value)`: a clone with the fields set and no check.
macro_rules! forged {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = ::std::clone::Clone::clone(&$base);
        $(forged.$field = $value;)+
        forged
    }};
}
pub(crate) use forged;

/// The list forgeries: `items[1:]`.
pub fn drop_first<T: Clone>(items: &[T]) -> Vec<T> {
    items[1..].to_vec()
}

/// `items[:-1]`.
pub fn drop_last<T: Clone>(items: &[T]) -> Vec<T> {
    items[..items.len() - 1].to_vec()
}

/// `(*items, items[0])`: the first entry again, after the original.
pub fn dup_first<T: Clone>(items: &[T]) -> Vec<T> {
    let mut forged = items.to_vec();
    forged.push(items[0].clone());
    forged
}

/// `tuple(reversed(items))`.
pub fn reversed<T: Clone>(items: &[T]) -> Vec<T> {
    items.iter().rev().cloned().collect()
}

/// `()`.
pub fn emptied<T>(_items: &[T]) -> Vec<T> {
    Vec::new()
}

/// Entries `i` and `j` exchanged.
pub fn swapped<T: Clone>(items: &[T], i: usize, j: usize) -> Vec<T> {
    let mut forged = items.to_vec();
    forged.swap(i, j);
    forged
}

/// Entry `i` replaced by `f(entry)`.
pub fn with_entry<T: Clone>(items: &[T], i: usize, f: impl FnOnce(&T) -> T) -> Vec<T> {
    let mut forged = items.to_vec();
    forged[i] = f(&items[i]);
    forged
}

/// Entry `i` replaced by entry `i` of another valid structure (a graft across structures).
pub fn graft_from<T: Clone>(items: &[T], i: usize, other: &[T]) -> Vec<T> {
    with_entry(items, i, |_| other[i].clone())
}

/// Python's `hash(value)` for the equality-and-hash properties: the derived `Hash`.
pub fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// `tmp_path`: a fresh directory under the test target's tmp dir, unique per call and process.
pub fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// Runs `f` on a thread with a stack deep enough for the readers' full frame budget in an
/// unoptimized build (about 4 MiB for the deepest parse, `manifest_oracle.rs`).
pub fn on_big_stack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .expect("thread")
        .join()
        .expect("no panic")
}

// ---------------------------------------------------------------------------------------------
// Builders from source text

/// `ProjectRootPackageActivation(path, namespace, name, version, sha256)`, checked.
pub fn activation(
    path: &str,
    namespace: &str,
    name: &str,
    version: &str,
    sha256: &str,
) -> Arc<ProjectRootPackageActivation> {
    let activation = ProjectRootPackageActivation {
        path: path.to_owned(),
        namespace: namespace.to_owned(),
        name: name.to_owned(),
        version: version.to_owned(),
        sha256: Some(sha256.to_owned()),
    };
    activation.__post_init__().expect("a valid activation");
    Arc::new(activation)
}

/// `ProjectDiscoveryError(kind, message, path)`.
pub fn error(
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    path: Option<&str>,
) -> Arc<ProjectDiscoveryError> {
    Arc::new(ProjectDiscoveryError {
        kind,
        message: message.to_owned(),
        path: path.map(pyvalue::PyStr::from),
    })
}

/// The messages of an error tuple (`tuple(error.message for error in result.errors)`).
pub fn messages(errors: &[Arc<ProjectDiscoveryError>]) -> Vec<&str> {
    errors.iter().map(|error| error.message.as_str()).collect()
}

/// `json.dumps(value, ensure_ascii=False)`: the TOML basic string the helpers write.
pub fn toml_string(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// One manifest's source text, field by field: `_valid_manifest` of
/// `test_project_package_manifest.py`, `_manifest` of `test_project_package_assets.py` and of the
/// `_pietto_project_requirements` / `_pietto_project_extension_selectors` helpers.
#[derive(Debug, Clone)]
pub struct Manifest {
    pub schema_version: i64,
    pub namespace: String,
    pub name: String,
    pub version: String,
    /// The order of the four root fields.
    pub root_order: [&'static str; 4],
    /// Raw lines after the root fields (`root_extra`).
    pub root_extra: Vec<String>,
    /// `# comment` after the root fields.
    pub comment: Option<String>,
    pub assets: Vec<(String, String)>,
    pub dependencies: Vec<[String; 5]>,
    /// Each entry's fields in reverse order.
    pub reverse_entry_fields: bool,
    /// Raw TOML blocks after the entries: a declaration, requirements, selectors.
    pub tail: Vec<String>,
}

impl Manifest {
    /// `_valid_manifest()`: schema 1, `example`/`demo`/`not-yet-semver`, one `unknown-kind`
    /// asset and one dependency.
    pub fn valid() -> Self {
        Self {
            schema_version: 1,
            namespace: "example".to_owned(),
            name: "demo".to_owned(),
            version: "not-yet-semver".to_owned(),
            root_order: ["schema_version", "namespace", "name", "version"],
            root_extra: Vec::new(),
            comment: None,
            assets: Vec::new(),
            dependencies: Vec::new(),
            reverse_entry_fields: false,
            tail: Vec::new(),
        }
        .with_assets(&[("unknown-kind", "src/main.pietto")])
        .with_dependencies(&[[
            "dep-ns",
            "dep-name",
            "not-yet-semver",
            "not-yet-sha256",
            "../dependencies/demo",
        ]])
    }

    /// `_manifest(schema_version=...)` of the requirement and selector helpers:
    /// `example`/`root`/`1.0.0` with one `module_source` asset `main.pietto`.
    pub fn package(schema_version: i64) -> Self {
        Self {
            schema_version,
            ..Self::valid()
        }
        .with_coordinate("example", "root", "1.0.0")
        .with_assets(&[("module_source", "main.pietto")])
        .with_dependencies(&[])
    }

    pub fn with_coordinate(mut self, namespace: &str, name: &str, version: &str) -> Self {
        namespace.clone_into(&mut self.namespace);
        name.clone_into(&mut self.name);
        version.clone_into(&mut self.version);
        self
    }

    pub fn with_assets(mut self, assets: &[(&str, &str)]) -> Self {
        self.assets = assets
            .iter()
            .map(|(kind, path)| ((*kind).to_owned(), (*path).to_owned()))
            .collect();
        self
    }

    /// `(namespace, name, version, sha256, path)` rows.
    pub fn with_dependencies(mut self, dependencies: &[[&str; 5]]) -> Self {
        self.dependencies = dependencies
            .iter()
            .map(|row| row.map(str::to_owned))
            .collect();
        self
    }

    pub fn with_tail(mut self, block: impl Into<String>) -> Self {
        self.tail.push(block.into());
        self
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut lines: Vec<String> = self
            .root_order
            .iter()
            .map(|field| {
                let value = match *field {
                    "schema_version" => self.schema_version.to_string(),
                    "namespace" => toml_string(&self.namespace),
                    "name" => toml_string(&self.name),
                    "version" => toml_string(&self.version),
                    other => panic!("unknown root field {other}"),
                };
                format!("{field} = {value}")
            })
            .collect();
        lines.extend(self.root_extra.iter().cloned());
        if let Some(comment) = &self.comment {
            lines.push(format!("# {comment}"));
        }
        let entry = |lines: &mut Vec<String>, header: &str, fields: Vec<(&str, &str)>| {
            lines.extend([String::new(), header.to_owned()]);
            let fields: Vec<_> = if self.reverse_entry_fields {
                fields.into_iter().rev().collect()
            } else {
                fields
            };
            lines.extend(
                fields
                    .into_iter()
                    .map(|(key, value)| format!("{key} = {}", toml_string(value))),
            );
        };
        for (kind, path) in &self.assets {
            entry(
                &mut lines,
                "[[assets]]",
                vec![("kind", kind), ("path", path)],
            );
        }
        for [namespace, name, version, sha256, path] in &self.dependencies {
            let fields = vec![
                ("namespace", namespace.as_str()),
                ("name", name.as_str()),
                ("version", version.as_str()),
                ("sha256", sha256.as_str()),
                ("path", path.as_str()),
            ];
            entry(&mut lines, "[[dependencies]]", fields);
        }
        for block in &self.tail {
            lines.extend([String::new(), block.clone()]);
        }
        (lines.join("\n") + "\n").into_bytes()
    }
}

/// `_pietto_project_requirements._entry(domain, ...)`: one entry's body (no header).
#[derive(Debug, Clone, Default)]
pub struct Entry<'a> {
    pub domain: &'a str,
    pub subject: Option<&'a str>,
    pub operation: Option<&'a str>,
    pub operands: &'a [&'a str],
    pub context: Option<&'a str>,
    pub dialect: Option<&'a str>,
    pub extension: Option<&'a str>,
}

impl Entry<'_> {
    pub fn toml(&self) -> String {
        let mut lines = vec![format!("domain = \"{}\"", self.domain)];
        for (field, value) in [("subject", self.subject), ("operation", self.operation)] {
            if let Some(value) = value {
                lines.push(format!("{field} = \"{value}\""));
            }
        }
        let operands: Vec<String> = self.operands.iter().map(|o| format!("\"{o}\"")).collect();
        lines.push(format!("operands = [{}]", operands.join(", ")));
        for (field, value) in [
            ("context", self.context),
            ("dialect", self.dialect),
            ("extension", self.extension),
        ] {
            if let Some(value) = value {
                lines.push(format!("{field} = \"{value}\""));
            }
        }
        lines.join("\n")
    }
}

/// `_pietto_project_requirements._declaration(*entries, root_body=...)`.
pub fn declaration(entries: &[String], root_body: &[&str]) -> String {
    let mut lines = vec![
        "[capability_requirements]".to_owned(),
        "namespace = \"exact.requirements\"".to_owned(),
        "name = \"runtime\"".to_owned(),
    ];
    lines.extend(root_body.iter().map(|line| (*line).to_owned()));
    for entry in entries {
        lines.extend([
            String::new(),
            "[[capability_requirements.entries]]".to_owned(),
            entry.clone(),
        ]);
    }
    lines.join("\n")
}

/// `_pietto_project_extension_selectors._requirement(domain, operation=..., dialect=...,
/// extension=...)`: one entry with its header; `requirement("extension_signature", "distance",
/// Some("postgresql"), Some("vector"))` is the default.
pub fn requirement(
    domain: &str,
    operation: &str,
    dialect: Option<&str>,
    extension: Option<&str>,
) -> String {
    let mut lines = vec![
        "[[capability_requirements.entries]]".to_owned(),
        format!("domain = \"{domain}\""),
        format!("operation = \"{operation}\""),
        "operands = [\"left\", \"right\"]".to_owned(),
    ];
    if let Some(dialect) = dialect {
        lines.push(format!("dialect = \"{dialect}\""));
    }
    if let Some(extension) = extension {
        lines.push(format!("extension = \"{extension}\""));
    }
    lines.join("\n")
}

/// `_requirement()`.
pub fn default_requirement() -> String {
    requirement(
        "extension_signature",
        "distance",
        Some("postgresql"),
        Some("vector"),
    )
}

/// `_pietto_project_extension_selectors._selector(position, family, ...)`.
#[derive(Debug, Clone)]
pub struct Selector<'a> {
    pub position: i64,
    pub family: &'a str,
    pub physical_name: &'a str,
    pub sql_name: &'a str,
    pub arity: &'a str,
    pub input_types: &'a [(&'a str, &'a str)],
    pub operand_types: &'a [(&'a str, &'a str)],
    pub source_type: (&'a str, &'a str),
    pub target_type: (&'a str, &'a str),
}

impl<'a> Selector<'a> {
    pub fn new(position: i64, family: &'a str) -> Self {
        Self {
            position,
            family,
            physical_name: "vector",
            sql_name: "distance",
            arity: "binary",
            input_types: &[],
            operand_types: &[],
            source_type: ("postgres_builtin", "text"),
            target_type: ("extension_native", "vector"),
        }
    }

    pub fn toml(&self) -> String {
        let mut lines = vec![
            "[[extension_signature_selectors]]".to_owned(),
            format!("requirement_position = {}", self.position),
            format!("family = \"{}\"", self.family),
        ];
        let types = |lines: &mut Vec<String>, header: &str, types: &[(&str, &str)]| {
            for (kind, name) in types {
                lines.extend([
                    String::new(),
                    header.to_owned(),
                    format!("kind = \"{kind}\""),
                    format!("physical_name = \"{name}\""),
                ]);
            }
        };
        match self.family {
            "native_type" => lines.push(format!("physical_name = \"{}\"", self.physical_name)),
            "scalar_function" | "aggregate" => {
                lines.push(format!("sql_name = \"{}\"", self.sql_name));
                types(
                    &mut lines,
                    "[[extension_signature_selectors.input_types]]",
                    self.input_types,
                );
            }
            "operator" => {
                lines.push(format!("operator_name = \"{}\"", self.sql_name));
                lines.push(format!("arity = \"{}\"", self.arity));
                types(
                    &mut lines,
                    "[[extension_signature_selectors.operand_types]]",
                    self.operand_types,
                );
            }
            "cast" => {
                for (header, (kind, name)) in [
                    (
                        "[extension_signature_selectors.source_type]",
                        self.source_type,
                    ),
                    (
                        "[extension_signature_selectors.target_type]",
                        self.target_type,
                    ),
                ] {
                    lines.extend([
                        String::new(),
                        header.to_owned(),
                        format!("kind = \"{kind}\""),
                        format!("physical_name = \"{name}\""),
                    ]);
                }
            }
            _ => {}
        }
        lines.join("\n")
    }
}

/// `_pietto_project_extension_selectors._manifest(schema_version, requirements, selectors)`.
pub fn selector_manifest(
    schema_version: i64,
    requirements: Option<&[String]>,
    selectors: &[String],
) -> Manifest {
    let mut manifest = Manifest::package(schema_version);
    if let Some(requirements) = requirements {
        manifest = manifest.with_tail(
            "[capability_requirements]\nnamespace = \"requirements\"\nname = \"runtime\"",
        );
        for requirement in requirements {
            manifest = manifest.with_tail(requirement.clone());
        }
    }
    for selector in selectors {
        manifest = manifest.with_tail(selector.clone());
    }
    manifest
}

/// `_validated_root(...)`: the root package `_validate_root_package_manifest` accepts.
pub fn validated_root(
    activation: &ProjectRootPackageActivation,
    manifest: &[u8],
) -> Arc<ValidatedRootPackage> {
    let result = _validate_root_package_manifest(activation, manifest, FRAMES);
    assert!(result.ok(), "{:?}", result.errors);
    result.package.expect("a validated root")
}

/// `_write_package(root, package_path, manifest)`: the manifest and `main.pietto` under
/// `root/package_path`; returns the package's content digest.
pub fn write_package(root: &Path, package_path: &str, manifest: &[u8]) -> String {
    let package_root = root.join(package_path);
    std::fs::create_dir_all(&package_root).expect("package dir");
    std::fs::write(package_root.join(MANIFEST_PATH), manifest).expect("manifest");
    std::fs::write(package_root.join("main.pietto"), SOURCE).expect("module");
    _compute_package_content_sha256(manifest, &[("main.pietto", SOURCE)])
}

/// `_load_root(project, package_path, digest)` / `_load(...)`: pin `root`, locate
/// `package_path` activated as `example`/`root`/`1.0.0` with `digest`, and load it.
pub fn load_root(root: &Path, package_path: &str, digest: &str) -> Arc<LoadedRootPackage> {
    let pinned = Arc::new(_pin_project_root(root).expect("a pinned root"));
    let activation = activation(package_path, "example", "root", "1.0.0", digest);
    let located = _locate_root_package(&pinned, &activation);
    assert!(located.ok(), "{:?}", located.errors);
    let loaded = _load_root_package(located.located_root.as_ref().expect("located"), FRAMES);
    assert!(loaded.ok(), "{:?} {:?}", loaded.errors, loaded.diagnostics);
    loaded.loaded_package.expect("a loaded root")
}
