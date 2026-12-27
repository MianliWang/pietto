//! `pietto package pack | repin | update` (Q16c, T11 and T12): a package's stream and pin from its
//! directory; new pins for the edited packages of a project's tree, written into every manifest
//! that declares them; and another version of one package. Only `update` contacts a host, and only
//! in the native shell: here are its arguments, and what it shares with `repin`.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;

use pietto_argparse::argparse::{Arg, ArgumentParser, Nargs};
use pietto_cli_text::cli_json::{json_object, json_str, render_json_document};
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_commands::{
    PackageCommandError, RepinPlan, RewrittenFile, UpdateTarget, pack_package, plan_repin,
};
use pietto_package::_project::package_load_plan::_coordinate_text;
use pietto_package::_project::package_manifest::{
    _CONTENT_SHA256_PIN, _is_strict_semver, PackageCoordinate, PackageManifestDependency,
};
use pietto_package::py::StrOrPath;
use pietto_project_base::_project::path_trust::{_lstat_state, ProjectPinnedRoot};
use pyvalue::PyStr;
use pyvalue::json::Value;

use super::{
    _EXIT_USAGE_ERROR, _FORMAT_JSON, _FORMAT_TEXT, _escape_cli_text, _write_stderr, _write_stdout,
    CliFailure, Namespace, Out, ReadFile, UpdateRequest, ns_list, ns_str, os_path, path_of,
};

pub mod changes;

/// The Python frames below `check --project`'s own load, as `pietto fetch` counts them.
pub const FRAMES: u32 = 1000 - 7;

/// The `package` command group of the `pietto` parser.
pub(super) fn configure(parser: &mut ArgumentParser, columns: i64) {
    let Some(group) = parser.add_parser(
        "package",
        Some("pack a package directory into its stream, or re-pin or update a project's packages"),
    ) else {
        return;
    };
    group.add_subparsers(Some("package_command"), columns);
    if let Some(pack) = group.add_parser(
        "pack",
        Some("write the stream of one package directory and print its pin"),
    ) {
        pack.add_argument(
            Arg::positional("directory")
                .type_(super::PATH)
                .metavar("DIR")
                .help("the package directory, which holds pietto-package.toml"),
        );
        pack.add_argument(
            Arg::option(&["--output"])
                .required()
                .metavar("FILE")
                .help("new file to write the stream to, outside DIR"),
        );
    }
    if let Some(repin) = group.add_parser(
        "repin",
        Some("write the new pins of edited packages into every manifest that declares them"),
    ) {
        repin.add_argument(
            Arg::option(&["--project"])
                .type_(super::PROJECT_ROOT_ARGUMENT)
                .required()
                .metavar("ROOT")
                .help("explicit schema 4 project root"),
        );
        repin.add_argument(super::format_argument(_FORMAT_TEXT));
        repin.add_argument(
            Arg::positional("packages")
                .nargs(Nargs::OneOrMore)
                .metavar("NS/NAME")
                .help("an edited package of the project"),
        );
    }
    if let Some(update) = group.add_parser(
        "update",
        Some("replace one dependency package by another version from its pinned stream"),
    ) {
        update.add_argument(
            Arg::option(&["--project"])
                .type_(super::PROJECT_ROOT_ARGUMENT)
                .required()
                .metavar("ROOT")
                .help("explicit schema 4 project root"),
        );
        update.add_argument(
            Arg::positional("package")
                .metavar("NS/NAME")
                .help("a dependency package of the project"),
        );
        update.add_argument(
            Arg::option(&["--version"])
                .required()
                .metavar("V")
                .help("the version to take"),
        );
        update.add_argument(
            Arg::option(&["--from"])
                .append()
                .required()
                .metavar("LOCATION")
                .help("a local directory or https location of streams named by their pins; repeatable"),
        );
        update.add_argument(
            Arg::option(&["--pin"])
                .metavar("SHA")
                .help("the pin of the stream to take; an https location needs it"),
        );
        update.add_argument(Arg::option(&["--ca-file"]).metavar("FILE").help(
            "the PEM certificates that https locations must chain to; the only trusted roots",
        ));
        update.add_argument(super::format_argument(_FORMAT_TEXT));
    }
}

