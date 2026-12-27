//! `pietto package update` (Q16c, T12): one dependency package replaced by another version from
//! its pinned stream, over the fetch run's locations and descriptor-relative writes.
//!
//! The run: every pin of the tree matches (`find_update`); the stream is found and decoded, and so
//! is the stream of each package that the project does not hold and that the new version, or one
//! of these, declares; the new package is written into `<mount>.pietto-new`; the old directory
//! becomes `<mount>.pietto-old`, the new one takes its place and the packages inside the old one,
//! also those that nothing declares, move over; the other new packages are written at their
//! places; every declarer gets the version and pin, up to the root; the project is checked as
//! `check --project` does; and only then the old package is removed. Any failure or interrupt
//! before that puts everything back, newest first, and exits 2.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::os::fd::{AsFd as _, OwnedFd};
use std::sync::Arc;
use std::time::Instant;

use pietto_cli_core::cli::UpdateRequest;
use pietto_cli_core::cli::package::changes::{Compared, Tree};
use pietto_cli_core::cli::package::{self, Updated, write_and_check};
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_commands::{
    Declared, TreePackage, UpdateTarget, find_update,
};
use pietto_package::_project::package_load_plan::{
    _coordinate_text, _resolve_dependency_declaration,
};
use pietto_package::_project::package_manifest::{
    _CONTENT_SHA256_PIN, _PACKAGE_MANIFEST_FILENAME, PackageCoordinate, PackageManifestDependency,
};
use pietto_package::_project::package_stream::{
    _PACKAGE_STREAM_BYTE_LIMIT, _decode_package_stream, _package_stream_coordinate,
    DecodedPackageStream,
};
use pietto_package::py::StrOrPath;
use pietto_project_base::_project::path_trust::{
    _fstat_state, _open_pinned_directory, ProjectFilesystemState,
};
use pyvalue::PyStr;
use rustix::fs::{AtFlags, FileType, Mode, OFlags};
use rustix::io::Errno;

use super::{
    FRAMES, Limits, Location, Made, Stop, Walk, asset_paths, beneath, decode, deepest, fold, join,
    named, open_beneath, open_directory, open_locations, parent, read_local, same,
};
use crate::https::Resolve;
use crate::texts::{changed, not_created, over_limit, slot, slot_py, unreadable};
use crate::{REFUSED, Refusal, UPDATE, print_refusal, refusal};

/// Why the old directory must go before a package can be placed by hand or by fetch.
const OWN: &str = "where the old version has a directory";

/// The command's name in the refusals that `pietto package` shares.
const COMMAND: &str = "update";

fn refused(kind: &'static str, parts: &[&PyStr]) -> Stop {
    Stop::Refused(refusal(kind, parts))
}

