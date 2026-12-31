//! The run (Unix): the `--from` directories held open from run start, the walk, the location
//! reads, the descriptor-relative create-new writes beneath the pinned root, and the cleanup.
//!
//! The walk follows the load plan: top-down, in declaration order, with a visited set of mounts.
//! A present mount is verified by the loader against its declaring pin and walked from its
//! verified manifest; an absent one is read from the first location that holds its stream,
//! decoded and validated in memory, checked by the placement and name rules, created, and then
//! verified and walked as a present one. Any refusal of the loader's stops the walk, and the
//! run-end load (`load_package_compilation`, `check --project`'s front half) reports it in
//! `check`'s own texts: the loader is the only judge of the graph.

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::os::fd::{AsFd as _, OwnedFd};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pietto_cli_core::cli::{self, FetchRequest};
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_compilation::{load_package_compilation, rebased};
use pietto_package::_project::package_load_plan::{
    _coordinate_text, _load_dependency_package, _locate_dependency_package, _package_project_path,
    _validate_dependency_occurrences, LoadedPackage, PackageDependencyOccurrence,
};
use pietto_package::_project::package_loader::{_error, _load_root_package_with};
use pietto_package::_project::package_locator::_locate_root_package;
use pietto_package::_project::package_manifest::_PACKAGE_MANIFEST_FILENAME;
use pietto_package::_project::package_rejection::{_conflict_message, PackageConflictReason};
use pietto_package::_project::package_stream::{
    _PACKAGE_STREAM_BYTE_LIMIT, _decode_package_stream, DecodedPackageStream, PackageStreamError,
};
use pietto_package::py::StrOrPath;
use pietto_project_base::_project::path_trust::{_open_pinned_directory, ProjectPinnedRoot};
use pietto_project_core::_project::model::{
    ProjectConfigLoadResult, ProjectDiscoveryError, ProjectDiscoveryErrorKind,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::module_package_compilation::ProjectPackageCompilation;
use pyvalue::PyStr;
#[cfg(target_os = "linux")]
use rustix::fs::ResolveFlags;
use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;
use rustls::ClientConfig;

use crate::https::{Failure, Get, Resolve, Url, read_ca_file};
use crate::names::name_refusal;
use crate::texts::{
    bad_name, bad_stream, changed, left_alone, left_behind, location_url, needs_sources,
    no_location, not_created, not_regular, outside, over_limit, transport, unreadable,
    unusable_ca_file,
};
use crate::{FETCH, REFUSED, Refusal, print_refusal};

pub(crate) mod update;

/// `check --project`'s frames at `load_project_config` (pietto-project's `_CHECK_FRAMES`), so
/// the run-end load is `check`'s own and a stream decodes under the TOML limits it loads with.
const FRAMES: u32 = 1000 - 7;

/// Fetch's limits per run (TC4) and its deadlines (TT6).
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    /// Packages, present and fetched together; the walk's depth is bounded by it.
    pub(crate) packages: usize,
    /// Stream bytes read.
    pub(crate) bytes: usize,
    /// One GET, from name resolution to the last body byte, within the run's deadline.
    pub(crate) stream: Duration,
    /// The run, from its start; checked only while fetch waits on the network, so a run that
    /// reads only local directories never fails on time.
    pub(crate) run: Duration,
}

/// The slowest packages measured have a 1 MiB manifest (release build, 2.5 GHz Xeon Gold 6248, from
/// a local directory): 17,840 empty modules side by side take 5 s to fetch (decode, write, both
/// loads) and as long to verify when present, and 7,017 modules, each below 46 folders of its own in
/// a directory below 14 names of 255 bytes, 31 s and 29 s. So 128 of them can pass the run's 10
/// minutes, and the next GET then times out. A 64 MiB stream arrives over loopback TLS in 0.04 s and
/// is placed in 0.2 s.
pub(crate) const LIMITS: Limits = Limits {
    packages: 128,
    bytes: 256 << 20,
    stream: Duration::from_secs(60),
    run: Duration::from_secs(600),
};

/// The most names from the project directory down to a file or directory that fetch creates, with
/// room for twenty packages nested in each other. The run keeps the path of each directory that it
/// makes, and a load looks at every directory above each module, so a path of thousands of names,
/// which a small stream can hold, would cost the square of their number.
const DEPTH: usize = 64;

/// No system that fetch runs on opens a path of so many bytes, so no load could read what lies there.
const PATH_BYTES: usize = 4096;

/// Why the walk stopped.
enum Stop {
    /// The loader refuses something; the run-end load reports it in `check`'s texts.
    Judge,
    /// A refused stream or a conflict with a root declaration, at its project-relative path.
    Loader(Vec<Arc<ProjectDiscoveryError>>),
    /// One of fetch's own refusals.
    Refused(Refusal),
    /// The shell's interrupt check answered true.
    Interrupted,
}

/// One `--from`: a directory opened at run start and read relative to its descriptor (L19), or
/// an https location.
enum Location {
    Local { text: PyStr, directory: OwnedFd },
    Https { text: PyStr, url: Url },
}