pub(super) fn run(args: &Namespace, parser: &ArgumentParser, columns: i64) -> Out<i64> {
    match ns_str(args, "package_command")
        .and_then(|c| c.as_str().map(str::to_owned))
        .as_deref()
    {
        Some("pack") => pack(args),
        Some("repin") => repin(args),
        Some("update") => update(args, parser, columns),
        _ => {
            let usage = parser
                .subparser("package")
                .map(|p| p.format_usage(columns))
                .unwrap_or_default();
            _write_stderr(&format!(
                "{usage}pietto package: error: the following arguments are required: \
                 {{pack,repin,update}}\n"
            ));
            Ok(_EXIT_USAGE_ERROR)
        }
    }
}

/// One refusal of `command`, on stderr.
pub fn refuse(command: &str, kind: &str, text: &str) -> i64 {
    _write_stderr(&format!(
        "pietto package {command}: error: {kind}: {}\n",
        _escape_cli_text(text)
    ));
    _EXIT_USAGE_ERROR
}

/// `error` as `command` prints it.
pub fn refuse_error(command: &str, error: &PackageCommandError) -> i64 {
    match error {
        PackageCommandError::Refused { kind, text } => refuse(command, kind, text),
        PackageCommandError::Loader(errors) => {
            for error in errors {
                super::_print_project_error(error);
            }
            _EXIT_USAGE_ERROR
        }
    }
}

fn pack(args: &Namespace) -> Out<i64> {
    let directory = os_path(&path_of(&ns_str(args, "directory").unwrap_or_default()))?;
    let output = os_path(&path_of(&ns_str(args, "output").unwrap_or_default()))?;
    let packed = match pack_package(&directory, FRAMES) {
        Ok(packed) => packed,
        Err(error) => return Ok(refuse_error("pack", &error)),
    };
    if let Err(text) = create(&output, &packed.canonical_path, &packed.stream) {
        let text = format!("{} {text}", output.display());
        return Ok(refuse("pack", "package_input", &text));
    }
    _write_stdout(format!("{}\n", packed.pin).as_bytes())?;
    Ok(0)
}

/// Write the new file `output`, which is not in `package`, and leave none when a write fails.
fn create(output: &Path, package: &Path, stream: &[u8]) -> Result<(), &'static str> {
    const FAILED: &str = "could not be written.";
    let parent = match output.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let parent = pietto_project_base::_project::path_trust::realpath_strict(parent)
        .map_err(|_| "is in no existing directory.")?;
    if parent.starts_with(package) {
        return Err("is inside the package directory; name a file outside it.");
    }
    // A link at the name, dangling or not, exists too.
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => "exists; name a new file.",
            _ => FAILED,
        })?;
    file.write_all(stream).map_err(|_| {
        let _ = std::fs::remove_file(output);
        FAILED
    })
}

fn repin(args: &Namespace) -> Out<i64> {
    let root = path_of(&ns_str(args, "project").unwrap_or_default());
    let mut named = Vec::new();
    for package in ns_list(args, "packages") {
        match package.as_str() {
            Some(text) => named.push(text.to_owned()),
            None => {
                return Ok(refuse(
                    "repin",
                    "package_input",
                    "NS/NAME must be UTF-8 text.",
                ));
            }
        }
    }
    let config = load_project_config(&StrOrPath::Path(os_path(&root)?), FRAMES);
    let plan = match plan_repin(&config, &named, FRAMES) {
        Ok(plan) => plan,
        Err(error) => return Ok(refuse_error("repin", &error)),
    };
    let failed = "The project does not check with the new pins; the old ones go back.";
    if !write_and_check("repin", &root, &plan, failed, &|| false) {
        return Ok(_EXIT_USAGE_ERROR);
    }
    report(&plan, None, is_json(args))?;
    Ok(0)
}

fn is_json(args: &Namespace) -> bool {
    ns_str(args, "format").is_some_and(|format| format == _FORMAT_JSON)
}