pub(crate) fn run(
    request: &UpdateRequest,
    interrupted: &dyn Fn() -> bool,
    resolve: &Resolve,
    limits: Limits,
) -> i64 {
    let deadline = Instant::now() + limits.run;
    let (locations, tls) = match open_locations(&request.locations, request.ca_file.as_ref()) {
        Ok(opened) => opened,
        Err(refusal) => {
            print_refusal(UPDATE, &refusal);
            return REFUSED;
        }
    };
    let mut walk = Walk {
        command: UPDATE,
        locations,
        tls,
        sources: false,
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
    let config = load_project_config(&StrOrPath::Path(request.project_path.clone()), FRAMES);
    let target = match find_update(&config, &request.package, FRAMES) {
        Ok(target) => target,
        Err(error) => return package::refuse_error(COMMAND, &error),
    };
    // `find_update` refuses a project without one.
    let Some(pinned_root) = config.pinned_root.as_ref() else {
        return REFUSED;
    };
    let opened = _open_pinned_directory(pinned_root, &pinned_root.canonical_path);
    let Ok(root) = opened else {
        print_refusal(UPDATE, &changed(target.mount()));
        return REFUSED;
    };
    walk.root = Some(root);
    match walk.update(request, &target) {
        Ok(()) => 0,
        Err(Stop::Refused(refusal)) => {
            print_refusal(UPDATE, &refusal);
            REFUSED
        }
        Err(Stop::Loader(errors)) => {
            errors
                .iter()
                .for_each(|error| pietto_cli_core::cli::_print_project_error(error));
            REFUSED
        }
        // Printed already, or the shell raises the interrupt.
        Err(Stop::Judge | Stop::Interrupted) => REFUSED,
    }
}

impl Walk<'_> {
    fn poll(&self) -> Result<(), Stop> {
        if (self.interrupted)() {
            return Err(Stop::Interrupted);
        }
        Ok(())
    }

    /// The directory `path` beneath the held root.
    fn open(&self, path: &str) -> Result<OwnedFd, Errno> {
        open_beneath(self.root.as_ref().ok_or(Errno::BADF)?, path)
    }

    fn update(&mut self, request: &UpdateRequest, target: &UpdateTarget) -> Result<(), Stop> {
        let mount = target.mount();
        let (new, old) = (format!("{mount}.pietto-new"), format!("{mount}.pietto-old"));
        for path in [&new, &old] {
            self.absent(path)?;
        }
        let wanted = PackageCoordinate {
            identity: target.coordinate().identity.clone(),
            exact_version: request.version.clone(),
        };
        let coordinate = _coordinate_text(&wanted);
        let (location, pin, stream) = self.locate(request, &wanted, &coordinate)?;
        let Some(occurrence) = target.occurrence(&request.version, &pin) else {
            return Err(Stop::Refused(changed(mount)));
        };
        let decoded = decode(&occurrence, &stream, &coordinate, &location)?;
        let mut declared = dependencies(&decoded, mount, &coordinate);
        let same_bytes = pin == target.pin();
        let mut placed = Vec::new();
        let inside = if same_bytes {
            Inside::default()
        } else {
            let inside = self.inside(target)?;
            let files = files(&decoded);
            let moving = inside.packages.iter().map(|path| join(mount, path));
            clear(&files, mount, moving, &coordinate, |path| {
                target.member(path).is_some()
            })?;
            self.count(&stream)?;
            let found = self.find(target, &mut declared)?;
            placed = self.places(
                request,
                target,
                &declared,
                &inside,
                found,
                [&coordinate, &pin],
            )?;
            let places = || placed.iter().map(|new| new.mount.clone());
            clear(&files, mount, places(), &coordinate, |_| true)?;
            for new in &placed {
                clear(
                    &new.files,
                    &new.mount,
                    places(),
                    &wanted_text(&new.dependency),
                    |_| true,
                )?;
            }
            inside
        };
        let plan = target
            .plan(&request.version, &pin, FRAMES)
            .map_err(|error| {
                package::refuse_error(COMMAND, &error);
                Stop::Judge
            })?;
        // The old version, before its files go.
        let before = (!same_bytes).then(|| Tree::read(&request.project_path, mount));
        let mut renames = Vec::new();
        let swapped = if same_bytes {
            Ok(())
        } else {
            self.swap(target, &decoded, [&new, &old], &inside, &mut renames)
        };
        let kept = self.created.len();
        let done = swapped
            .and_then(|()| self.place(target, &mut placed))
            .and_then(|()| {
                let failed = format!(
                    "The project does not check with {coordinate}; the old version goes back."
                );
                let written =
                    write_and_check(COMMAND, &request.project, &plan, &failed, self.interrupted);
                // It printed the reason, unless the shell raises the interrupt.
                written.then_some(()).ok_or(Stop::Judge)
            });
        if let Err(stop) = done {
            // The placed packages, while the directories that they were created in are there.
            self.cleanup(kept);
            // After one that fails the others stay too, so each text names where its path is.
            let mut stays = false;
            for (from, to) in renames.iter().rev() {
                stays = stays || self.rename(to, from).is_err();
                if stays {
                    print_refusal(UPDATE, &not_restored(from, to));
                }
            }
            self.cleanup(0);
            return Err(stop);
        }
        if !same_bytes {
            self.remove_old(target, &old, &inside);
        }
        let compared = match before {
            None => Some(Compared::same()),
            Some(before) => {
                before.and_then(|before| Compared::of(&before, &request.project_path, mount))
            }
        };
        let updated = Updated {
            changes: compared.as_ref(),
            target,
            version: &request.version,
            pin: &pin,
            placed: placed
                .iter()
                .map(|new| (&*new.dependency, new.mount.as_str()))
                .collect(),
            undeclared: undeclared(request, target, &declared),
        };
        // The writes are captured: they do not fail.
        let _ = package::report(&plan, Some(&updated), request.json);
        Ok(())
    }

    /// Refuses a name of the run's own that is taken.
    fn absent(&self, path: &str) -> Result<(), Stop> {
        let found = self.open(parent(path)).and_then(|parent| {
            rustix::fs::statat(&parent, last(path), AtFlags::SYMLINK_NOFOLLOW).map(drop)
        });
        match found {
            Err(Errno::NOENT) => Ok(()),
            Err(_) => Err(Stop::Refused(not_created(path))),
            Ok(()) => Err(refused(
                "fetch_destination",
                &[
                    &"Path ".into(),
                    &slot(path),
                    &" exists, perhaps from an update that was cut off; move or remove it by hand."
                        .into(),
                ],
            )),
        }
    }

    /// What the package's directory holds beside the package's own files. A file that is not the
    /// package's stops the run, so removing the old directory loses nothing that no pin covers.
    fn inside(&self, target: &UpdateTarget) -> Result<Inside, Stop> {
        let mount = target.mount();
        let moved = || Stop::Refused(changed(mount));
        let directory = self.open(mount).map_err(|_| moved())?;
        let state = _fstat_state(&directory).map_err(|_| moved())?;
        if state.physical_identity != target.directory().physical_identity {
            return Err(moved());
        }
        let files = target.files();
        let files: BTreeSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        let own = folders(files.iter().copied());
        let mut inside = Inside::default();
        let mut pending = BTreeSet::from([String::new()]);
        while let Some(folder) = pending.pop_first() {
            let opened = open_beneath(&directory, &folder).map_err(|_| moved())?;
            for name in names(&opened).map_err(|_| moved())? {
                let path = join(&folder, &name);
                if files.contains(path.as_str()) {
                    continue;
                }
                let is_own = own.contains(path.as_str());
                let child = match open_directory(&opened, &name) {
                    Ok(child) => child,
                    Err(_) if is_own => return Err(moved()),
                    Err(_) => return Err(foreign(target, &path)),
                };
                let member = target.member(&join(mount, &path));
                if !is_own && (member.is_some() || holds_package(&child)) {
                    inside.packages.push(path);
                    continue;
                }
                let first = files.iter().find(|file| within(file, &path));
                if let (Some(member), Some(file)) = (member, first) {
                    return Err(shared(&join(mount, file), target.coordinate(), member));
                }
                pending.insert(path.clone());
                inside.folders.insert(path);
            }
        }
        inside.packages.sort_unstable();
        Ok(inside)
    }

    /// The stream of `wanted`, its location and its pin: the stream `--pin` names from the first
    /// location that holds it, or without `--pin` the only stream of that coordinate in the local
    /// directories.
    fn locate(
        &self,
        request: &UpdateRequest,
        wanted: &PackageCoordinate,
        coordinate: &str,
    ) -> Result<(PyStr, String, Vec<u8>), Stop> {
        let selection = |parts: &[&PyStr]| -> Stop { refused("package_selection", parts) };
        if let Some(pin) = &request.pin {
            let found = self.stream_at(pin, coordinate)?;
            let (location, stream) = found.ok_or_else(|| {
                selection(&[
                    &"No --from location holds the stream of ".into(),
                    &slot(coordinate),
                    &" that --pin names.".into(),
                ])
            })?;
            let named = _package_stream_coordinate(&stream, pin, FRAMES - 2);
            if let Some(named) = named.filter(|named| named != wanted) {
                return Err(selection(&[
                    &"The stream that --pin names is ".into(),
                    &slot(&_coordinate_text(&named)),
                    &", not ".into(),
                    &slot(coordinate),
                    &".".into(),
                ]));
            }
            return Ok((location, pin.clone(), stream));
        }
        let mut found: Option<(PyStr, String, Vec<u8>)> = None;
        // Before any directory is read.
        for location in &self.locations {
            if let Location::Https { text, .. } = location {
                return Err(refused(
                    "package_input",
                    &[
                        &"Location ".into(),
                        &slot_py(text),
                        &" is an https location, which has no list; pass --pin.".into(),
                    ],
                ));
            }
        }
        for location in &self.locations {
            let Location::Local { text, directory } = location else {
                continue;
            };
            for name in stream_names(directory).map_err(|_| Stop::Refused(unreadable(text)))? {
                self.poll()?;
                if found.as_ref().is_some_and(|(_, pin, _)| *pin == name) {
                    continue;
                }
                let Some(stream) = read_local(directory, &name, coordinate, text)? else {
                    continue;
                };
                // Any other coordinate, and a file that its name does not pin, is passed over.
                if _package_stream_coordinate(&stream, &name, FRAMES - 2).as_ref() != Some(wanted) {
                    continue;
                }
                if let Some((_, first, _)) = &found {
                    let pins = format!(": {first} and {name}. Name one with --pin.");
                    return Err(selection(&[
                        &"The --from locations hold two streams of ".into(),
                        &slot(coordinate),
                        &pins.as_str().into(),
                    ]));
                }
                found = Some((text.clone(), name, stream));
            }
        }
        found.ok_or_else(|| {
            selection(&[
                &"No --from location holds a stream of ".into(),
                &slot(coordinate),
                &".".into(),
            ])
        })
    }

    /// What the new version needs beside the packages of the project's tree: for each place, the
    /// package that stands there, its stream or neither. `declared` gets what those packages
    /// declare in their turn, so it ends with every dependency that is new to the project.
    fn find(
        &mut self,
        target: &UpdateTarget,
        declared: &mut Vec<Declared>,
    ) -> Result<BTreeMap<String, Found>, Stop> {
        let tree = target.with(&[]);
        let mut found = BTreeMap::new();
        let mut next = 0;
        while let Some(Declared {
            mount, dependency, ..
        }) = declared.get(next).cloned()
        {
            next += 1;
            // The tree holds all that its packages declare, and the check names a cycle.
            let known = |package: &TreePackage<'_>| {
                package.mount == mount || (package.above && package.is(&dependency))
            };
            if found.contains_key(&mount) || tree.iter().any(known) {
                continue;
            }
            if found.len() == self.limits.packages {
                return Err(Stop::Refused(over_limit("packages")));
            }
            let Some(occurrence) = target.occurrence_of(&mount, &dependency) else {
                return Err(Stop::Refused(changed(&mount)));
            };
            let (pin, coordinate) = (&dependency.sha256, wanted_text(&dependency));
            let package = if let Some(stream) = target.held(&mount, pin, FRAMES) {
                // The check judges it.
                if let Ok(decoded) = _decode_package_stream(&occurrence, &stream, FRAMES - 2) {
                    declared.extend(dependencies(&decoded, &mount, &coordinate));
                }
                Found::Present
            } else if let Some((location, stream)) = self.stream_at(pin, &coordinate)? {
                self.count(&stream)?;
                let decoded = decode(&occurrence, &stream, &coordinate, &location)?;
                declared.extend(dependencies(&decoded, &mount, &coordinate));
                let files = files(&decoded);
                Found::Stream(location, stream, files)
            } else {
                Found::Missing
            };
            found.insert(mount, package);
        }
        Ok(found)
    }

    /// Every package that the new version needs is in the project, at its place and with its pin,
    /// or its stream is `found` and its place is free once the old directory is out of the way:
    /// these are placed, an outer one before those inside it. Each refusal names the way that
    /// works.
    fn places(
        &self,
        request: &UpdateRequest,
        target: &UpdateTarget,
        declared: &[Declared],
        inside: &Inside,
        mut found: BTreeMap<String, Found>,
        [coordinate, pin]: [&str; 2],
    ) -> Result<Vec<New>, Stop> {
        let mount = target.mount();
        let tree = target.with(declared);
        let reached = tree.iter().filter(|package| package.reached).count();
        // The root is no dependency.
        if !found.is_empty() && reached - 1 + found.len() > self.limits.packages {
            return Err(Stop::Refused(over_limit("packages")));
        }
        // Fetch judges every package that the new version leads to, held ones as well.
        let declared = &target.leads_to(declared);
        // Its rule: beneath the directory of each root dependency that leads here.
        let anchors: Vec<&str> = (tree.iter())
            .filter(|package| package.direct && package.above)
            .map(|package| parent(package.mount))
            .collect();
        // A package outside needs an entry in the root manifest, and then fetch holds what it
        // declares to a directory of its own. So that goes into the root manifest with it.
        let mut apart = BTreeSet::new();
        loop {
            let known = apart.len();
            for entry in declared {
                let mut held = tree.iter().filter(|package| package.is(&entry.dependency));
                // The root declares it, the old version led to it too, or it makes a cycle.
                let settled = held.any(|held| {
                    held.above || (held.mount == entry.mount && (held.direct || held.before))
                });
                let outside = || anchors.iter().any(|anchor| !beneath(&entry.mount, anchor));
                if apart.contains(&entry.by) || (!settled && outside()) {
                    apart.insert(wanted_text(&entry.dependency));
                }
            }
            if apart.len() == known {
                break;
            }
        }
        let mut placed = Vec::new();
        let (mut missing, mut outside) = (Vec::new(), Vec::new());
        // An outer directory before those inside it, as fetch needs them.
        let mut pins = BTreeMap::new();
        let mut enter = |by: &str, path, dependency: &PackageManifestDependency| {
            let wanted = wanted_text(dependency);
            let entry = format!("{wanted} with sha256 {}", dependency.sha256);
            if pins.insert(path, entry).is_none()
                && let Some(anchor) = anchors.iter().find(|anchor| !beneath(path, anchor))
            {
                outside.push(format!(
                    "{by} declares {wanted} at {path}, outside {anchor}"
                ));
            }
        };
        // The first dependency that needs the old directory out of the way, and what else is.
        let (mut long, mut moves) = (None, vec![mount]);
        for Declared {
            by,
            mount: path,
            dependency,
        } in declared
        {
            let name = format!("{}/{}", dependency.namespace, dependency.name);
            let wanted = wanted_text(dependency);
            let refuse = |rest: String| {
                let text = format!("{by} declares {wanted} at {path}{rest}");
                Err(refused("package_selection", &[&slot(&text)]))
            };
            let mut same = tree.iter().filter(|package| package.is(dependency));
            if same.clone().any(|package| package.above) {
                // A cycle, which the check names.
                continue;
            }
            // The root will declare one that is apart, if it does not yet.
            let by_root = apart.contains(&wanted);
            let mut held = same.clone();
            if by_root && !held.any(|package| package.direct && package.mount == path) {
                enter(by, path, dependency);
            }
            if let Some(held) = same.clone().find(|package| package.mount == path) {
                if held.coordinate.exact_version != dependency.version {
                    let held = _coordinate_text(held.coordinate);
                    return refuse(format!(
                        ", where the project holds {held}; update {name} first."
                    ));
                }
                if held.pin != dependency.sha256 {
                    return refuse(format!(
                        " with sha256 {}, which the project holds with sha256 {}; update {name} \
                         first.",
                        dependency.sha256, held.pin
                    ));
                }
                continue;
            }
            let has = |other: &TreePackage<'_>, rest: &str| {
                let held = _coordinate_text(other.coordinate);
                refuse(format!(
                    ", but the project has {held} at {}; {rest}",
                    other.mount
                ))
            };
            if let Some(other) = same.find(|package| package.reached) {
                return has(other, "a package can have only one place.");
            }
            // Declared again, and judged already: the check compares the two.
            if !found.contains_key(path) && !tree.iter().any(|package| package.mount == path) {
                continue;
            }
            let neighbours = target.neighbours(path);
            let mut there = (tree.iter()).filter(|package| {
                within(package.mount, path) || neighbours.contains(package.mount)
            });
            if let Some(other) = there
                .clone()
                .find(|package| package.reached && package.mount == path)
            {
                return has(other, "a place can have only one package.");
            }
            if matches!(found.get(path), Some(Found::Present)) {
                continue;
            }
            // The exchange takes away what the old directory holds beside other packages.
            let rest = (path.strip_prefix(mount)).and_then(|rest| rest.strip_prefix('/'));
            if let Some(other) = there.clone().find(|package| package.reached) {
                // No file that is not the old version's may lie among its own.
                let own =
                    rest.filter(|rest| target.files().iter().any(|(file, _)| within(file, rest)));
                if own.is_none() {
                    let rest = format!("place {wanted} in {path} by hand, then update again.");
                    return has(other, &rest);
                }
                long = long.or_else(|| Some(format!("{by} declares {wanted} at {path}, {OWN}")));
                continue;
            }
            let moves_with = |near: fn(&str, &str) -> bool| {
                rest.and_then(|rest| inside.packages.iter().find(|package| near(package, rest)))
            };
            let parts: Vec<&str> = path.split('/').collect();
            let there_now = || {
                let root = self.open("").map_err(|_| 0_usize)?;
                deepest(root, &parts).map(|(_, count)| count)
            };
            let touches = |one: &str, other: &str| within(one, other) || within(other, one);
            let existing = if rest.is_some() && moves_with(touches).is_none() {
                mount.split('/').count()
            } else {
                match there_now() {
                    Err(index) if index + 1 < parts.len() => {
                        return refuse(format!(
                            ", where {} is no directory that can be opened; move that out of the \
                             project first.",
                            parts[..=index].join("/")
                        ));
                    }
                    count => count.unwrap_or(parts.len()),
                }
            };
            if existing == parts.len() {
                let Some(old) = there.next() else {
                    let what = moves_with(within).map_or_else(
                        || "something else is".to_owned(),
                        |package| format!("{} is, which nothing declares", join(mount, package)),
                    );
                    return refuse(format!(
                        ", where {what}; move that out of the project first."
                    ));
                };
                if !within(path, mount) && !moves.contains(&path.as_str()) {
                    moves.push(path);
                }
                let old = _coordinate_text(old.coordinate);
                long = long.or_else(|| {
                    Some(format!(
                        "{by} declares {wanted} at {path}, where the old version has {old}"
                    ))
                });
                continue;
            }
            let own = ["new", "old"].map(|end| format!("{mount}.pietto-{end}"));
            if own.iter().any(|own| within(path, own)) {
                return Err(Stop::Refused(not_created(path)));
            }
            named(&parts, existing, &wanted, !by_root)?;
            let (location, stream, files) = match found.remove(path) {
                Some(Found::Stream(location, stream, files)) => (location, stream, files),
                None | Some(Found::Present) => continue,
                Some(Found::Missing) => {
                    missing.push(format!(
                        "{wanted}, which {by} declares at {path} with sha256 {}",
                        dependency.sha256
                    ));
                    continue;
                }
            };
            if !by_root {
                placed.push(New {
                    mount: path.clone(),
                    dependency: Arc::clone(dependency),
                    location,
                    stream,
                    files,
                });
                continue;
            }
            // Fetch places it while the old version still stands and declares what it did.
            let old = if let Some(old) = tree.iter().find(|package| package.is(dependency)) {
                Some(format!("which the old version has at {}", old.mount))
            } else {
                let free = there_now().is_ok_and(|count| count < parts.len());
                (!free).then(|| OWN.to_owned())
            };
            if let Some(old) = old {
                long = long.or_else(|| Some(format!("{by} declares {wanted} at {path}, {old}")));
            }
        }
        // First, for a stream that is missing hides what its package declares.
        if !missing.is_empty() {
            let text = format!(
                "No --from location holds the pinned stream of {}.",
                missing.join(", or of ")
            );
            return Err(refused("fetch_location", &[&slot(&text)]));
        }
        let root = tree.last().map_or(".", |root| root.mount);
        let root = join(root, _PACKAGE_MANIFEST_FILENAME);
        let pins = pins.into_values().collect::<Vec<_>>().join(" and ");
        if let Some(long) = long {
            // Fetch does not judge the place of one that is there already.
            let entries = if pins.is_empty() {
                String::new()
            } else {
                format!("declare {pins} in {root} too, and ")
            };
            let text = format!(
                "{long}. To take {coordinate}, {entries}write its version and sha256 {pin} into each \
                 manifest that declares {} and the new pins into those above it, move {} out of \
                 the project, then run pietto fetch --from with the streams.",
                request.package,
                moves.join(" and ")
            );
            return Err(refused("package_selection", &[&slot(&text)]));
        }
        if !outside.is_empty() {
            let text = format!(
                "{}, the directory of the dependency the project declares. Declare {pins} in \
                 {root} too, and write the new pin of that manifest into pietto.toml if it holds \
                 one. Then run pietto fetch --from with the streams, and update again.",
                outside.join(" and "),
            );
            return Err(refused("fetch_destination", &[&slot(&text)]));
        }
        placed.sort_unstable_by(|one, other| one.mount.cmp(&other.mount));
        Ok(placed)
    }

    /// Writes each package of `placed` at its place, which must still be free.
    fn place(&mut self, target: &UpdateTarget, placed: &mut [New]) -> Result<(), Stop> {
        for new in placed {
            self.poll()?;
            let raced = || Stop::Refused(changed(&new.mount));
            let occurrence = target
                .occurrence_of(&new.mount, &new.dependency)
                .ok_or_else(raced)?;
            let stream = std::mem::take(&mut new.stream);
            let coordinate = wanted_text(&new.dependency);
            let decoded = decode(&occurrence, &stream, &coordinate, &new.location)?;
            let parts: Vec<&str> = new.mount.split('/').collect();
            let root = self.open("").map_err(|_| raced())?;
            let (directory, existing) = deepest(root, &parts).map_err(|_| raced())?;
            if existing == parts.len() || !self.create(directory, &parts, existing, &decoded)? {
                return Err(raced());
            }
        }
        Ok(())
    }

    /// The new package in the old one's place, with each package that the old directory holds.
    /// `renames` gets each `(from, to)` done, for the caller to take back.
    fn swap(
        &mut self,
        target: &UpdateTarget,
        decoded: &DecodedPackageStream<'_>,
        [new, old]: [&str; 2],
        inside: &Inside,
        renames: &mut Vec<(String, String)>,
    ) -> Result<(), Stop> {
        let mount = target.mount();
        self.poll()?;
        let beside = self
            .open(parent(mount))
            .map_err(|_| Stop::Refused(changed(mount)))?;
        let parts: Vec<&str> = new.split('/').collect();
        if !self.create(beside, &parts, parts.len() - 1, decoded)? {
            return Err(Stop::Refused(changed(new)));
        }
        self.folders_for(new, &inside.packages)?;
        // Again as late as possible: what moves aside is deleted at the end.
        if self.inside(target)? != *inside {
            return Err(Stop::Refused(changed(mount)));
        }
        let moves = [(mount, old), (new, mount)]
            .map(|(from, to)| (from.to_owned(), to.to_owned()))
            .into_iter()
            .chain((inside.packages.iter()).map(|path| (join(old, path), join(mount, path))));
        for (from, to) in moves {
            self.poll()?;
            self.rename(&from, &to)
                .map_err(|error| Stop::Refused(not_moved(&from, &to, error)))?;
            renames.push((from, to));
        }
        Ok(())
    }

    /// The folders above each package of `nested` in the new package's directory `new`.
    fn folders_for(&mut self, new: &str, nested: &[String]) -> Result<(), Stop> {
        for folder in folders(nested.iter().map(String::as_str)) {
            let path = join(new, folder);
            let above = self
                .open(parent(&path))
                .map_err(|_| Stop::Refused(changed(&path)))?;
            match self.make_directory(&above, last(&path), &path) {
                // One of the package's own folders.
                Ok(_) | Err(Made::Exists) => {}
                Err(Made::Changed) => return Err(Stop::Refused(changed(&path))),
                Err(Made::Failed) => return Err(Stop::Refused(not_created(&path))),
            }
        }
        Ok(())
    }

    /// Renames the directory `from` to the free name `to`, both beneath the held root.
    fn rename(&self, from: &str, to: &str) -> Result<(), Errno> {
        let (source, destination) = (self.open(parent(from))?, self.open(parent(to))?);
        open_directory(&source, last(from))?;
        // A directory renamed onto an empty one would replace it.
        match rustix::fs::statat(&destination, last(to), AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(Errno::EXIST),
        }
        rustix::fs::renameat(&source, last(from), &destination, last(to))
    }

    /// Removes the old package from `old`: each file only in the state it was loaded in, and each
    /// directory only when nothing is left in it. The update stands whatever stays.
    fn remove_old(&self, target: &UpdateTarget, old: &str, inside: &Inside) {
        let files = target.files();
        let removed = self.open(old).is_ok_and(|directory| {
            for (path, state) in &files {
                let _ = remove_file(&directory, path, state);
            }
            for folder in inside.folders.iter().rev() {
                let above = open_beneath(&directory, parent(folder));
                let _ = above.and_then(|above| {
                    rustix::fs::unlinkat(&above, last(folder), AtFlags::REMOVEDIR)
                });
            }
            self.open(parent(old))
                .and_then(|above| rustix::fs::unlinkat(&above, last(old), AtFlags::REMOVEDIR))
                .is_ok()
        });
        if !removed {
            print_refusal(
                UPDATE,
                &refusal(
                    "fetch_destination",
                    &[
                        &"The project is updated, but ".into(),
                        &slot(old),
                        &" with the old package could not be removed; remove it by hand.".into(),
                    ],
                ),
            );
        }
    }
}