/// One directory or file this run created, with what proves it is still its own.
struct Created {
    /// The directory of its package, or nothing for one on the way there. All that is in the package
    /// shares it: a copy of a long path for each of 300,000 directories would take gigabytes.
    mount: Rc<str>,
    /// Its path from there: cleanup reaches it again from the root, and names it where it stays.
    path: String,
    /// A directory as it was made, a file as it was written; `None` when that could not be read:
    /// never provably its own.
    stat: Option<Stat>,
    directory: bool,
}

/// Why [`Walk::make_directory`] made no usable directory.
enum Made {
    /// The name exists already (`EEXIST`).
    Exists,
    /// Made, but what is at the name now is not a directory this run can open (TD3).
    Changed,
    /// Not made (TD4).
    Failed,
}

struct Walk<'a> {
    /// The command that runs, as its refusals name it.
    command: &'static str,
    locations: Vec<Location>,
    /// The CA file's client configuration, when `--ca-file` is given.
    tls: Option<Arc<ClientConfig>>,
    /// `--sources`.
    sources: bool,
    resolve: &'a Resolve,
    /// The run's deadline.
    deadline: Instant,
    /// The pinned root, held from the walk's start. Besides it, the `--from` directories and
    /// `watches`, a run holds no descriptor between packages, so their number does not grow with the
    /// packages (cleanup reopens each parent from here).
    root: Option<OwnedFd>,
    interrupted: &'a dyn Fn() -> bool,
    limits: Limits,
    /// In creation order.
    created: Vec<Created>,
    /// Indexes in `created` for directories made on the way to a mount, including
    /// the mount itself, but never an asset directory or a pre-existing directory,
    /// nor one on the way whose creation could not be watched.
    mount_dirs: HashMap<String, usize>,
    /// What proves those directories, from the first one on.
    #[cfg(target_os = "linux")]
    watches: Option<OwnedFd>,
    /// Each mount this run placed, to the location its stream came from.
    placed: HashMap<String, PyStr>,
    packages: usize,
    bytes: usize,
}

struct Frame {
    occurrences: Vec<Arc<PackageDependencyOccurrence>>,
    next: usize,
    /// The parent directory of the root-declared mount the frame's package descends from;
    /// `None` for the root's frame.
    anchor: Option<String>,
}

/// Run start: each `--from` in order is TL3 when malformed, TL5 when https without a CA file,
/// an https location, or a directory held open for the run, else TL2; so a mistyped or
/// unmounted directory stops the run. Then the CA file (TT7).
fn open_locations(
    locations: &[PyStr],
    ca_file: Option<&PyStr>,
) -> Result<(Vec<Location>, Option<Arc<ClientConfig>>), Refusal> {
    let locations = locations
        .iter()
        .map(|text| {
            if let Some(url) = location_url(text, ca_file.is_some())? {
                return Ok(Location::Https {
                    text: text.clone(),
                    url,
                });
            }
            let path = pyvalue::os::fsencode(text).map_err(|_| unreadable(text))?;
            rustix::fs::open(
                &path,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map(|directory| Location::Local {
                text: text.clone(),
                directory,
            })
            .map_err(|_| unreadable(text))
        })
        .collect::<Result<_, _>>()?;
    let tls = ca_file
        .map(|file| {
            let path = pyvalue::os::fsencode(file)
                .map_err(|_| unusable_ca_file(file, &crate::https::CaFileProblem::Read))?;
            read_ca_file(&path).map_err(|problem| unusable_ca_file(file, &problem))
        })
        .transpose()?;
    Ok((locations, tls))
}

pub(crate) fn run(
    request: &FetchRequest,
    interrupted: &dyn Fn() -> bool,
    resolve: &Resolve,
    limits: Limits,
) -> i64 {
    let deadline = Instant::now() + limits.run;
    let (locations, tls) = match open_locations(&request.locations, request.ca_file.as_ref()) {
        Ok(opened) => opened,
        Err(refusal) => {
            print_refusal(FETCH, &refusal);
            return REFUSED;
        }
    };
    let config = load_project_config(&StrOrPath::Path(request.project.clone()), FRAMES);
    let package_tree = config.config.as_ref().is_some_and(|config| {
        config.compilation_mode == ProjectCompilationMode::PackageRoot && config.schema_version == 4
    });
    if config.ok() && !package_tree {
        let config = config.config.as_ref();
        if config.is_some_and(|config| config.root_package.is_some()) {
            // One of schema 3, which `check --project` refuses: in its words.
            let project = pyvalue::os::fsdecode(request.project.as_os_str());
            return cli::_run_project_check(&project, cli::_FORMAT_TEXT, &[]).unwrap_or(REFUSED);
        }
        // A project without a root package declares no dependency.
        return 0;
    }
    let mut walk = Walk {
        command: FETCH,
        locations,
        tls,
        sources: request.sources,
        resolve,
        deadline,
        root: None,
        interrupted,
        limits,
        created: Vec::new(),
        mount_dirs: HashMap::new(),
        #[cfg(target_os = "linux")]
        watches: None,
        placed: HashMap::new(),
        packages: 0,
        bytes: 0,
    };
    match walk.walk(&config) {
        Err(Stop::Refused(refusal)) => print_refusal(FETCH, &refusal),
        Err(Stop::Loader(errors)) => errors.iter().for_each(|e| cli::_print_project_error(e)),
        Err(Stop::Interrupted) => {}
        // The last package's load can take seconds, and this one loads every package again.
        Ok(()) | Err(Stop::Judge) if interrupted() => {}
        Ok(()) | Err(Stop::Judge) => match load_package_compilation(&config, FRAMES) {
            // An interrupt during the run-end load fails the run too, before any line prints.
            Ok(_) if interrupted() => {}
            Ok((compilation, _)) => {
                if let Some(refusal) = walk.misplaced(&compilation) {
                    print_refusal(FETCH, &refusal);
                    walk.cleanup(0);
                    return REFUSED;
                }
                for package in compilation.packages.iter().filter(|package| !package.root) {
                    let coordinate =
                        format!("{}/{}@{}", package.namespace, package.name, package.version);
                    let placed = walk.placed.get(&package.mount);
                    let mut line = PyStr::from(if placed.is_some() {
                        "placed "
                    } else {
                        "present "
                    });
                    line.push_str(&cli::_escape_cli_text(&coordinate));
                    line.push_str(" at ");
                    line.push_str(&cli::_escape_cli_text(&package.mount));
                    if let Some(location) = placed {
                        line.push_str(" from ");
                        line.push_pystr(&cli::_escape_cli_text_py(location));
                    }
                    line.push_str("\n");
                    let _ = cli::_write_stdout_py(&line);
                }
                return 0;
            }
            Err(errors) => errors.iter().for_each(|e| cli::_print_project_error(e)),
        },
    }
    walk.cleanup(0);
    REFUSED
}

/// `mount`'s parent directory, project-relative (`.` for the root).
fn parent(mount: &str) -> &str {
    mount.rsplit_once('/').map_or(".", |(parent, _)| parent)
}

/// The last component of `path`.
fn last(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn beneath(mount: &str, anchor: &str) -> bool {
    anchor == "."
        || mount
            .strip_prefix(anchor)
            .is_some_and(|tail| tail.starts_with('/'))
}

/// `path` joined to `name`, project-relative.
fn join(path: &str, name: &str) -> String {
    if path == "." || path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}/{name}")
    }
}