/// The arguments of `update`, checked, for the native shell, which runs it through pietto-fetch.
fn update(args: &Namespace, parser: &ArgumentParser, columns: i64) -> Out<i64> {
    let given = |name: &str| ns_str(args, name).unwrap_or_default();
    let refused = |text: &str| Ok(refuse("update", "package_input", text));
    let Some(package) = given("package").as_str().map(str::to_owned) else {
        return refused("NS/NAME must be UTF-8 text.");
    };
    let version = given("version");
    let Some(version) = version
        .as_str()
        .filter(|version| _is_strict_semver(version))
    else {
        return refused("--version must be a strict SemVer 2.0.0 version.");
    };
    let pin = match ns_str(args, "pin") {
        None => None,
        Some(pin) => match pin.as_str().filter(|pin| _CONTENT_SHA256_PIN(pin)) {
            Some(pin) => Some(pin.to_owned()),
            None => return refused("--pin must be exactly 64 lowercase hexadecimal characters."),
        },
    };
    let project = path_of(&given("project"));
    let request = UpdateRequest {
        project_path: os_path(&project)?,
        project,
        package,
        version: version.to_owned(),
        pin,
        locations: ns_list(args, "from"),
        ca_file: ns_str(args, "ca_file"),
        json: is_json(args),
    };
    if super::_await_update(request) {
        return Ok(0);
    }
    let usage = parser
        .subparser("package")
        .and_then(|package| package.subparser("update"))
        .map(|update| update.format_usage(columns))
        .unwrap_or_default();
    _write_stderr(&format!(
        "{usage}pietto package update: error: update needs the pietto package's native shell\n"
    ));
    Ok(_EXIT_USAGE_ERROR)
}

/// Write the files of `plan` and check the project `root` as `check --project` does; when it
/// checks, its warnings are printed. False when a file cannot be written, when the project does
/// not check (`failed` says so, before check's own lines) or when `interrupted`, which is asked
/// before each write and after the check, answers true: then every file has its old bytes again.
pub fn write_and_check(
    command: &str,
    root: &PyStr,
    plan: &RepinPlan,
    failed: &str,
    interrupted: &dyn Fn() -> bool,
) -> bool {
    for (written, file) in plan.files.iter().enumerate() {
        let done = !interrupted() && {
            let replaced = replace(&plan.pinned_root, file, false);
            if let Err(error) = &replaced {
                let text = format!("{}: {}", file.path, super::_cli_error_message(error, None));
                refuse(command, "package_manifest", &text);
            }
            replaced.is_ok()
        };
        if !done {
            restore(command, plan, written);
            return false;
        }
    }
    let (checked, _, stderr) =
        super::capture(|| super::_run_project_check(root, _FORMAT_TEXT, &[]));
    let checks = matches!(checked, Ok(0));
    if !checks {
        refuse(command, "package_check", failed);
        let _ = super::_emit(false, &stderr);
    }
    if !checks || interrupted() {
        restore(command, plan, plan.files.len());
        return false;
    }
    let _ = super::_emit(false, &stderr);
    true
}

/// Replace `file`'s old bytes with its new ones, or, with `back`, its new bytes with the old.
fn replace(
    pinned: &Arc<ProjectPinnedRoot>,
    file: &RewrittenFile,
    back: bool,
) -> Result<(), CliFailure> {
    let (content, data, opened) = if back {
        let state = _lstat_state(&file.canonical_path).map_err(super::trust_failure)?;
        (&file.new, &file.old, state)
    } else {
        (&file.old, &file.new, file.opened)
    };
    let read = ReadFile {
        path: &file.canonical_path,
        content,
        opened,
        noun: "file",
        changed: "file changed while it was re-pinned; the file was not changed",
    };
    let directory = super::_supports_project_fmt_directory_writes()
        .then(|| (Arc::clone(pinned), file.directory));
    super::replace_read_file(&read, data, directory.as_ref())
}

/// Put back the first `written` files, newest first.
fn restore(command: &str, plan: &RepinPlan, written: usize) {
    for file in plan.files.iter().take(written).rev() {
        if let Err(error) = replace(&plan.pinned_root, file, true) {
            let text = format!(
                "{} keeps its new pins and could not be restored: {}",
                file.path,
                super::_cli_error_message(&error, None)
            );
            refuse(command, "package_manifest", &text);
        }
    }
}

/// The package that `update` put in the place of `target`.
pub struct Updated<'a> {
    pub target: &'a UpdateTarget,
    pub version: &'a str,
    pub pin: &'a str,
    /// The packages, with their directories, that came with the version.
    pub placed: Vec<(&'a PackageManifestDependency, &'a str)>,
    /// The packages, with their directories, that nothing declares any more.
    pub undeclared: Vec<(&'a PackageCoordinate, &'a str)>,
    /// What the version changes; `None` where nothing could be compared.
    pub changes: Option<&'a changes::Compared>,
}