/// Unlinks `path` beneath `directory` while it is still in `state`.
fn remove_file(
    directory: &OwnedFd,
    path: &str,
    state: &ProjectFilesystemState,
) -> Result<(), Errno> {
    let above = open_beneath(directory, parent(path))?;
    let file = rustix::fs::openat(
        &above,
        last(path),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    if !_fstat_state(&file).is_ok_and(|now| now == *state) {
        return Err(Errno::BUSY);
    }
    let leaf = rustix::fs::statat(&above, last(path), AtFlags::SYMLINK_NOFOLLOW)?;
    if !same(&leaf, &rustix::fs::fstat(&file)?) {
        return Err(Errno::BUSY);
    }
    rustix::fs::unlinkat(&above, last(path), AtFlags::empty())
}

/// What the old package's directory holds beside the package's own files.
#[derive(Default, PartialEq, Eq)]
struct Inside {
    /// The outermost directories that hold another package, relative to it: one of the project, or
    /// one that nothing declares, which no pin covers. They move into the new directory.
    packages: Vec<String>,
    /// Every other directory, each before what it holds. They go with the old package.
    folders: BTreeSet<String>,
}

/// What a package that the project's tree does not hold is, for the new version to have it.
enum Found {
    /// It stands at its place, though nothing declared it.
    Present,
    /// The first location that holds its stream, the stream, and the package's files.
    Stream(PyStr, Vec<u8>, Vec<String>),
    Missing,
}

/// A package that comes with the new version.
struct New {
    mount: String,
    dependency: Arc<PackageManifestDependency>,
    location: PyStr,
    stream: Vec<u8>,
    files: Vec<String>,
}

fn wanted_text(dependency: &PackageManifestDependency) -> String {
    let PackageManifestDependency {
        namespace,
        name,
        version,
        ..
    } = dependency;
    format!("{namespace}/{name}@{version}")
}

/// The dependencies of the package `by` at `mount`, each with its place in the project.
fn dependencies(decoded: &DecodedPackageStream<'_>, mount: &str, by: &str) -> Vec<Declared> {
    let dependencies = &decoded.catalog().root_package.manifest.dependencies;
    dependencies
        .iter()
        // The decoder resolved each already.
        .filter_map(|dependency| {
            Some(Declared {
                by: by.to_owned(),
                mount: _resolve_dependency_declaration(dependency, mount).ok()?,
                dependency: Arc::clone(dependency),
            })
        })
        .collect()
}

/// The packages that nothing declares now that the target's dependencies are `declared`. The
/// update stands: an error of the loader is printed.
fn undeclared<'a>(
    request: &UpdateRequest,
    target: &'a UpdateTarget,
    declared: &[Declared],
) -> Vec<(&'a PackageCoordinate, &'a str)> {
    // A package that a re-declared one brings back is seen only in the tree on disk.
    if target.with(declared).iter().all(|package| package.reached) {
        return Vec::new();
    }
    let config = load_project_config(&StrOrPath::Path(request.project_path.clone()), FRAMES);
    target.undeclared(&config, FRAMES).unwrap_or_else(|error| {
        package::refuse_error(COMMAND, &error);
        Vec::new()
    })
}