fn occurrences(package: &LoadedPackage) -> Result<Vec<Arc<PackageDependencyOccurrence>>, Stop> {
    let validated = _validate_dependency_occurrences(package);
    if validated.ok() {
        Ok(validated.occurrences)
    } else {
        Err(Stop::Judge)
    }
}

impl Walk<'_> {
    fn poll(&self) -> Result<(), Stop> {
        if (self.interrupted)() {
            return Err(Stop::Interrupted);
        }
        Ok(())
    }

    /// The walk checks the branch that first places each transitive package. Check every
    /// branch on the verified graph as well, including descendants of a shared package.
    /// Visit each package at most once per distinct root dependency, even with many paths.
    fn misplaced(&self, compilation: &ProjectPackageCompilation) -> Option<Refusal> {
        let packages = &compilation.packages;
        let root = packages.last().expect("the root is last");
        let direct: HashSet<_> = root.dependencies.iter().copied().collect();
        let mut visited = HashSet::new();
        for &branch in &root.dependencies {
            let anchor = parent(&packages[branch].mount);
            let mut pending = vec![branch];
            while let Some(index) = pending.pop() {
                if !visited.insert((branch, index)) {
                    continue;
                }
                let package = &packages[index];
                if !direct.contains(&index)
                    && self.placed.contains_key(&package.mount)
                    && !beneath(&package.mount, anchor)
                {
                    let coordinate =
                        format!("{}/{}@{}", package.namespace, package.name, package.version);
                    return Some(outside(&package.mount, &coordinate, anchor));
                }
                pending.extend(package.dependencies.iter().rev());
            }
        }
        None
    }

    fn walk(&mut self, config: &ProjectConfigLoadResult) -> Result<(), Stop> {
        let (Some(pinned_root), Some(activation)) = (
            config.pinned_root.as_ref(),
            config
                .config
                .as_ref()
                .and_then(|config| config.root_package.as_ref()),
        ) else {
            return Err(Stop::Judge);
        };
        if !config.ok() {
            return Err(Stop::Judge);
        }
        self.root = Some(
            _open_pinned_directory(pinned_root, &pinned_root.canonical_path)
                .map_err(|_| Stop::Judge)?,
        );
        let located = _locate_root_package(pinned_root, activation)
            .located_root
            .ok_or(Stop::Judge)?;
        let root = _load_root_package_with(&located, FRAMES - 1)
            .loaded_package
            .ok_or(Stop::Judge)?;
        let root = LoadedPackage::LoadedRootPackage(root);
        let mut visited = HashSet::from([_package_project_path(&root).to_owned()]);
        let entries = occurrences(&root)?;
        let mut direct = HashMap::new();
        for entry in &entries {
            direct
                .entry(entry.resolved_project_path.clone())
                .or_insert_with(|| Arc::clone(entry));
        }
        let mut stack = vec![Frame {
            occurrences: entries,
            next: 0,
            anchor: None,
        }];
        while let Some(frame) = stack.last_mut() {
            let Some(occurrence) = frame.occurrences.get(frame.next).cloned() else {
                stack.pop();
                continue;
            };
            frame.next += 1;
            let mount = occurrence.resolved_project_path.clone();
            let anchor = frame
                .anchor
                .clone()
                .unwrap_or_else(|| parent(&mount).to_owned());
            self.poll()?;
            // Compare even an already visited mount, before consulting any location for
            // this entry. Only the root's own first entry may choose a source for its mount.
            let own = direct.get(&mount);
            if let Some(own) = own {
                let mut reasons = Vec::new();
                if own.coordinate != occurrence.coordinate {
                    reasons.push(PackageConflictReason::PhysicalRootIncompatibleCoordinate);
                }
                if own.content_digest_pin != occurrence.content_digest_pin {
                    reasons.push(PackageConflictReason::IncompatibleContentDigestPin);
                }
                if !reasons.is_empty() {
                    let manifest = join(
                        _package_project_path(&occurrence.declaring_package),
                        _PACKAGE_MANIFEST_FILENAME,
                    );
                    let message = _conflict_message(&reasons, &[Arc::clone(own), occurrence]);
                    return Err(Stop::Loader(vec![_error(
                        ProjectDiscoveryErrorKind::ProjectPath,
                        &message,
                        Some(&manifest),
                    )]));
                }
            }
            if !visited.insert(mount.clone()) {
                // The run-end load verifies every edge and rejects cycles and conflicts.
                continue;
            }
            self.packages += 1;
            if self.packages > self.limits.packages {
                return Err(Stop::Refused(over_limit("packages")));
            }
            let occurrence = own.unwrap_or(&occurrence);
            self.place_if_absent(pinned_root, occurrence, own.is_none().then_some(&anchor))?;
            let location = _locate_dependency_package(occurrence).map_err(|_| Stop::Judge)?;
            let (loaded, _, _) = _load_dependency_package(&location, FRAMES - 2);
            let child = LoadedPackage::LoadedDependencyPackage(loaded.ok_or(Stop::Judge)?);
            stack.push(Frame {
                occurrences: occurrences(&child)?,
                next: 0,
                anchor: Some(anchor),
            });
        }
        Ok(())
    }

    /// Creates `occurrence`'s mount from its stream when no directory is there; `anchor` is
    /// the placement rule's directory for a transitive mount. Every rule that needs no
    /// filesystem holds before the first write.
    fn place_if_absent(
        &mut self,
        pinned_root: &ProjectPinnedRoot,
        occurrence: &PackageDependencyOccurrence,
        anchor: Option<&String>,
    ) -> Result<(), Stop> {
        let mount = &occurrence.resolved_project_path;
        let parts: Vec<&str> = mount
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();
        let root = _open_pinned_directory(pinned_root, &pinned_root.canonical_path)
            .map_err(|_| Stop::Judge)?;
        // A link, a file or no access: the loader names it.
        let (mut directory, existing) = deepest(root, &parts).map_err(|_| Stop::Judge)?;
        // A package inside this directory may already have needed it as a parent.
        // It then has no manifest yet. Never adopt a pre-existing mount.
        let parent_only = cfg!(target_os = "linux")
            && self.mount_dirs.contains_key(mount)
            && !self.placed.contains_key(mount);
        if parent_only {
            if existing != parts.len() {
                return Err(Stop::Refused(changed(mount)));
            }
            self.check_parent(mount, &directory)?;
        } else if existing == parts.len() {
            return Ok(());
        }
        let coordinate = _coordinate_text(&occurrence.coordinate);
        if let Some(anchor) = anchor
            && !beneath(mount, anchor)
        {
            return Err(Stop::Refused(outside(mount, &coordinate, anchor)));
        }
        // A parent has the package's own name still to judge.
        let made = existing - usize::from(parent_only);
        named(&parts, made, &coordinate, anchor.is_some())?;
        let (location, stream) = self.read_stream(occurrence, &coordinate)?;
        let decoded = decode(occurrence, &stream, &coordinate, &location)?;
        if parent_only {
            // A stream read may wait on the network. Hold the original descriptor across
            // that wait and re-open from the pinned root immediately before creating files.
            let reopened = open_beneath(self.root.as_ref().expect("held root"), mount)
                .map_err(|_| Stop::Refused(changed(mount)))?;
            self.check_parent(mount, &reopened)?;
            directory = reopened;
        }
        if self.create(directory, &parts, existing, &decoded)? {
            self.placed.insert(mount.clone(), location);
        }
        Ok(())
    }

    /// Only this run's unchanged mount directories may already be here.
    fn check_parent(&self, mount: &str, directory: &OwnedFd) -> Result<(), Stop> {
        let refusal = || Stop::Refused(changed(mount));
        let ours = |path: &str, now: &Stat| self.made(path).is_some_and(|then| same(now, &then));
        if !ours(mount, &rustix::fs::fstat(directory).map_err(|_| refusal())?) {
            return Err(refusal());
        }
        let mut children = 0;
        for entry in rustix::fs::Dir::read_from(directory.as_fd()).map_err(|_| refusal())? {
            let entry = entry.map_err(|_| refusal())?;
            let name = entry.file_name().to_str().map_err(|_| refusal())?;
            if name == "." || name == ".." {
                continue;
            }
            let now = rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|_| refusal())?;
            if !ours(&join(mount, name), &now) {
                return Err(refusal());
            }
            children += 1;
        }
        let made = self.mount_dirs.keys().filter(|path| parent(path) == mount);
        if children != made.count() {
            return Err(refusal());
        }
        Ok(())
    }

    /// The identity of the directory `path` when this run made it on the way to a mount.
    fn made(&self, path: &str) -> Option<Stat> {
        let index = *self.mount_dirs.get(path)?;
        self.created[index].stat
    }

    /// The stream of `occurrence` and the location it came from: from the first `--from` that
    /// holds it, then, with `--sources`, from its declaring entry's `source`. Only an absent
    /// `<pin>` (no file in a directory, HTTP 404 or 410) moves on; a source is never contacted
    /// without `--sources` (TL6).
    fn read_stream(
        &mut self,
        occurrence: &PackageDependencyOccurrence,
        coordinate: &str,
    ) -> Result<(PyStr, Vec<u8>), Stop> {
        let pin = occurrence.content_digest_pin.as_str();
        let found = self.stream_at(pin, coordinate)?;
        let found = match (found, &occurrence.declaration.source) {
            (Some(found), _) => found,
            (None, None) => return Err(Stop::Refused(no_location(coordinate))),
            (None, Some(source)) if !self.sources => {
                return Err(Stop::Refused(needs_sources(coordinate, source)));
            }
            (None, Some(source)) => {
                self.poll()?;
                let stream = self.get(&Url::parse(source), source, pin, coordinate)?;
                let stream = stream.ok_or_else(|| Stop::Refused(no_location(coordinate)))?;
                (PyStr::from(source.as_str()), stream)
            }
        };
        self.count(&found.1)?;
        Ok(found)
    }

    /// Counts `stream` toward the run's limit on bytes.
    fn count(&mut self, stream: &[u8]) -> Result<(), Stop> {
        self.bytes += stream.len();
        if self.bytes > self.limits.bytes {
            return Err(Stop::Refused(over_limit("bytes")));
        }
        Ok(())
    }

    /// The stream `<pin>` from the first `--from` that holds it, and that location.
    fn stream_at(&self, pin: &str, coordinate: &str) -> Result<Option<(PyStr, Vec<u8>)>, Stop> {
        let mut found = None;
        for location in &self.locations {
            self.poll()?;
            found = match location {
                Location::Local { text, directory } => {
                    read_local(directory, pin, coordinate, text)?.map(|stream| (text, stream))
                }
                Location::Https { text, url } => {
                    let url_text = text.as_str().unwrap_or_default();
                    self.get(url, url_text, pin, coordinate)?
                        .map(|stream| (text, stream))
                }
            }
            .map(|(text, stream)| (text.clone(), stream));
            if found.is_some() {
                break;
            }
        }
        Ok(found)
    }

    /// One GET of `<url>/<pin>` within the stream's deadline: the stream, or `None` when it is
    /// absent there.
    fn get(
        &self,
        url: &Url,
        url_text: &str,
        pin: &str,
        coordinate: &str,
    ) -> Result<Option<Vec<u8>>, Stop> {
        let config = self
            .tls
            .as_ref()
            .expect("an https location needs a CA file");
        let get = Get {
            config,
            resolve: self.resolve,
            interrupted: self.interrupted,
            deadline: (Instant::now() + self.limits.stream).min(self.deadline),
            cap: _PACKAGE_STREAM_BYTE_LIMIT,
        };
        get.get(url, pin).map_err(|failure| match failure {
            Failure::Interrupted => Stop::Interrupted,
            Failure::TooLarge => Stop::Refused(bad_stream(
                coordinate,
                &PyStr::from(url_text),
                " exceeds the stream size limit.",
            )),
            failure => Stop::Refused(transport(url_text, &url.host, coordinate, &failure)),
        })
    }

    /// Creates the missing components `parts[existing..]` beneath `directory` (the deepest
    /// existing one), then the package's files: false when the mount appeared meanwhile, which
    /// the caller then verifies as present.
    fn create(
        &mut self,
        mut directory: OwnedFd,
        parts: &[&str],
        existing: usize,
        decoded: &DecodedPackageStream<'_>,
    ) -> Result<bool, Stop> {
        let mut path = parts[..existing].join("/");
        let way = Rc::from("");
        for (index, part) in parts.iter().enumerate().skip(existing) {
            path = join(&path, part);
            // Only Linux can prove that a directory which may have to serve a second
            // package was not substituted between mkdirat and the first open. One made
            // without a watch serves only this package.
            #[cfg(target_os = "linux")]
            let watch = (index + 1 < parts.len()).then(|| self.watch(&directory));
            match self.make_directory(&directory, &way, &path) {
                Ok((next, _)) => {
                    #[cfg(target_os = "linux")]
                    if let Some(Some(watch)) = watch
                        && !self.watches.as_ref().is_some_and(|watches| {
                            let part = part.as_ref();
                            pietto_cli_core::_verify_creation(watches.as_fd(), watch, part).is_ok()
                        })
                    {
                        // Cleanup must never remove a substituted directory.
                        self.created.last_mut().expect("new directory").stat = None;
                        return Err(Stop::Refused(changed(&path)));
                    }
                    #[cfg(target_os = "linux")]
                    if !matches!(watch, Some(None)) {
                        self.mount_dirs.insert(path.clone(), self.created.len() - 1);
                    }
                    directory = next;
                }
                Err(Made::Exists) if index + 1 == parts.len() => return Ok(false),
                // An ancestor appeared meanwhile: create beneath it, still inside the root.
                Err(Made::Exists) => {
                    directory = open_directory(&directory, part)
                        .map_err(|_| Stop::Refused(changed(&path)))?;
                }
                Err(Made::Changed) => return Err(Stop::Refused(changed(&path))),
                Err(Made::Failed) => return Err(Stop::Refused(not_created(&path))),
            }
        }
        let mount = Rc::from(path);
        self.write_file(
            &directory,
            decoded.manifest(),
            &mount,
            _PACKAGE_MANIFEST_FILENAME,
        )?;
        // This package's own directories, by their path in it, with the identity each had when
        // made: each made once, then reopened (no-follow) for each later asset and used only
        // while it is still that directory (TD3 otherwise). So one asset's folders are held at a
        // time, and every module goes into a directory this run made: here, or before on the way
        // to a package inside this one, whose own directory takes no module of another.
        let mut made: HashMap<&str, Stat> = HashMap::new();
        let assets = decoded.catalog().assets.iter().zip(decoded.assets());
        for (index, (asset, bytes)) in assets.enumerate() {
            // One manifest can list thousands of modules, each below folders of its own.
            if index % 64 == 63 {
                self.poll()?;
            }
            let mut parent: Option<OwnedFd> = None;
            for (end, _) in asset.path.match_indices('/') {
                let folder = &asset.path[..end];
                let path = join(&mount, folder);
                let base = parent.as_ref().unwrap_or(&directory);
                let shared = || {
                    self.made(&path)
                        .filter(|_| !self.placed.contains_key(&path))
                };
                let next = match made.get(folder).copied().or_else(shared) {
                    Some(then) => open_directory(base, last(folder))
                        .ok()
                        .filter(|next| rustix::fs::fstat(next).is_ok_and(|now| same(&now, &then)))
                        .ok_or_else(|| Stop::Refused(changed(&path)))?,
                    None => {
                        let (next, stat) =
                            self.make_directory(base, &mount, folder)
                                .map_err(|failure| match failure {
                                    Made::Exists | Made::Changed => Stop::Refused(changed(&path)),
                                    Made::Failed => Stop::Refused(not_created(&path)),
                                })?;
                        made.insert(folder, stat);
                        next
                    }
                };
                parent = Some(next);
            }
            let parent = parent.as_ref().unwrap_or(&directory);
            self.write_file(parent, bytes, &mount, &asset.path)?;
        }
        Ok(true)
    }

    /// A watch on what is created in `parent`, or `None` where the system gives none.
    #[cfg(target_os = "linux")]
    fn watch(&mut self, parent: &OwnedFd) -> Option<i32> {
        if self.watches.is_none() {
            self.watches = pietto_cli_core::_creation_watches().ok();
        }
        let watches = self.watches.as_ref()?.as_fd();
        pietto_cli_core::_creation_watch(watches, parent.as_fd()).ok()
    }

    /// `mkdirat` in `parent` then a no-follow open of the new directory, recorded as this run's own
    /// at `path` below `mount` with the identity it has then.
    fn make_directory(
        &mut self,
        parent: &OwnedFd,
        mount: &Rc<str>,
        path: &str,
    ) -> Result<(OwnedFd, Stat), Made> {
        let name = last(path);
        match rustix::fs::mkdirat(parent, name, Mode::from_raw_mode(0o777)) {
            Ok(()) => {}
            Err(Errno::EXIST) => return Err(Made::Exists),
            Err(_) => return Err(Made::Failed),
        }
        at(mount, path);
        let opened = open_directory(parent, name)
            .and_then(|opened| rustix::fs::fstat(&opened).map(|stat| (opened, stat)));
        self.created.push(Created {
            mount: Rc::clone(mount),
            path: path.to_owned(),
            stat: opened.as_ref().ok().map(|(_, stat)| *stat),
            directory: true,
        });
        opened.map_err(|_| Made::Changed)
    }

    /// One create-new, no-follow file in `parent` holding `bytes`, recorded as this run's own at
    /// `path` below `mount`.
    fn write_file(
        &mut self,
        parent: &OwnedFd,
        bytes: &[u8],
        mount: &Rc<str>,
        path: &str,
    ) -> Result<(), Stop> {
        use std::io::Write as _;
        let (name, whole) = (last(path), || join(mount, path));
        let mut file = rustix::fs::openat(
            parent,
            name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o666),
        )
        .map_err(|error| match error {
            Errno::EXIST | Errno::LOOP => Stop::Refused(changed(&whole())),
            _ => Stop::Refused(not_created(&whole())),
        })
        .map(std::fs::File::from)?;
        let own = rustix::fs::fstat(&file);
        let written = file.write_all(bytes);
        drop(file);
        at(mount, path);
        // As the close leaves it: some file systems set the time of a write only then. A file of
        // another inode or size is another writer's already.
        let left = rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW).ok();
        let ours = |left: &Stat| {
            own.is_ok_and(|own| same(left, &own))
                && (written.is_err() || left.st_size == bytes.len() as i64)
        };
        self.created.push(Created {
            mount: Rc::clone(mount),
            path: path.to_owned(),
            stat: left.filter(ours),
            directory: false,
        });
        written.map_err(|_| Stop::Refused(not_created(&whole())))
    }

    /// Removes what this run created after its first `kept` entries, newest first, each only
    /// while it is provably its own: the same device and inode at its path, reached again from
    /// the held root without following links, and a file only while nothing has written into it
    /// since. Each entry left at a path that still holds something or that cannot be reached (a
    /// link, a file or no access on the way) is named, by TD6 only where it is the run's own and
    /// holds nothing else; a path that is gone is passed over. So entries that another writer
    /// moves during a run stay where they went, and are named, if at all, by the paths the run
    /// created them at.
    fn cleanup(&mut self, kept: usize) {
        while self.created.len() > kept
            && let Some(created) = self.created.pop()
        {
            let path = join(&created.mount, &created.path);
            let (parent, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
            let found = self
                .root
                .as_ref()
                .ok_or(Errno::BADF)
                .and_then(|root| open_beneath(root, parent))
                .and_then(|parent| {
                    rustix::fs::statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW)
                        .map(|now| (parent, now))
                });
            let own = |now: &Stat| {
                created.stat.is_some_and(|then| {
                    same(now, &then) && (created.directory || unchanged(now, &then))
                })
            };
            let flags = if created.directory {
                AtFlags::REMOVEDIR
            } else {
                AtFlags::empty()
            };
            let text = match found {
                Ok((parent, now)) if own(&now) => {
                    match rustix::fs::unlinkat(&parent, name, flags) {
                        Ok(()) => continue,
                        Err(Errno::NOTEMPTY) => left_alone,
                        Err(_) => left_behind,
                    }
                }
                // Nothing at its path: gone, or moved away (perhaps with an ancestor) by another
                // writer; either way nothing of this run's is left there to remove.
                Err(Errno::NOENT) => continue,
                _ => left_alone,
            };
            print_refusal(self.command, &text(&path));
        }
    }
}