/// What `repin`, or `update` with `updated`, did.
///
/// # Errors
/// The write's.
pub fn report(plan: &RepinPlan, updated: Option<&Updated<'_>>, json: bool) -> Out<()> {
    if json {
        let packages = plan.packages.iter().map(|package| {
            json_object([
                ("namespace", json_str(package.namespace.as_str())),
                ("name", json_str(package.name.as_str())),
                ("version", json_str(package.version.as_str())),
                ("path", json_str(package.path.as_str())),
                (
                    "old_pins",
                    Value::Array(
                        package
                            .old_pins
                            .iter()
                            .map(|p| json_str(p.as_str()))
                            .collect(),
                    ),
                ),
                ("new_pin", json_str(package.new_pin.as_str())),
            ])
        });
        let format = ("format", json_str("pietto.package-update.v1"));
        let packages = ("packages", Value::Array(packages.collect()));
        let document = match updated {
            None => json_object([format, ("command", json_str("repin")), packages]),
            Some(updated) => {
                let (target, old) = (updated.target, updated.target.coordinate());
                let [compared, exports, contracts, readers] = changes::members(updated.changes);
                let changed = json_object([
                    ("namespace", json_str(old.identity.namespace.as_str())),
                    ("name", json_str(old.identity.name.as_str())),
                    ("path", json_str(target.mount())),
                    ("old_version", json_str(old.exact_version.as_str())),
                    ("new_version", json_str(updated.version)),
                    ("old_pin", json_str(target.pin())),
                    ("new_pin", json_str(updated.pin)),
                ]);
                let placed = updated.placed.iter().map(|(package, path)| {
                    json_object([
                        ("namespace", json_str(package.namespace.as_str())),
                        ("name", json_str(package.name.as_str())),
                        ("version", json_str(package.version.as_str())),
                        ("path", json_str(*path)),
                        ("pin", json_str(package.sha256.as_str())),
                    ])
                });
                let undeclared = updated.undeclared.iter().map(|(package, path)| {
                    json_object([
                        ("namespace", json_str(package.identity.namespace.as_str())),
                        ("name", json_str(package.identity.name.as_str())),
                        ("version", json_str(package.exact_version.as_str())),
                        ("path", json_str(*path)),
                    ])
                });
                json_object([
                    format,
                    ("command", json_str("update")),
                    ("updated", changed),
                    ("placed", Value::Array(placed.collect())),
                    packages,
                    ("undeclared", Value::Array(undeclared.collect())),
                    compared,
                    exports,
                    contracts,
                    readers,
                ])
            }
        };
        return match render_json_document(&document) {
            Ok(text) => _write_stdout(text.as_bytes()),
            Err(error) => super::uncaught(error),
        };
    }
    let mut lines = String::new();
    if let Some(Updated {
        target,
        version,
        pin,
        ..
    }) = updated
    {
        let old = target.coordinate();
        let coordinate = _escape_cli_text(&format!(
            "{}/{}@{}",
            old.identity.namespace, old.identity.name, old.exact_version
        ));
        let path = _escape_cli_text(target.mount());
        lines.push_str(&if target.pin() == *pin {
            format!("unchanged {coordinate} at {path} {pin}\n")
        } else {
            let old_pin = target.pin();
            format!("updated {coordinate} -> {version} at {path} {old_pin} -> {pin}\n")
        });
    }
    for (package, path) in updated.iter().flat_map(|updated| &updated.placed) {
        let coordinate = _escape_cli_text(&format!(
            "{}/{}@{}",
            package.namespace, package.name, package.version
        ));
        let (path, pin) = (_escape_cli_text(path), &package.sha256);
        lines.push_str(&format!("placed {coordinate} at {path} {pin}\n"));
    }
    for package in &plan.packages {
        let coordinate = _escape_cli_text(&format!(
            "{}/{}@{}",
            package.namespace, package.name, package.version
        ));
        let path = _escape_cli_text(&package.path);
        let (old, new) = (package.old_pins.join(", "), &package.new_pin);
        lines.push_str(&if old == *new {
            format!("unchanged {coordinate} at {path} {new}\n")
        } else {
            format!("repinned {coordinate} at {path} {old} -> {new}\n")
        });
    }
    for (package, path) in updated.iter().flat_map(|updated| &updated.undeclared) {
        let coordinate = _escape_cli_text(&_coordinate_text(package));
        let path = _escape_cli_text(path);
        lines.push_str(&format!("undeclared {coordinate} at {path}\n"));
    }
    if let Some(updated) = updated {
        let package = &updated.target.coordinate().identity;
        let package = format!("{}/{}", package.namespace, package.name);
        lines.push_str(&changes::text(updated.changes, &package));
    }
    super::_write_stdout_py(&PyStr::from(lines))
}