/// Whether `path` is `outer` or beneath it.
fn within(path: &str, outer: &str) -> bool {
    path.strip_prefix(outer)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether `directory` holds a manifest, so that it is a package's.
fn holds_package(directory: &OwnedFd) -> bool {
    rustix::fs::statat(
        directory,
        _PACKAGE_MANIFEST_FILENAME,
        AtFlags::SYMLINK_NOFOLLOW,
    )
    .is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile)
}

/// The names in `directory`, sorted.
fn names(directory: &OwnedFd) -> Result<BTreeSet<String>, Errno> {
    let mut names = BTreeSet::new();
    for entry in rustix::fs::Dir::read_from(directory.as_fd())? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name != "." && name != ".." {
            names.insert(name);
        }
    }
    Ok(names)
}

/// `path`, relative to the package's directory, is neither its file nor a directory that the run
/// can read.
fn foreign(target: &UpdateTarget, path: &str) -> Stop {
    let path = join(target.mount(), path);
    if let Some(owner) = target.owner(&path) {
        return shared(&path, owner, target.coordinate());
    }
    refused(
        "package_manifest",
        &[
            &slot(&path),
            &" is no file of ".into(),
            &slot(&_coordinate_text(target.coordinate())),
            &", whose directory update removes; move it out first.".into(),
        ],
    )
}