/// A test's action after each directory this run makes, before it opens it, and after each file.
#[cfg(test)]
pub(crate) type At = Box<dyn FnMut(&str)>;

#[cfg(test)]
std::thread_local! {
    /// The race witnesses' [`At`]: pietto-fetch's own write seam.
    pub(crate) static AT: std::cell::RefCell<Option<At>> = const { std::cell::RefCell::new(None) };
}

/// Runs a test's action at `_path` below `_mount` (test builds only; see [`AT`]).
fn at(_mount: &str, _path: &str) {
    #[cfg(test)]
    AT.with_borrow_mut(|action| {
        if let Some(action) = action {
            action(&join(_mount, _path));
        }
    });
}

/// The package in `stream`, which `location` gave for `occurrence`: decoded, with only names that
/// a package placed anywhere can have.
fn decode<'a>(
    occurrence: &PackageDependencyOccurrence,
    stream: &'a [u8],
    coordinate: &str,
    location: &PyStr,
) -> Result<DecodedPackageStream<'a>, Stop> {
    let mount = &occurrence.resolved_project_path;
    let decoded = match _decode_package_stream(occurrence, stream, FRAMES - 2) {
        Ok(decoded) => decoded,
        Err(PackageStreamError::TooLarge) => {
            let problem = " exceeds the stream size limit.";
            return Err(Stop::Refused(bad_stream(coordinate, location, problem)));
        }
        Err(PackageStreamError::PinMismatch) => {
            let problem = " does not match its pin.";
            return Err(Stop::Refused(bad_stream(coordinate, location, problem)));
        }
        Err(PackageStreamError::Malformed(stage)) => {
            let problem = format!(" is malformed: {}.", stage.text());
            return Err(Stop::Refused(bad_stream(coordinate, location, &problem)));
        }
        Err(PackageStreamError::Rejected(errors)) => {
            return Err(Stop::Loader(
                errors.iter().map(|error| rebased(error, mount)).collect(),
            ));
        }
    };
    let above = mount.split('/').count();
    for path in asset_paths(&decoded) {
        let parts: Vec<&str> = mount.split('/').chain(path.split('/')).collect();
        named(&parts, above, coordinate, true)?;
    }
    if let Some(path) = clashing(&asset_paths(&decoded)) {
        return Err(Stop::Refused(not_created(&join(mount, path))));
    }
    Ok(decoded)
}

