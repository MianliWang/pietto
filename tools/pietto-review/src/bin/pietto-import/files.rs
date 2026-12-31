//! Read beneath a fixed directory. Never traverse a symlink or open a device.
//! The caller chooses a private, quiescent parent for candidate publication.
use super::R;
use pietto_cli_text::_batch_output::{_matches_file, _new_directory, _write_new};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags, RenameFlags};
use std::{
    fs::File,
    io::Read,
    os::fd::AsFd,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};

fn child(dir: &File, name: &str, directory: bool) -> R<File> {
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err("invalid_path");
    }
    let meta = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| "unreadable")?;
    let kind = FileType::from_raw_mode(meta.st_mode);
    if kind
        != if directory {
            FileType::Directory
        } else {
            FileType::RegularFile
        }
    {
        return Err("not_regular");
    }
    // A path needs the permission to search its directories, not the one to list them.
    // DIRECTORY lets the system mount one that it mounts on first use.
    let access = if directory {
        OFlags::PATH | OFlags::DIRECTORY
    } else {
        OFlags::RDONLY | OFlags::NONBLOCK
    };
    let flags = OFlags::CLOEXEC | OFlags::NOFOLLOW | access;
    let file = File::from(fs::openat(dir, name, flags, Mode::empty()).map_err(|_| "unreadable")?);
    let opened = file.metadata().map_err(|_| "unreadable")?;
    if opened.dev() != meta.st_dev
        || opened.ino() != meta.st_ino
        || (!directory && (!opened.is_file() || opened.nlink() != 1))
    {
        return Err("identity");
    }
    Ok(file)
}

/// The directory at `path`, opened to find names in it.
fn searched(path: &Path) -> R<File> {
    let start = if path.is_absolute() { "/" } else { "." };
    let flags = OFlags::CLOEXEC | OFlags::PATH;
    let mut dir = File::from(fs::open(start, flags, Mode::empty()).map_err(|_| "unreadable")?);
    for part in path.components() {
        match part {
            Component::CurDir | Component::RootDir => {}
            Component::Normal(name) => {
                dir = child(&dir, name.to_str().ok_or("invalid_path")?, true)?
            }
            _ => return Err("invalid_path"),
        }
    }
    Ok(dir)
}

/// The directory at `path`, opened to be listed or synced as well.
pub(super) fn directory(path: &Path) -> R<File> {
    let flags = OFlags::CLOEXEC | OFlags::RDONLY;
    let dir = fs::openat(searched(path)?, ".", flags, Mode::empty());
    Ok(File::from(dir.map_err(|_| "unreadable")?))
}

pub(super) fn read(dir: &File, path: &str, limit: usize) -> R<String> {
    read_pinned(dir, path, limit).map(|(_, text)| text)
}

pub(super) fn read_pinned(dir: &File, path: &str, limit: usize) -> R<(File, String)> {
    let (file, data) = read_bytes(dir, path, limit)?;
    Ok((file, String::from_utf8(data).map_err(|_| "encoding")?))
}