/// The file `path` of `owner` is in the directory of `other`: neither directory can be replaced.
fn shared(path: &str, owner: &PackageCoordinate, other: &PackageCoordinate) -> Stop {
    refused(
        "package_manifest",
        &[
            &slot(path),
            &" is a file of ".into(),
            &slot(&_coordinate_text(owner)),
            &" in the directory of ".into(),
            &slot(&_coordinate_text(other)),
            &"; update replaces neither while they share it.".into(),
        ],
    )
}

/// The files of a package, relative to its directory and folded.
fn files(decoded: &DecodedPackageStream<'_>) -> Vec<String> {
    asset_paths(decoded).into_iter().map(fold).collect()
}

/// The package `coordinate` at `mount`, with these `files`, leaves each of `places` inside its
/// directory free: neither has a file where the other has a directory or a file.
fn clear(
    files: &[String],
    mount: &str,
    mut places: impl Iterator<Item = String>,
    coordinate: &str,
    declared: impl Fn(&str) -> bool,
) -> Result<(), Stop> {
    let taken = places.find(|place| {
        (place.strip_prefix(mount))
            .and_then(|rest| rest.strip_prefix('/'))
            .map(fold)
            .is_some_and(|path| {
                (files.iter()).any(|file| within(file, &path) || within(&path, file))
            })
    });
    let Some(path) = taken else {
        return Ok(());
    };
    let rest = if declared(&path) {
        "."
    } else {
        ", which nothing declares; move it out first."
    };
    Err(refused(
        "package_manifest",
        &[
            &slot(coordinate),
            &" has a file in the place of the package at ".into(),
            &slot(&path),
            &rest.into(),
        ],
    ))
}