/// The missing components `parts[existing..]` of a path of the package `coordinate`, from the
/// project directory, have names that fetch creates, are at most [`DEPTH`] deep and shorter than
/// [`PATH_BYTES`]; `third_party`: a package manifest, not the root's, chose them.
fn named(parts: &[&str], existing: usize, coordinate: &str, third_party: bool) -> Result<(), Stop> {
    // A path that is too deep is printed up to its first name past the limit, however many exist.
    let existing = existing.min(DEPTH);
    let mut path = parts[..existing].join("/");
    for (depth, part) in (existing + 1..).zip(&parts[existing..]) {
        path = join(&path, part);
        let reason = if depth > DEPTH {
            Some("a place deeper than 64 names")
        } else {
            name_refusal(part, third_party)
        };
        if let Some(reason) = reason {
            return Err(Stop::Refused(bad_name(&path, coordinate, reason)));
        }
        if path.len() >= PATH_BYTES {
            return Err(Stop::Refused(not_created(&path)));
        }
    }
    Ok(())
}

fn asset_paths<'a>(decoded: &'a DecodedPackageStream<'_>) -> Vec<&'a str> {
    let assets = decoded.catalog().assets.iter();
    assets.map(|asset| asset.path.as_str()).collect()
}

fn fold(path: &str) -> String {
    path.to_lowercase().to_uppercase()
}