pub(super) fn read_bytes(dir: &File, path: &str, limit: usize) -> R<(File, Vec<u8>)> {
    let mut file = dir.try_clone().map_err(|_| "unreadable")?;
    let mut parts = path.split('/').peekable();
    while let Some(name) = parts.next() {
        file = child(&file, name, parts.peek().is_some())?;
    }
    let mut data = Vec::new();
    (&file)
        .take((limit + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "unreadable")?;
    if data.len() > limit {
        return Err("size_limit");
    }
    Ok((file, data))
}

pub(super) fn split(path: &Path) -> R<(File, &str)> {
    let name = path
        .file_name()
        .and_then(|x| x.to_str())
        .filter(|name| {
            path.as_os_str()
                .as_encoded_bytes()
                .ends_with(name.as_bytes())
        })
        .ok_or("invalid_path")?;
    Ok((searched(path.parent().ok_or("invalid_path")?)?, name))
}

pub(super) fn exists(dir: &File, name: &str) -> R<bool> {
    match fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Ok(true),
        Err(rustix::io::Errno::NOENT) => Ok(false),
        _ => Err("unreadable"),
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Stage {
    Preview,
    Apply,
}

pub(super) fn pending(leaf: &str) -> String {
    format!(".pietto-action-{}", super::digest(leaf))
}

pub(super) fn exact(dir: &File, known: impl Fn(&str) -> bool) -> R<()> {
    for entry in Dir::read_from(dir).map_err(|_| "output_changed")? {
        let entry = entry.map_err(|_| "output_changed")?;
        let name = entry.file_name().to_str().map_err(|_| "output_changed")?;
        if !matches!(name, "." | "..") && !known(name) {
            return Err("output_changed");
        }
    }
    Ok(())
}

pub(super) fn destination(out: &Path) -> R<(File, &str, PathBuf)> {
    let (_, leaf) = split(out).map_err(|_| "output_parent")?;
    let parent_path = out.parent().ok_or("output_path")?;
    let parent = directory(parent_path).map_err(|_| "output_parent")?;
    let parent_path = if parent_path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent_path
    };
    let real = parent_path.canonicalize().map_err(|_| "output_path")?;
    if leaf.starts_with(".pietto-")
        || leaf.contains(['/', '\\'])
        || leaf.chars().any(char::is_control)
    {
        return Err("output_path");
    }
    Ok((parent, leaf, real))
}

pub(super) fn stage<F>(out: &Path, origin: &Path, mode: Stage, build: F) -> R<()>
where
    F: FnOnce(&mut dyn FnMut(&'static str, &str) -> R<()>, &str) -> R<()>,
{
    let (parent, leaf, real) = destination(out)?;
    if real.starts_with(origin.canonicalize().map_err(|_| "input_path")?) {
        return Err("output_path");
    }
    match fs::statat(&parent, leaf, AtFlags::SYMLINK_NOFOLLOW) {
        Err(rustix::io::Errno::NOENT) => {}
        _ => return Err("output_exists"),
    }
    // Every writer reserves the same destination, including manual imports.
    let tmp = pending(leaf);
    if exists(&parent, &tmp)? {
        return Err("action_staged");
    }
    let dir =
        File::from(_new_directory(parent.as_fd(), Path::new(&tmp)).map_err(|_| "output_create")?);
    let path = real.join(&tmp);
    let check = || -> R<()> {
        let a = dir.metadata().map_err(|_| "output_changed")?;
        let b = path.symlink_metadata().map_err(|_| "output_changed")?;
        if !b.is_dir() || (a.dev(), a.ino()) != (b.dev(), b.ino()) {
            return Err("output_changed");
        }
        Ok(())
    };
    let mut written = Vec::new();
    let result = (|| {
        check()?;
        let mut save = |name: &'static str, data: &str| {
            let identity = _write_new(
                dir.as_fd(),
                Path::new(name),
                data.as_bytes(),
                &|| Ok(()),
                false,
            )
            .map_err(|_| "output_file")?;
            written.push((name, identity, data.to_owned()));
            Ok(())
        };
        build(&mut save, path.to_str().ok_or("invalid_path")?)?;
        check()?;
        for (name, identity, data) in &written {
            if !_matches_file(dir.as_fd(), Path::new(name), identity, data.as_bytes())
                .unwrap_or(false)
            {
                return Err("output_changed");
            }
        }
        exact(&dir, |name| written.iter().any(|(n, _, _)| *n == name))?;
        check()?;
        if mode == Stage::Preview {
            return Ok(());
        }
        dir.sync_all().map_err(|_| "output_sync")?;
        fs::renameat_with(&parent, &tmp, &parent, leaf, RenameFlags::NOREPLACE)
            .map_err(|_| "output_publish")
    })();
    if result.is_err() || mode == Stage::Preview {
        if check().is_err() {
            return Err("output_cleanup_incomplete");
        }
        // Remove only files we installed that retain their identity and bytes.
        for (name, identity, data) in written.iter().rev() {
            if _matches_file(dir.as_fd(), Path::new(name), identity, data.as_bytes())
                .unwrap_or(false)
            {
                let _ = fs::unlinkat(&dir, *name, AtFlags::empty());
            }
        }
        if check().is_err() || fs::unlinkat(&parent, &tmp, AtFlags::REMOVEDIR).is_err() {
            return Err("output_cleanup_incomplete");
        }
    } else if mode == Stage::Apply {
        // A failed parent sync does not undo a completed rename.
        parent.sync_all().map_err(|_| "action_verify_required")?;
    }
    result
}