/// Every directory above one of `paths`, each before what it holds.
fn folders<'a>(paths: impl Iterator<Item = &'a str>) -> BTreeSet<&'a str> {
    paths
        .flat_map(|path| path.match_indices('/').map(move |(end, _)| &path[..end]))
        .collect()
}

/// The names in `directory` that can be a stream's, sorted: 64 lowercase hex digits, a regular
/// file within the stream limit.
fn stream_names(directory: &OwnedFd) -> Result<Vec<String>, Errno> {
    let mut names = Vec::new();
    for entry in rustix::fs::Dir::read_from(directory.as_fd())? {
        let entry = entry?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if !_CONTENT_SHA256_PIN(name) {
            continue;
        }
        let stat = rustix::fs::statat(directory, name, AtFlags::empty());
        let regular = stat.is_ok_and(|stat| {
            FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
                && u64::try_from(stat.st_size)
                    .is_ok_and(|size| size <= _PACKAGE_STREAM_BYTE_LIMIT as u64)
        });
        if regular {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

/// The last component of `path`.
fn last(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

pub(crate) fn not_moved(from: &str, to: &str, error: Errno) -> Refusal {
    // What overlayfs answers for a directory of a lower layer.
    let rest = if error == Errno::XDEV {
        ": it is in a lower layer of an overlay file system, such as a container image; update a \
         copy of the project."
    } else {
        "."
    };
    refusal(
        "fetch_destination",
        &[
            &"Path ".into(),
            &slot(from),
            &" could not be renamed to ".into(),
            &slot(to),
            &rest.into(),
        ],
    )
}

fn not_restored(from: &str, to: &str) -> Refusal {
    refusal(
        "fetch_destination",
        &[
            &"Path ".into(),
            &slot(from),
            &" could not be restored; it is at ".into(),
            &slot(to),
            &".".into(),
        ],
    )
}