/// The first asset path, in catalog order, that the package cannot create beside its other
/// paths: one of its directories is a file of the package (`pietto-package.toml` included), or
/// it or one of its directories differs only by case from another of the package's paths. The
/// mount's own components lie above every one of them, so they never clash.
// shortcut: the case fold is std's lowercase then uppercase mapping (no new crate). It also
// equates letters that some file systems keep apart (the Kelvin sign and `k`, `ß` and `ss`, `ﬀ`
// and `ff`), which refuses more than it must; it does not equate Unicode normalization forms, as
// APFS and HFS+ also do, nor follow a file system's own table exactly. Adopt a fuller fold if a
// published package needs one.
fn clashing<'a>(paths: &[&'a str]) -> Option<&'a str> {
    let mut files = HashMap::from([(fold(_PACKAGE_MANIFEST_FILENAME), _PACKAGE_MANIFEST_FILENAME)]);
    let mut directories = HashMap::new();
    for &path in paths {
        files.entry(fold(path)).or_insert(path);
        for (end, _) in path.match_indices('/') {
            directories
                .entry(fold(&path[..end]))
                .or_insert(&path[..end]);
        }
    }
    paths.iter().copied().find(|&path| {
        files[&fold(path)] != path
            || path.match_indices('/').any(|(end, _)| {
                let directory = &path[..end];
                files.contains_key(&fold(directory)) || directories[&fold(directory)] != directory
            })
    })
}

/// A no-follow walk from `root` down the project-relative directory `path` (`""`: the root).
fn open_beneath(root: &OwnedFd, path: &str) -> Result<OwnedFd, Errno> {
    // In one call where the kernel has it, since the cleanup comes here for each file and directory
    // that the run made. Where that fails, the walk below says why.
    #[cfg(target_os = "linux")]
    if let Ok(opened) = rustix::fs::openat2(
        root,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    ) {
        return Ok(opened);
    }
    path.split('/')
        .filter(|part| !part.is_empty())
        .try_fold(open_directory(root, ".")?, |directory, part| {
            open_directory(&directory, part)
        })
}

/// The deepest directory on the way `parts` from `root`, held open, and how many components lead
/// to it: all of them, or those before the first that is not there. The error is the index of one
/// that is there and cannot be opened as a directory.
fn deepest(root: OwnedFd, parts: &[&str]) -> Result<(OwnedFd, usize), usize> {
    let mut directory = root;
    for (index, part) in parts.iter().enumerate() {
        match open_directory(&directory, part) {
            Ok(next) => directory = next,
            Err(Errno::NOENT) => return Ok((directory, index)),
            Err(_) => return Err(index),
        }
    }
    Ok((directory, parts.len()))
}

/// Whether `now` and `then` describe one entry: the same device and inode.
fn same(now: &Stat, then: &Stat) -> bool {
    now.st_dev == then.st_dev && now.st_ino == then.st_ino
}

/// Whether nothing has written into the file `now` since `then`. An inode number does not tell: a
/// new file can get that of a removed one.
fn unchanged(now: &Stat, then: &Stat) -> bool {
    now.st_size == then.st_size
        && (now.st_mtime, now.st_mtime_nsec) == (then.st_mtime, then.st_mtime_nsec)
        && (now.st_ctime, now.st_ctime_nsec) == (then.st_ctime, then.st_ctime_nsec)
}

/// A no-follow open of the directory `name` beneath `parent`.
fn open_directory(parent: &OwnedFd, name: &str) -> Result<OwnedFd, Errno> {
    rustix::fs::openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
}

/// The stream `<pin>` in the `--from` directory `directory` (`text`): `None` when no such
/// entry exists; a regular file, read up to the stream cap and one byte more, else TL4 or TL2.
fn read_local(
    directory: &OwnedFd,
    pin: &str,
    coordinate: &str,
    text: &PyStr,
) -> Result<Option<Vec<u8>>, Stop> {
    let file = match rustix::fs::openat(
        directory,
        pin,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(file) => file,
        Err(Errno::NOENT) => return Ok(None),
        Err(_) => return Err(Stop::Refused(unreadable(text))),
    };
    let unreadable = || Stop::Refused(unreadable(text));
    let stat = rustix::fs::fstat(&file).map_err(|_| unreadable())?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(Stop::Refused(not_regular(coordinate, text)));
    }
    let mut stream = Vec::new();
    std::fs::File::from(file)
        .take(_PACKAGE_STREAM_BYTE_LIMIT as u64 + 1)
        .read_to_end(&mut stream)
        .map_err(|_| unreadable())?;
    if stream.len() > _PACKAGE_STREAM_BYTE_LIMIT {
        let problem = " exceeds the stream size limit.";
        return Err(Stop::Refused(bad_stream(coordinate, text, problem)));
    }
    Ok(Some(stream))
}
